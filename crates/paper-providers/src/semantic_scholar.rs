use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use paper_finder::{
    Error, Paper, PaperLink, PaperLinkRel, PaperSearcher, Result, SearchFuture, SearchQuery,
    SearchResults,
};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

const API_URL: &str = "https://api.semanticscholar.org/graph/v1/paper/search";
/// Minimum spacing between requests to this provider.
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_secs(3);
const MAX_PAGE_SIZE: usize = 100;
const FIELDS: &str = "paperId,title,abstract,authors,year,externalIds,openAccessPdf,url";

#[derive(Debug, Deserialize)]
struct Response {
    total: usize,
    offset: usize,
    data: Vec<PaperRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaperRecord {
    paper_id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(rename = "abstract", default)]
    abstract_: Option<String>,
    #[serde(default)]
    authors: Vec<Author>,
    #[serde(default)]
    year: Option<u16>,
    #[serde(default)]
    external_ids: Option<ExternalIds>,
    #[serde(default)]
    open_access_pdf: Option<OpenAccessPdf>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Author {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct ExternalIds {
    #[serde(rename = "DOI", default)]
    doi: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAccessPdf {
    #[serde(default)]
    url: Option<String>,
}

pub struct SemanticScholarClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
}

impl Default for SemanticScholarClient<RateLimitedRequester<ReqwestRequester>> {
    fn default() -> Self {
        Self::new()
    }
}

impl SemanticScholarClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new() -> Self {
        Self::new_with_config(&RequestConfig::from_env())
    }

    /// Builds a client whose requests honour `config` (retries, timeouts, and the
    /// cooldown that follows a `429`).
    pub fn new_with_config(config: &RequestConfig) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in Semantic Scholar URL is valid"),
        }
    }
}

impl<R: Requester> SemanticScholarClient<R> {
    pub fn with_requester(requester: R) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in Semantic Scholar URL is valid"),
        }
    }

    pub fn with_requester_and_base_url(requester: R, base_url: impl AsRef<str>) -> Result<Self> {
        Ok(Self {
            requester,
            base_url: Url::parse(base_url.as_ref())
                .map_err(|error| Error::Parse(error.to_string()))?,
        })
    }
}

impl<R: Requester> PaperSearcher for SemanticScholarClient<R> {
    fn provider_name(&self) -> &'static str {
        "semantic-scholar"
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            let page_size = query.max_results.unwrap_or(10).clamp(1, MAX_PAGE_SIZE);
            let mut url = self.base_url.clone();
            url.query_pairs_mut()
                .append_pair("query", &query.text)
                .append_pair("limit", &page_size.to_string())
                .append_pair("offset", &query.start.unwrap_or(0).to_string())
                .append_pair("fields", FIELDS);

            let body = self.requester.get(&url).await?;
            let response: Response =
                serde_json::from_str(&body).map_err(|error| Error::Parse(error.to_string()))?;
            let papers = response
                .data
                .into_iter()
                .map(record_to_paper)
                .collect::<Result<Vec<_>>>()?;
            Ok(SearchResults {
                total_results: response.total,
                start: response.offset,
                items_per_page: page_size,
                papers,
            })
        })
    }
}

fn record_to_paper(record: PaperRecord) -> Result<Paper> {
    let doi = record
        .external_ids
        .and_then(|external_ids| external_ids.doi);
    let id = if record.paper_id.is_empty() {
        doi.clone().ok_or_else(|| {
            Error::Parse("Semantic Scholar result is missing its paper ID and DOI".to_string())
        })?
    } else {
        format!("semanticscholar:{}", record.paper_id)
    };
    let mut links = Vec::new();
    if let Some(url) = record.url {
        links.push(PaperLink {
            rel: PaperLinkRel::Abstract,
            href: url,
            content_type: Some("text/html".to_string()),
            title: None,
        });
    }
    if let Some(url) = record
        .open_access_pdf
        .and_then(|open_access_pdf| open_access_pdf.url)
    {
        links.push(PaperLink {
            rel: PaperLinkRel::Pdf,
            href: url,
            content_type: Some("application/pdf".to_string()),
            title: None,
        });
    }

    Ok(Paper {
        id,
        title: record.title.unwrap_or_default().trim().to_string(),
        authors: record
            .authors
            .into_iter()
            .map(|author| author.name)
            .collect(),
        summary: record.abstract_.unwrap_or_default().trim().to_string(),
        published: record.year.map(|year| year.to_string()).unwrap_or_default(),
        doi,
        links,
    })
}
