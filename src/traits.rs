use crate::{Error, Paper, Result, SearchQuery, SearchResults};
use url::Url;

pub trait PaperSearcher {
    async fn search(&self, query: &SearchQuery) -> Result<SearchResults>;
}

pub trait Requester {
    async fn get(&self, url: &Url) -> Result<String>;
    async fn get_bytes(&self, url: &Url) -> Result<Vec<u8>>;
}

pub trait PaperDownloader {
    async fn download(&self, paper: &Paper) -> Result<Vec<u8>>;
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
    async fn get(&self, url: &Url) -> Result<String> {
        let response = self
            .client
            .get(url.clone())
            .send()
            .await
            .map_err(Error::Network)?;
        let status = response.status();
        if !status.is_success() {
            return Err(Error::Api(format!("HTTP error: {status}")));
        }
        response.text().await.map_err(Error::Network)
    }

    async fn get_bytes(&self, url: &Url) -> Result<Vec<u8>> {
        let response = self
            .client
            .get(url.clone())
            .send()
            .await
            .map_err(Error::Network)?;
        let status = response.status();
        if !status.is_success() {
            return Err(Error::Api(format!("HTTP error: {status}")));
        }
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(Error::Network)
    }
}
