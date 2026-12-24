use paper_finder::{Error, Result};
use std::future::Future;
use std::pin::Pin;
use url::Url;

pub type RequestFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait Requester: Send + Sync {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String>;
    fn get_bytes<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, Vec<u8>>;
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

    fn get_bytes<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, Vec<u8>> {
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
                .bytes()
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(|error| Error::Network(error.to_string()))
        })
    }
}
