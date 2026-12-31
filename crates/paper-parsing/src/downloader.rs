use crate::{Error, Result};
use paper_models::{Paper, PaperLinkRel};
use reqwest::Client;
use std::env;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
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

/// Upper bound for one PDF download. Generous because publisher PDFs are much
/// larger than an API response; override with `PAPERS_PDF_TIMEOUT_SECONDS`.
pub const DEFAULT_PDF_TIMEOUT: Duration = Duration::from_secs(120);

impl ReqwestPdfFetcher {
    pub fn new() -> Self {
        Self::with_timeout(pdf_timeout_from_env())
    }

    pub fn with_timeout(timeout: Duration) -> Self {
        let client = Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_default();
        Self { client }
    }

    pub fn with_client(client: Client) -> Self {
        Self { client }
    }
}

fn pdf_timeout_from_env() -> Duration {
    match env::var("PAPERS_PDF_TIMEOUT_SECONDS") {
        Ok(value) if value.trim().is_empty() => DEFAULT_PDF_TIMEOUT,
        Ok(value) => value
            .trim()
            .parse::<u64>()
            .map(Duration::from_secs)
            .unwrap_or_else(|_| {
                eprintln!("ignoring invalid PAPERS_PDF_TIMEOUT_SECONDS={value:?}, using the built-in default");
                DEFAULT_PDF_TIMEOUT
            }),
        Err(_) => DEFAULT_PDF_TIMEOUT,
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
            let links: Vec<_> = paper
                .links
                .iter()
                .filter(|link| link.rel == PaperLinkRel::Pdf)
                .collect();
            if links.is_empty() {
                return Err(Error::PdfLinkNotFound(paper.id.clone()));
            }

            let mut errors = Vec::new();
            let mut last_error = None;
            let mut sole_invalid_url = None;
            for link in &links {
                let url = match Url::parse(&link.href) {
                    Ok(url) if matches!(url.scheme(), "http" | "https") => url,
                    Ok(url) => {
                        let error =
                            Error::InvalidUrl(format!("unsupported URL scheme {}", url.scheme()));
                        errors.push(format!("{}: {error}", link.href));
                        sole_invalid_url = Some(error);
                        continue;
                    }
                    Err(error) => {
                        let error = Error::InvalidUrl(error.to_string());
                        errors.push(format!("{}: invalid URL: {error}", link.href));
                        sole_invalid_url = Some(error);
                        continue;
                    }
                };
                match self.fetcher.fetch(&url).await {
                    Ok(bytes) => return Ok(bytes),
                    Err(error) => {
                        errors.push(format!("{}: {error}", link.href));
                        last_error = Some(error);
                    }
                }
            }
            if links.len() == 1
                && let Some(error) = last_error
            {
                return Err(error);
            }
            if links.len() == 1
                && let Some(error) = sole_invalid_url
            {
                return Err(error);
            }
            Err(Error::Download(errors.join("; ")))
        })
    }
}
