use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use paper_finder::{
    Error, Paper, PaperLink, PaperLinkRel, PaperSearcher, Result, SearchFuture, SearchQuery,
    SearchResults, SortBy, SortOrder,
};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

const API_URL: &str = "https://export.arxiv.org/api/query";
/// Minimum spacing between requests to this provider.
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Deserialize)]
struct Author {
    #[serde(rename = "name")]
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Link {
    #[serde(rename = "@href")]
    href: String,
    #[serde(rename = "@rel")]
    rel: Option<String>,
    #[serde(rename = "@title")]
    title: Option<String>,
    #[serde(rename = "@type")]
    type_: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Entry {
    #[serde(rename = "id")]
    id: String,
    #[serde(rename = "published")]
    published: String,
    #[serde(rename = "title")]
    title: String,
    #[serde(rename = "summary")]
    summary: String,
    #[serde(rename = "author", default)]
    authors: Vec<Author>,
    #[serde(rename = "link", default)]
    links: Vec<Link>,
    // quick-xml matches elements by local name, so `arxiv:doi` maps to `doi`.
    #[serde(rename = "doi", default)]
    doi: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Feed {
    #[serde(rename = "entry", default)]
    entries: Vec<Entry>,
    #[serde(rename = "totalResults", default)]
    total_results: usize,
    #[serde(rename = "startIndex", default)]
    start_index: usize,
    #[serde(rename = "itemsPerPage", default)]
    items_per_page: usize,
}

pub struct ArxivClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
}

impl Default for ArxivClient<RateLimitedRequester<ReqwestRequester>> {
    fn default() -> Self {
        Self::new()
    }
}

impl ArxivClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new() -> Self {
        Self::new_with_config(&RequestConfig::from_env())
    }

    /// Builds a client whose requests honour `config` (retries, timeouts, and the
    /// cooldown that follows a `429`).
    pub fn new_with_config(config: &RequestConfig) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in arXiv URL is valid"),
        }
    }
}

impl<R: Requester> ArxivClient<R> {
    pub fn with_requester(requester: R) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in arXiv URL is valid"),
        }
    }

    pub fn new_with_requester(requester: R) -> Self {
        Self::with_requester(requester)
    }

    pub fn with_requester_and_base_url(requester: R, base_url: impl AsRef<str>) -> Result<Self> {
        Ok(Self {
            requester,
            base_url: Url::parse(base_url.as_ref())
                .map_err(|error| Error::Parse(error.to_string()))?,
        })
    }

    async fn execute(
        &self,
        search_query: Option<&str>,
        id_list: Option<&str>,
        max_results: usize,
        start: usize,
        sort: Option<(SortBy, SortOrder)>,
    ) -> Result<SearchResults> {
        let mut url = self.base_url.clone();
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(search_query) = search_query {
                pairs.append_pair("search_query", &fielded_query(search_query));
            }
            if let Some(id_list) = id_list {
                pairs.append_pair("id_list", id_list);
            }
            pairs
                .append_pair("max_results", &max_results.to_string())
                .append_pair("start", &start.to_string());
            let (sort_by, sort_order) = sort.unwrap_or((SortBy::Relevance, SortOrder::Descending));
            pairs
                .append_pair("sortBy", &sort_by.to_string())
                .append_pair("sortOrder", &sort_order.to_string());
        }

        let body = self.requester.get(&url).await?;
        // quick-xml (with `overlapped-lists`) is used instead of serde-xml-rs
        // because arXiv entries repeat `<link>` elements in non-contiguous
        // groups (abstract, pdf, then a later doi `<link>`), which serde-xml-rs
        // reports as "duplicate field `link`".
        let feed: Feed =
            quick_xml::de::from_str(&body).map_err(|error| Error::Parse(error.to_string()))?;
        Ok(SearchResults {
            total_results: feed.total_results,
            start: feed.start_index,
            items_per_page: feed.items_per_page,
            papers: feed.entries.into_iter().map(entry_to_paper).collect(),
        })
    }

    pub async fn search_by_id(&self, id: &str) -> Result<SearchResults> {
        self.execute(None, Some(id), 1, 0, None).await
    }

    pub async fn search_by_author(&self, author: &str) -> Result<SearchResults> {
        self.search(&SearchQuery::new(format!("au:{author}")).max_results(10))
            .await
    }

    pub async fn search_by_title(&self, title: &str) -> Result<SearchResults> {
        self.search(&SearchQuery::new(format!("ti:{title}")).max_results(10))
            .await
    }

    pub async fn search_by_category(&self, category: &str) -> Result<SearchResults> {
        self.search(&SearchQuery::new(format!("cat:{category}")).max_results(10))
            .await
    }
}

impl<R: Requester> PaperSearcher for ArxivClient<R> {
    fn provider_name(&self) -> &'static str {
        "arxiv"
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            self.execute(
                Some(&query.text),
                None,
                query.max_results.unwrap_or(10),
                query.start.unwrap_or(0),
                query.sort,
            )
            .await
        })
    }
}

/// arXiv expands a bare multi-word query into `all:word1 OR all:word2 OR ...`,
/// which retrieves papers matching any single word (for example every "ion"
/// paper when the request was "ion implantation Ga2O3"). Plain keyword queries
/// are therefore rewritten so every term must match: multi-word terms become
/// quoted `all:` phrases and single words become `all:` terms, joined with AND.
/// Queries that already use arXiv's field syntax are passed through untouched.
fn fielded_query(query: &str) -> String {
    let query = query.trim();
    if query.is_empty() || uses_field_syntax(query) {
        return query.to_string();
    }
    let mut terms: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in query.chars() {
        match ch {
            '"' => {
                if in_quotes && !current.trim().is_empty() {
                    terms.push(current.trim().to_string());
                    current.clear();
                }
                in_quotes = !in_quotes;
            }
            ch if ch.is_whitespace() && !in_quotes => {
                if !current.trim().is_empty() {
                    terms.push(current.trim().to_string());
                    current.clear();
                }
            }
            ch => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        terms.push(current.trim().to_string());
    }
    terms
        .into_iter()
        .map(|term| {
            if term.contains(' ') {
                format!("all:\"{term}\"")
            } else {
                format!("all:{term}")
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Whether the query already speaks arXiv's search syntax (field prefixes such
/// as `all:`/`ti:`/`cat:`, or explicit boolean operators).
fn uses_field_syntax(query: &str) -> bool {
    let lower = query.to_lowercase();
    if lower
        .split_whitespace()
        .any(|word| matches!(word, "and" | "or" | "andnot"))
    {
        return true;
    }
    // A field prefix is a short alphabetic run followed by ':' at a token start.
    let bytes = query.as_bytes();
    let mut token_start = true;
    let mut index = 0;
    while index < bytes.len() {
        let ch = bytes[index];
        if ch.is_ascii_whitespace() || ch == b'(' {
            token_start = true;
            index += 1;
            continue;
        }
        if token_start {
            let mut end = index;
            while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
                end += 1;
            }
            if end > index && end - index <= 12 && bytes.get(end) == Some(&b':') {
                return true;
            }
            token_start = false;
            index = end.max(index + 1);
            continue;
        }
        index += 1;
    }
    false
}

fn entry_to_paper(entry: Entry) -> Paper {
    Paper {
        id: entry.id,
        title: entry.title.trim().to_string(),
        authors: entry
            .authors
            .into_iter()
            .map(|author| author.name)
            .collect(),
        summary: entry.summary.trim().to_string(),
        published: entry.published,
        doi: entry.doi,
        links: entry
            .links
            .into_iter()
            .map(|link| {
                let rel = if link.type_.as_deref() == Some("application/pdf")
                    || link.title.as_deref() == Some("pdf")
                {
                    PaperLinkRel::Pdf
                } else if link.rel.as_deref() == Some("alternate") {
                    PaperLinkRel::Abstract
                } else {
                    PaperLinkRel::Other
                };
                PaperLink {
                    rel,
                    href: link.href,
                    content_type: link.type_,
                    title: link.title,
                }
            })
            .collect(),
    }
}
