//! Unpaywall lookup: given a DOI, find a legal open-access PDF copy of an
//! otherwise paywalled article. Requires a contact email (Unpaywall's API
//! terms); no other credentials.

use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use paper_finder::{Error, Result};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

const API_URL: &str = "https://api.unpaywall.org/v2/";
/// Unpaywall allows 100k calls/day; one request per 100ms stays far below any limit.
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Deserialize)]
struct Response {
    #[serde(default)]
    is_oa: bool,
    #[serde(default)]
    best_oa_location: Option<Location>,
    #[serde(default)]
    oa_locations: Vec<Location>,
}

#[derive(Debug, Deserialize)]
struct Location {
    #[serde(default)]
    url_for_pdf: Option<String>,
}

pub struct UnpaywallClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
    email: String,
}

impl UnpaywallClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new(email: impl Into<String>) -> Self {
        Self::new_with_config(email, &RequestConfig::from_env())
    }

    pub fn new_with_config(email: impl Into<String>, config: &RequestConfig) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in Unpaywall URL is valid"),
            email: email.into(),
        }
    }
}

impl<R: Requester> UnpaywallClient<R> {
    pub fn with_requester(requester: R, email: impl Into<String>) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in Unpaywall URL is valid"),
            email: email.into(),
        }
    }

    pub fn with_requester_and_base_url(
        requester: R,
        email: impl Into<String>,
        base_url: impl AsRef<str>,
    ) -> Result<Self> {
        Ok(Self {
            requester,
            base_url: Url::parse(base_url.as_ref())
                .map_err(|error| Error::Parse(error.to_string()))?,
            email: email.into(),
        })
    }

    /// Returns the best open-access PDF URL for the DOI, or `None` when
    /// Unpaywall knows no legal free copy.
    pub async fn open_access_pdf_url(&self, doi: &str) -> Result<Option<String>> {
        let doi = doi
            .trim()
            .trim_start_matches("https://doi.org/")
            .trim_start_matches("http://doi.org/")
            .trim_start_matches("doi:")
            .trim();
        if doi.is_empty() {
            return Ok(None);
        }
        // DOIs contain slashes that must stay path separators, so append the
        // raw DOI to the base instead of using relative URL resolution.
        let mut url = Url::parse(&format!("{}{}", self.base_url, doi))
            .map_err(|error| Error::Parse(error.to_string()))?;
        url.query_pairs_mut().append_pair("email", &self.email);
        let body = self.requester.get(&url).await?;
        let response: Response =
            serde_json::from_str(&body).map_err(|error| Error::Parse(error.to_string()))?;
        if !response.is_oa {
            return Ok(None);
        }
        let pdf = response
            .best_oa_location
            .into_iter()
            .chain(response.oa_locations)
            .filter_map(|location| location.url_for_pdf)
            .find(|url| url.starts_with("http://") || url.starts_with("https://"));
        Ok(pdf)
    }
}
