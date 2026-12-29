//! Elsevier ScienceDirect full-text retrieval by DOI. Requires an API key
//! from dev.elsevier.com; institutional entitlement comes from the requesting
//! IP range registered to the institution or from an explicit insttoken.

use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use paper_finder::{Error, Result};
use std::time::Duration;
use url::Url;

const API_URL: &str = "https://api.elsevier.com/content/article/doi/";
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_secs(1);

pub struct ElsevierClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
    api_key: String,
    insttoken: Option<String>,
}

impl ElsevierClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new(api_key: impl Into<String>, insttoken: Option<String>) -> Self {
        Self::new_with_config(api_key, insttoken, &RequestConfig::from_env())
    }

    pub fn new_with_config(
        api_key: impl Into<String>,
        insttoken: Option<String>,
        config: &RequestConfig,
    ) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in Elsevier URL is valid"),
            api_key: api_key.into(),
            insttoken,
        }
    }
}

impl<R: Requester> ElsevierClient<R> {
    pub fn with_requester(
        requester: R,
        api_key: impl Into<String>,
        insttoken: Option<String>,
    ) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in Elsevier URL is valid"),
            api_key: api_key.into(),
            insttoken,
        }
    }

    pub fn with_requester_and_base_url(
        requester: R,
        api_key: impl Into<String>,
        insttoken: Option<String>,
        base_url: impl AsRef<str>,
    ) -> Result<Self> {
        Ok(Self {
            requester,
            base_url: Url::parse(base_url.as_ref())
                .map_err(|error| Error::Parse(error.to_string()))?,
            api_key: api_key.into(),
            insttoken,
        })
    }

    /// Fetches the full-text XML for a DOI. Returns `Ok(None)` when the API
    /// reports the article is not entitled/available (404); other failures
    /// surface as errors so quota or credential problems stay visible.
    pub async fn fulltext_xml(&self, doi: &str) -> Result<Option<String>> {
        let doi = doi
            .trim()
            .trim_start_matches("https://doi.org/")
            .trim_start_matches("http://doi.org/")
            .trim_start_matches("doi:")
            .trim();
        if doi.is_empty() {
            return Ok(None);
        }
        let mut url = Url::parse(&format!("{}{}", self.base_url, doi))
            .map_err(|error| Error::Parse(error.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("apiKey", &self.api_key);
            // XML is required: the JSON view flattens the document structure.
            pairs.append_pair("httpAccept", "text/xml");
            pairs.append_pair("view", "FULL");
            if let Some(insttoken) = &self.insttoken {
                pairs.append_pair("insttoken", insttoken);
            }
        }
        let body = match self.requester.get(&url).await {
            Ok(body) => body,
            Err(Error::Api(message)) if message.contains("404") => return Ok(None),
            Err(error) => return Err(error),
        };
        if !body.contains("<full-text-retrieval-response") {
            return Err(Error::Parse(
                "Elsevier response is not a full-text-retrieval-response document".to_string(),
            ));
        }
        Ok(Some(body))
    }
}
