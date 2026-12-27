use paper_finder::{Error, Result};
use reqwest::header::{HeaderValue, RETRY_AFTER};
use std::pin::Pin;
use std::{future::Future, time::Duration};
use tokio::{sync::Mutex, time::Instant};
use url::Url;

pub type RequestFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait Requester: Send + Sync {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String>;
}

pub struct RateLimitedRequester<R> {
    inner: R,
    minimum_interval: Duration,
    next_request_at: Mutex<Option<Instant>>,
}

impl<R> RateLimitedRequester<R> {
    pub fn new(inner: R, minimum_interval: Duration) -> Self {
        Self {
            inner,
            minimum_interval,
            next_request_at: Mutex::new(None),
        }
    }

    pub fn minimum_interval(&self) -> Duration {
        self.minimum_interval
    }
}

impl<R: Requester> Requester for RateLimitedRequester<R> {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String> {
        Box::pin(async move {
            let scheduled_at = {
                let mut next_request_at = self.next_request_at.lock().await;
                let now = Instant::now();
                let scheduled_at = next_request_at.map_or(now, |next| next.max(now));
                *next_request_at = Some(scheduled_at + self.minimum_interval);
                scheduled_at
            };
            tokio::time::sleep_until(scheduled_at).await;
            self.inner.get(url).await
        })
    }
}

/// Attempts after the first request when a provider returns a retryable status.
const DEFAULT_MAX_RETRIES: u32 = 3;
/// First exponential backoff; each later attempt doubles it.
const INITIAL_BACKOFF: Duration = Duration::from_secs(1);
/// Upper bound so a large or bogus `Retry-After` cannot stall a search page.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct ReqwestRequester {
    client: reqwest::Client,
    max_retries: u32,
}

impl Default for ReqwestRequester {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestRequester {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
            max_retries: DEFAULT_MAX_RETRIES,
        }
    }

    pub fn with_client(client: reqwest::Client) -> Self {
        Self {
            client,
            max_retries: DEFAULT_MAX_RETRIES,
        }
    }

    /// Sets how many times a retryable response is re-requested. Zero disables
    /// retrying, which restores the previous single-attempt behavior.
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }
}

impl Requester for ReqwestRequester {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String> {
        Box::pin(async move {
            let mut attempt = 0u32;
            loop {
                let response = self
                    .client
                    .get(url.clone())
                    .send()
                    .await
                    .map_err(|error| Error::Network(error.to_string()))?;
                let status = response.status();
                if status.is_success() {
                    return response
                        .text()
                        .await
                        .map_err(|error| Error::Network(error.to_string()));
                }

                let delay =
                    retry_delay(status, response.headers().get(RETRY_AFTER), attempt);
                if attempt >= self.max_retries || delay.is_none() {
                    return Err(Error::Api(format!("HTTP error: {status}")));
                }
                // Dropping the response releases the connection back to the pool.
                drop(response);
                tokio::time::sleep(delay.expect("checked above")).await;
                attempt += 1;
            }
        })
    }
}

/// Returns how long to wait before the next attempt, or `None` when the status
/// must not be retried. A `Retry-After` delta-seconds hint wins over exponential
/// backoff so a provider's own pacing request is honored.
fn retry_delay(
    status: reqwest::StatusCode,
    retry_after: Option<&HeaderValue>,
    attempt: u32,
) -> Option<Duration> {
    if !is_retryable_status(status) {
        return None;
    }
    let hint = retry_after
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let backoff = INITIAL_BACKOFF.saturating_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX));
    Some(hint.unwrap_or(backoff).min(MAX_RETRY_DELAY))
}

/// Transient statuses worth another attempt: throttling, timeouts, and upstream
/// failures. Other 4xx responses are permanent and surfaced immediately.
fn is_retryable_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status.as_u16(),
        408 | 425 | 429 | 500 | 502 | 503 | 504 | 509
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;

    #[test]
    fn permanent_statuses_are_not_retried() {
        for status in [
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND,
            StatusCode::UNAUTHORIZED,
            StatusCode::IM_A_TEAPOT,
        ] {
            assert_eq!(retry_delay(status, None, 0), None, "{status}");
        }
    }

    #[test]
    fn transient_statuses_use_exponential_backoff() {
        for status in [
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::BAD_GATEWAY,
            StatusCode::SERVICE_UNAVAILABLE,
            StatusCode::from_u16(509).unwrap(),
        ] {
            assert_eq!(retry_delay(status, None, 0), Some(Duration::from_secs(1)));
            assert_eq!(retry_delay(status, None, 1), Some(Duration::from_secs(2)));
            assert_eq!(retry_delay(status, None, 2), Some(Duration::from_secs(4)));
        }
    }

    #[test]
    fn retry_after_hint_overrides_backoff_and_is_capped() {
        let hint = HeaderValue::from_static("7");
        assert_eq!(
            retry_delay(StatusCode::TOO_MANY_REQUESTS, Some(&hint), 2),
            Some(Duration::from_secs(7))
        );

        let huge = HeaderValue::from_static("100000");
        assert_eq!(
            retry_delay(StatusCode::TOO_MANY_REQUESTS, Some(&huge), 0),
            Some(MAX_RETRY_DELAY)
        );
    }

    #[test]
    fn malformed_retry_after_falls_back_to_backoff() {
        // HTTP-date and non-numeric forms are ignored in favor of backoff.
        for value in ["not-a-number", "", "Wed, 21 Oct 2015 07:28:00 GMT"] {
            let header = HeaderValue::from_str(value).unwrap();
            assert_eq!(
                retry_delay(StatusCode::TOO_MANY_REQUESTS, Some(&header), 1),
                Some(Duration::from_secs(2)),
                "{value:?}"
            );
        }
    }
}
