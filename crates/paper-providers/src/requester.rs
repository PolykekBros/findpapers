use paper_finder::{Error, Result};
use reqwest::header::{HeaderValue, RETRY_AFTER};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant as StdInstant};
use std::{env, future::Future};
use tokio::{sync::Mutex as AsyncMutex, time::Instant};
use url::Url;

pub type RequestFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait Requester: Send + Sync {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String>;
}

/// Shared throttle bookkeeping handed from [`ReqwestRequester`] to the
/// [`RateLimitedRequester`] that wraps it. A terminal `429` records the moment
/// the provider may be asked again and the wrapper holds later requests past
/// that point. `floor` is the minimum pause used when a response carries no
/// `Retry-After` hint.
#[derive(Clone, Debug)]
pub struct ThrottleSignal {
    resume_at: Arc<Mutex<Option<StdInstant>>>,
    floor: Duration,
}

impl Default for ThrottleSignal {
    fn default() -> Self {
        Self::new(Duration::ZERO)
    }
}

impl ThrottleSignal {
    pub fn new(floor: Duration) -> Self {
        Self {
            resume_at: Arc::new(Mutex::new(None)),
            floor,
        }
    }

    pub fn floor(&self) -> Duration {
        self.floor
    }

    /// Records a `Retry-After` hint, raising it to the configured floor so a
    /// provider that asks for less than our cooldown still gets the full pause.
    pub fn report_hint(&self, hint: Option<Duration>) {
        self.report(hint.unwrap_or(Duration::ZERO).max(self.floor));
    }

    /// Records that the provider asked us to wait `delay` from now. A shorter
    /// later hint never shortens an already-promised wait.
    pub fn report(&self, delay: Duration) {
        let mut resume_at = self
            .resume_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let requested = StdInstant::now() + delay;
        *resume_at = Some(match *resume_at {
            Some(existing) => existing.max(requested),
            None => requested,
        });
    }

    /// Remaining cooldown, zero when the provider is ready.
    pub fn remaining(&self) -> Duration {
        let resume_at = self
            .resume_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        resume_at
            .map(|resume_at| resume_at.saturating_duration_since(StdInstant::now()))
            .unwrap_or_default()
    }
}

/// Minimum spacing between requests, plus the cooldown window a `429` opens.
pub struct RateLimitedRequester<R> {
    inner: R,
    minimum_interval: Duration,
    throttle: Option<ThrottleSignal>,
    next_request_at: AsyncMutex<Option<Instant>>,
}

impl<R> RateLimitedRequester<R> {
    pub fn new(inner: R, minimum_interval: Duration) -> Self {
        Self {
            inner,
            minimum_interval,
            throttle: None,
            next_request_at: AsyncMutex::new(None),
        }
    }

    /// Wraps an inner requester that reports throttling through `throttle`. While
    /// a cooldown window is open, requests are held back until it closes.
    pub fn with_throttle(inner: R, minimum_interval: Duration, throttle: ThrottleSignal) -> Self {
        Self {
            inner,
            minimum_interval,
            throttle: Some(throttle),
            next_request_at: AsyncMutex::new(None),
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
                let mut scheduled_at = next_request_at.map_or(now, |next| next.max(now));
                if let Some(throttle) = &self.throttle {
                    let remaining = throttle.remaining();
                    if !remaining.is_zero() {
                        scheduled_at = scheduled_at.max(now + remaining);
                    }
                }
                *next_request_at = Some(scheduled_at + self.minimum_interval);
                scheduled_at
            };
            tokio::time::sleep_until(scheduled_at).await;
            self.inner.get(url).await
        })
    }
}

/// Per-request HTTP timeout used when the environment does not override it.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Attempts after the first request when a provider returns a retryable status.
pub const DEFAULT_MAX_RETRIES: u32 = 3;
/// First exponential backoff; each later attempt doubles it.
pub const DEFAULT_INITIAL_BACKOFF: Duration = Duration::from_secs(1);
/// Upper bound so a large or bogus `Retry-After` cannot stall a search page.
pub const DEFAULT_MAX_RETRY_DELAY: Duration = Duration::from_secs(30);
/// How long a provider is parked after it answers `429`.
pub const DEFAULT_COOLDOWN: Duration = Duration::from_secs(60);
/// Ceiling for a `Retry-After` hint that is longer than the configured cooldown.
pub const DEFAULT_MAX_COOLDOWN: Duration = Duration::from_secs(300);

/// Retry, timeout, and cooldown settings for one provider pipeline. Missing or
/// unparsable environment values fall back to these defaults, so ignoring the
/// settings never removes the protections.
#[derive(Debug, Clone)]
pub struct RequestConfig {
    pub timeout: Duration,
    pub max_retries: u32,
    pub initial_backoff: Duration,
    pub max_retry_delay: Duration,
    pub cooldown: Duration,
    pub max_cooldown: Duration,
}

impl Default for RequestConfig {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            max_retries: DEFAULT_MAX_RETRIES,
            initial_backoff: DEFAULT_INITIAL_BACKOFF,
            max_retry_delay: DEFAULT_MAX_RETRY_DELAY,
            cooldown: DEFAULT_COOLDOWN,
            max_cooldown: DEFAULT_MAX_COOLDOWN,
        }
    }
}

impl RequestConfig {
    /// Reads `PAPERS_HTTP_TIMEOUT_SECONDS`, `PAPERS_HTTP_MAX_RETRIES`,
    /// `PAPERS_INITIAL_BACKOFF_MS`, `PAPERS_MAX_RETRY_DELAY_SECONDS`,
    /// `PAPERS_COOLDOWN_SECONDS`, and `PAPERS_MAX_COOLDOWN_SECONDS`.
    pub fn from_env() -> Self {
        Self::from_lookup(|name| env::var(name).ok())
    }

    /// Same resolution with the variable source injected, which keeps the
    /// defaults testable without mutating the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let defaults = Self::default();
        let seconds = |name: &str, default: Duration| {
            Duration::from_secs(number(&lookup, name, default.as_secs()))
        };
        Self {
            timeout: seconds("PAPERS_HTTP_TIMEOUT_SECONDS", defaults.timeout),
            max_retries: number(&lookup, "PAPERS_HTTP_MAX_RETRIES", defaults.max_retries),
            initial_backoff: Duration::from_millis(number(
                &lookup,
                "PAPERS_INITIAL_BACKOFF_MS",
                defaults.initial_backoff.as_millis() as u64,
            )),
            max_retry_delay: seconds("PAPERS_MAX_RETRY_DELAY_SECONDS", defaults.max_retry_delay),
            cooldown: seconds("PAPERS_COOLDOWN_SECONDS", defaults.cooldown),
            max_cooldown: seconds("PAPERS_MAX_COOLDOWN_SECONDS", defaults.max_cooldown),
        }
    }
}

fn number<T: std::str::FromStr>(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &str,
    default: T,
) -> T {
    match lookup(name) {
        Some(value) if value.trim().is_empty() => default,
        Some(value) => value.trim().parse::<T>().unwrap_or_else(|_| {
            eprintln!("ignoring invalid {name}={value:?}, using the built-in default");
            default
        }),
        None => default,
    }
}

/// Builds the requester pair used by every provider: the retrying HTTP client
/// plus the rate limiter that parks a provider after a terminal `429`.
pub fn default_requester(
    minimum_interval: Duration,
    config: &RequestConfig,
) -> RateLimitedRequester<ReqwestRequester> {
    let throttle = ThrottleSignal::new(config.cooldown);
    let inner = ReqwestRequester::new_with_config(config).with_throttle_signal(throttle.clone());
    RateLimitedRequester::with_throttle(inner, minimum_interval, throttle)
}

#[derive(Debug, Clone)]
pub struct ReqwestRequester {
    client: reqwest::Client,
    max_retries: u32,
    initial_backoff: Duration,
    max_retry_delay: Duration,
    max_cooldown: Duration,
    throttle: Option<ThrottleSignal>,
}

impl Default for ReqwestRequester {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestRequester {
    pub fn new() -> Self {
        Self::new_with_config(&RequestConfig::default())
    }

    pub fn new_with_config(config: &RequestConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .unwrap_or_default();
        Self {
            client,
            max_retries: config.max_retries,
            initial_backoff: config.initial_backoff,
            max_retry_delay: config.max_retry_delay,
            max_cooldown: config.max_cooldown,
            throttle: None,
        }
    }

    pub fn with_client(client: reqwest::Client) -> Self {
        Self {
            client,
            ..Self::new()
        }
    }

    /// Sets how many times a retryable response is re-requested. Zero disables
    /// retrying, which restores the previous single-attempt behavior.
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Reports terminal `429` responses to `throttle` so the wrapping
    /// [`RateLimitedRequester`] parks this provider for a while.
    pub fn with_throttle_signal(mut self, throttle: ThrottleSignal) -> Self {
        self.throttle = Some(throttle);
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

                let hint = retry_after_hint(response.headers().get(RETRY_AFTER));
                let delay = retry_delay(
                    status,
                    hint,
                    attempt,
                    self.initial_backoff,
                    self.max_retry_delay,
                );
                if attempt >= self.max_retries || delay.is_none() {
                    // Only a terminal throttle opens a cooldown window: when a
                    // later attempt succeeds the provider has already recovered.
                    if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                        && let Some(throttle) = &self.throttle
                    {
                        throttle.report_hint(hint.map(|hint| hint.min(self.max_cooldown)));
                    }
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

/// Parses a numeric `Retry-After` delta-seconds hint. HTTP-date forms are
/// ignored so a malformed value or skewed clock cannot stall a search.
fn retry_after_hint(value: Option<&HeaderValue>) -> Option<Duration> {
    value
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
}

/// Returns how long to wait before the next attempt, or `None` when the status
/// must not be retried. A `Retry-After` hint wins over exponential backoff so a
/// provider's own pacing request is honored.
fn retry_delay(
    status: reqwest::StatusCode,
    hint: Option<Duration>,
    attempt: u32,
    initial_backoff: Duration,
    max_retry_delay: Duration,
) -> Option<Duration> {
    if !is_retryable_status(status) {
        return None;
    }
    let backoff = initial_backoff.saturating_mul(1u32.checked_shl(attempt).unwrap_or(u32::MAX));
    Some(hint.unwrap_or(backoff).min(max_retry_delay))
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

    fn delay(status: StatusCode, hint: Option<&HeaderValue>, attempt: u32) -> Option<Duration> {
        let hint = retry_after_hint(hint);
        retry_delay(
            status,
            hint,
            attempt,
            DEFAULT_INITIAL_BACKOFF,
            DEFAULT_MAX_RETRY_DELAY,
        )
    }

    #[test]
    fn permanent_statuses_are_not_retried() {
        for status in [
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND,
            StatusCode::UNAUTHORIZED,
            StatusCode::IM_A_TEAPOT,
        ] {
            assert_eq!(delay(status, None, 0), None, "{status}");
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
            assert_eq!(delay(status, None, 0), Some(Duration::from_secs(1)));
            assert_eq!(delay(status, None, 1), Some(Duration::from_secs(2)));
            assert_eq!(delay(status, None, 2), Some(Duration::from_secs(4)));
        }
    }

    #[test]
    fn retry_after_hint_overrides_backoff_and_is_capped() {
        let hint = HeaderValue::from_static("7");
        assert_eq!(
            delay(StatusCode::TOO_MANY_REQUESTS, Some(&hint), 2),
            Some(Duration::from_secs(7))
        );

        let huge = HeaderValue::from_static("100000");
        assert_eq!(
            delay(StatusCode::TOO_MANY_REQUESTS, Some(&huge), 0),
            Some(DEFAULT_MAX_RETRY_DELAY)
        );
    }

    #[test]
    fn malformed_retry_after_falls_back_to_backoff() {
        // HTTP-date and non-numeric forms are ignored in favor of backoff.
        for value in ["not-a-number", "", "Wed, 21 Oct 2015 07:28:00 GMT"] {
            let header = HeaderValue::from_str(value).unwrap();
            assert_eq!(
                delay(StatusCode::TOO_MANY_REQUESTS, Some(&header), 1),
                Some(Duration::from_secs(2)),
                "{value:?}"
            );
        }
    }

    #[test]
    fn unset_variables_keep_the_built_in_defaults() {
        let config = RequestConfig::from_lookup(|_| None);
        assert_eq!(config.timeout, DEFAULT_TIMEOUT);
        assert_eq!(config.max_retries, DEFAULT_MAX_RETRIES);
        assert_eq!(config.initial_backoff, DEFAULT_INITIAL_BACKOFF);
        assert_eq!(config.max_retry_delay, DEFAULT_MAX_RETRY_DELAY);
        assert_eq!(config.cooldown, DEFAULT_COOLDOWN);
        assert_eq!(config.max_cooldown, DEFAULT_MAX_COOLDOWN);
    }

    #[test]
    fn configured_values_are_applied() {
        let values = [
            ("PAPERS_HTTP_TIMEOUT_SECONDS", "11"),
            ("PAPERS_HTTP_MAX_RETRIES", "5"),
            ("PAPERS_INITIAL_BACKOFF_MS", "250"),
            ("PAPERS_MAX_RETRY_DELAY_SECONDS", "17"),
            ("PAPERS_COOLDOWN_SECONDS", "90"),
            ("PAPERS_MAX_COOLDOWN_SECONDS", "600"),
        ];
        let config = RequestConfig::from_lookup(|name| {
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        });

        assert_eq!(config.timeout, Duration::from_secs(11));
        assert_eq!(config.max_retries, 5);
        assert_eq!(config.initial_backoff, Duration::from_millis(250));
        assert_eq!(config.max_retry_delay, Duration::from_secs(17));
        assert_eq!(config.cooldown, Duration::from_secs(90));
        assert_eq!(config.max_cooldown, Duration::from_secs(600));
    }

    #[test]
    fn unparsable_values_fall_back_to_defaults_per_variable() {
        let values = [
            ("PAPERS_HTTP_MAX_RETRIES", "many"),
            ("PAPERS_COOLDOWN_SECONDS", "-5"),
            ("PAPERS_HTTP_TIMEOUT_SECONDS", " 45 "),
        ];
        let config = RequestConfig::from_lookup(|name| {
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        });

        assert_eq!(config.max_retries, DEFAULT_MAX_RETRIES);
        assert_eq!(config.cooldown, DEFAULT_COOLDOWN);
        // A valid neighbour still applies, and surrounding whitespace is fine.
        assert_eq!(config.timeout, Duration::from_secs(45));
    }

    #[test]
    fn throttle_signal_keeps_the_longest_reported_cooldown() {
        let signal = ThrottleSignal::new(Duration::ZERO);
        assert!(signal.remaining().is_zero());

        signal.report(Duration::from_millis(400));
        let first = signal.remaining();
        assert!(first > Duration::from_millis(300) && first <= Duration::from_millis(400));

        // A shorter later hint must not shorten an already-promised wait.
        signal.report(Duration::from_millis(100));
        assert!(signal.remaining() > Duration::from_millis(300));
    }

    #[test]
    fn hint_below_the_cooldown_floor_still_parks_for_the_floor() {
        let signal = ThrottleSignal::new(Duration::from_secs(60));
        signal.report_hint(Some(Duration::from_secs(2)));
        assert!(signal.remaining() > Duration::from_secs(55));

        // A hint longer than the floor is honored as asked.
        let signal = ThrottleSignal::new(Duration::from_secs(2));
        signal.report_hint(Some(Duration::from_secs(30)));
        assert!(signal.remaining() > Duration::from_secs(25));
    }

    #[tokio::test]
    async fn cooldown_parks_requests_until_the_provider_recovers() {
        #[derive(Clone)]
        struct Always;
        impl Requester for Always {
            fn get<'a>(&'a self, _url: &'a Url) -> RequestFuture<'a, String> {
                Box::pin(async { Ok("{}".to_string()) })
            }
        }

        let throttle = ThrottleSignal::new(Duration::from_millis(250));
        let requester = RateLimitedRequester::with_throttle(
            Always,
            Duration::from_millis(10),
            throttle.clone(),
        );
        let url = Url::parse("https://example.test/").unwrap();

        let started = StdInstant::now();
        requester.get(&url).await.unwrap();
        assert!(started.elapsed() < Duration::from_millis(200));

        // A 429 hint parks the next request for the cooldown window.
        throttle.report(Duration::from_millis(250));
        let started = StdInstant::now();
        requester.get(&url).await.unwrap();
        assert!(started.elapsed() >= Duration::from_millis(200));
    }
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn empty_and_invalid_values_fall_back_to_defaults() {
        let defaults = RequestConfig::default();
        let lookup = |name: &str| match name {
            "PAPERS_HTTP_MAX_RETRIES" => Some("  ".to_string()),
            "PAPERS_COOLDOWN_SECONDS" => Some("soon".to_string()),
            "PAPERS_MAX_COOLDOWN_SECONDS" => Some("45".to_string()),
            _ => None,
        };
        let config = RequestConfig::from_lookup(lookup);
        assert_eq!(config.max_retries, defaults.max_retries);
        assert_eq!(config.cooldown, defaults.cooldown);
        assert_eq!(config.max_cooldown, Duration::from_secs(45));
    }
}
