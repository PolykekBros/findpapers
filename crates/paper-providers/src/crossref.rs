use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use paper_finder::{
    Error, Paper, PaperLink, PaperLinkRel, PaperSearcher, Result, SearchFuture, SearchQuery,
    SearchResults, SortBy, SortOrder,
};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

const API_URL: &str = "https://api.crossref.org/works";
/// Minimum spacing between requests to this provider.
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Deserialize)]
struct Response {
    message: Message,
}

#[derive(Debug, Deserialize)]
struct Message {
    #[serde(rename = "total-results", default)]
    total_results: usize,
    #[serde(default)]
    items: Vec<Work>,
}

#[derive(Debug, Deserialize)]
struct Work {
    #[serde(default)]
    title: Vec<String>,
    #[serde(default)]
    author: Vec<Author>,
    #[serde(rename = "abstract", default)]
    abstract_: Option<String>,
    #[serde(default)]
    #[serde(rename = "DOI")]
    doi: Option<String>,
    #[serde(default)]
    #[serde(rename = "URL")]
    url: Option<String>,
    #[serde(default)]
    published: Option<DateParts>,
    #[serde(default)]
    published_print: Option<DateParts>,
    #[serde(default)]
    link: Vec<WorkLink>,
}

#[derive(Debug, Deserialize)]
struct Author {
    #[serde(default)]
    given: Option<String>,
    #[serde(default)]
    family: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DateParts {
    #[serde(rename = "date-parts", default)]
    date_parts: Vec<Vec<u64>>,
}

#[derive(Debug, Deserialize)]
struct WorkLink {
    #[serde(rename = "URL")]
    url: Option<String>,
    #[serde(rename = "content-type")]
    content_type: Option<String>,
}

pub struct CrossrefClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
}

impl Default for CrossrefClient<RateLimitedRequester<ReqwestRequester>> {
    fn default() -> Self {
        Self::new()
    }
}

impl CrossrefClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new() -> Self {
        Self::new_with_config(&RequestConfig::from_env())
    }

    /// Builds a client whose requests honour `config` (retries, timeouts, and the
    /// cooldown that follows a `429`).
    pub fn new_with_config(config: &RequestConfig) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in Crossref URL is valid"),
        }
    }
}

impl<R: Requester> CrossrefClient<R> {
    pub fn with_requester(requester: R) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in Crossref URL is valid"),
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

impl<R: Requester> PaperSearcher for CrossrefClient<R> {
    fn provider_name(&self) -> &'static str {
        "crossref"
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            let mut url = self.base_url.clone();
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("query", &query.text)
                    .append_pair("rows", &query.max_results.unwrap_or(20).to_string())
                    .append_pair("offset", &query.start.unwrap_or(0).to_string());
                let (sort_by, sort_order) = query
                    .sort
                    .unwrap_or((SortBy::Relevance, SortOrder::Descending));
                pairs.append_pair("sort", crossref_sort(sort_by));
                pairs.append_pair("order", crossref_order(sort_order));
            }

            let body = self.requester.get(&url).await?;
            let response: Response =
                serde_json::from_str(&body).map_err(|error| Error::Parse(error.to_string()))?;
            let start = query.start.unwrap_or(0);
            let items_per_page = query.max_results.unwrap_or(20);

            Ok(SearchResults {
                total_results: response.message.total_results,
                start,
                items_per_page,
                papers: response
                    .message
                    .items
                    .into_iter()
                    .map(work_to_paper)
                    .collect(),
            })
        })
    }
}

fn crossref_sort(sort_by: SortBy) -> &'static str {
    match sort_by {
        SortBy::Relevance => "relevance",
        SortBy::LastUpdatedDate => "updated",
        SortBy::SubmittedDate => "published",
    }
}

fn crossref_order(sort_order: SortOrder) -> &'static str {
    match sort_order {
        SortOrder::Ascending => "asc",
        SortOrder::Descending => "desc",
    }
}

fn work_to_paper(work: Work) -> Paper {
    let title = work
        .title
        .first()
        .map(|title| title.trim().to_string())
        .unwrap_or_default();
    let authors = work
        .author
        .into_iter()
        .map(format_author)
        .filter(|author| !author.is_empty())
        .collect();
    let doi = work.doi;
    let mut links = Vec::new();

    if let Some(url) = work.url.as_ref() {
        links.push(PaperLink {
            rel: PaperLinkRel::Abstract,
            href: url.clone(),
            content_type: None,
            title: None,
        });
    }
    if let Some(doi) = doi.as_ref() {
        links.push(PaperLink {
            rel: PaperLinkRel::Doi,
            href: format!("https://doi.org/{doi}"),
            content_type: Some("text/html".to_string()),
            title: Some("doi".to_string()),
        });
    }
    for link in work.link {
        if let Some(url) = link.url {
            let rel = if link
                .content_type
                .as_deref()
                .is_some_and(|content_type| content_type.contains("pdf"))
            {
                PaperLinkRel::Pdf
            } else {
                PaperLinkRel::Other
            };
            links.push(PaperLink {
                rel,
                href: url,
                content_type: link.content_type,
                title: None,
            });
        }
    }

    let published = work
        .published
        .or(work.published_print)
        .and_then(format_date)
        .unwrap_or_default();

    Paper {
        id: doi.clone().unwrap_or_else(|| work.url.unwrap_or_default()),
        title,
        authors,
        summary: work.abstract_.unwrap_or_default().trim().to_string(),
        published,
        doi,
        links,
    }
}

fn format_author(author: Author) -> String {
    if let Some(name) = author.name {
        return name;
    }
    match (author.given, author.family) {
        (Some(given), Some(family)) => format!("{given} {family}"),
        (Some(given), None) => given,
        (None, Some(family)) => family,
        (None, None) => String::new(),
    }
}

fn format_date(date: DateParts) -> Option<String> {
    let parts = date.date_parts.first()?;
    match parts.as_slice() {
        [year] => Some(year.to_string()),
        [year, month] => Some(format!("{year:04}-{month:02}")),
        [year, month, day, ..] => Some(format!("{year:04}-{month:02}-{day:02}")),
        _ => None,
    }
}
