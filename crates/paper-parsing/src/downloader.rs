use crate::{Error, Result};
use paper_models::{Paper, PaperLinkRel};
use reqwest::Client;
use std::future::Future;
use std::pin::Pin;
use url::Url;

pub type PdfFetchFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + 'a>>;

pub trait PdfFetcher: Send + Sync {
    fn fetch<'a>(&'a self, url: &'a Url) -> PdfFetchFuture<'a>;
}

pub trait PaperDownloader: Send + Sync {
    fn download<'a>(&'a self, paper: &'a Paper) -> PdfFetchFuture<'a>;
}

#[derive(Debug, Clone)]
pub struct ReqwestPdfFetcher {
    client: Client,
}

impl Default for ReqwestPdfFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestPdfFetcher {
    pub fn new() -> Self {
        Self {
            client: Client::new(),
        }
    }

    pub fn with_client(client: Client) -> Self {
        Self { client }
    }
}

impl PdfFetcher for ReqwestPdfFetcher {
    fn fetch<'a>(&'a self, url: &'a Url) -> PdfFetchFuture<'a> {
        Box::pin(async move {
            let response = self
                .client
                .get(url.clone())
                .send()
                .await
                .map_err(|error| Error::Download(error.to_string()))?;
            let status = response.status();
            if !status.is_success() {
                return Err(Error::Download(format!("HTTP error: {status}")));
            }
            response
                .bytes()
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(|error| Error::Download(error.to_string()))
        })
    }
}

#[derive(Debug, Clone)]
pub struct PdfDownloader<F = ReqwestPdfFetcher> {
    fetcher: F,
}

impl Default for PdfDownloader<ReqwestPdfFetcher> {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfDownloader<ReqwestPdfFetcher> {
    pub fn new() -> Self {
        Self::with_fetcher(ReqwestPdfFetcher::new())
    }
}

impl<F: PdfFetcher> PdfDownloader<F> {
    pub fn with_fetcher(fetcher: F) -> Self {
        Self { fetcher }
    }
}

impl<F: PdfFetcher> PaperDownloader for PdfDownloader<F> {
    fn download<'a>(&'a self, paper: &'a Paper) -> PdfFetchFuture<'a> {
        Box::pin(async move {
            let link = paper
                .links
                .iter()
                .find(|link| link.rel == PaperLinkRel::Pdf)
                .ok_or_else(|| Error::PdfLinkNotFound(paper.id.clone()))?;
            let url =
                Url::parse(&link.href).map_err(|error| Error::InvalidUrl(error.to_string()))?;
            if !matches!(url.scheme(), "http" | "https") {
                return Err(Error::InvalidUrl(format!(
                    "unsupported URL scheme {}",
                    url.scheme()
                )));
            }
            self.fetcher.fetch(&url).await
        })
    }
}
