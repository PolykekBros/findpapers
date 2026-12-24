use paper_finder::{Error, Result};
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

#[derive(Debug, Default, Clone)]
pub struct ReqwestRequester {
    client: reqwest::Client,
}

impl ReqwestRequester {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }

    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl Requester for ReqwestRequester {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String> {
        Box::pin(async move {
            let response = self
                .client
                .get(url.clone())
                .send()
                .await
                .map_err(|error| Error::Network(error.to_string()))?;
            let status = response.status();
            if !status.is_success() {
                return Err(Error::Api(format!("HTTP error: {status}")));
            }
            response
                .text()
                .await
                .map_err(|error| Error::Network(error.to_string()))
        })
    }
}
