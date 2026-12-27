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
                pairs.append_pair("search_query", search_query);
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
