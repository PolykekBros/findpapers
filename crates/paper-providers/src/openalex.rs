use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use paper_finder::{
    Error, Paper, PaperLink, PaperLinkRel, PaperSearcher, Result, SearchFuture, SearchQuery,
    SearchResults, SortBy, SortOrder,
};
use serde::Deserialize;
use std::{collections::HashMap, time::Duration};
use url::Url;

const API_URL: &str = "https://api.openalex.org/works";
/// Minimum spacing between requests to this provider.
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_millis(100);
const MAX_PAGE_SIZE: usize = 100;
const MAX_BASIC_PAGINATION: usize = 10_000;
const FIELDS: &str = "id,doi,title,authorships,publication_date,publication_year,abstract_inverted_index,best_oa_location,primary_location";

#[derive(Debug, Deserialize)]
struct Response {
    meta: Meta,
    results: Vec<Work>,
}

#[derive(Debug, Default, Deserialize)]
struct Meta {
    count: usize,
    page: usize,
    per_page: usize,
}

#[derive(Debug, Deserialize)]
struct Work {
    id: String,
    #[serde(default)]
    doi: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    authorships: Vec<Authorship>,
    #[serde(default)]
    publication_date: Option<String>,
    #[serde(default)]
    publication_year: Option<u16>,
    #[serde(default)]
    abstract_inverted_index: Option<HashMap<String, Vec<usize>>>,
    #[serde(default)]
    best_oa_location: Option<Location>,
    #[serde(default)]
    primary_location: Option<Location>,
}

#[derive(Debug, Deserialize)]
struct Authorship {
    #[serde(default)]
    author: Option<Author>,
}

#[derive(Debug, Deserialize)]
struct Author {
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Location {
    #[serde(default)]
    landing_page_url: Option<String>,
    #[serde(default)]
    pdf_url: Option<String>,
}

pub struct OpenAlexClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
}

impl Default for OpenAlexClient<RateLimitedRequester<ReqwestRequester>> {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenAlexClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new() -> Self {
        Self::new_with_config(&RequestConfig::from_env())
    }

    /// Builds a client whose requests honour `config` (retries, timeouts, and the
    /// cooldown that follows a `429`).
    pub fn new_with_config(config: &RequestConfig) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in OpenAlex URL is valid"),
        }
    }
}

impl<R: Requester> OpenAlexClient<R> {
    pub fn with_requester(requester: R) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in OpenAlex URL is valid"),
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

impl<R: Requester> PaperSearcher for OpenAlexClient<R> {
    fn provider_name(&self) -> &'static str {
        "openalex"
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            let page_size = query.max_results.unwrap_or(25).clamp(1, MAX_PAGE_SIZE);
            let requested_start = query.start.unwrap_or(0);
            let page = (requested_start / page_size).saturating_add(1);
            if page.saturating_mul(page_size) > MAX_BASIC_PAGINATION {
                return Err(Error::Api(
                    "OpenAlex page pagination is limited to the first 10,000 results".to_string(),
                ));
            }
            let mut url = self.base_url.clone();
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("search", &query.text)
                    .append_pair("per_page", &page_size.to_string())
                    .append_pair("page", &page.to_string())
                    .append_pair("select", FIELDS);
                if let Some((sort_by, sort_order)) = query.sort {
                    pairs.append_pair("sort", openalex_sort(sort_by, sort_order)?);
                }
            }

            let body = self.requester.get(&url).await?;
            let response: Response =
                serde_json::from_str(&body).map_err(|error| Error::Parse(error.to_string()))?;
            let start = response
                .meta
                .page
                .saturating_sub(1)
                .saturating_mul(response.meta.per_page);
            let papers = response
                .results
                .into_iter()
                .map(work_to_paper)
                .collect::<Result<Vec<_>>>()?;
            Ok(SearchResults {
                total_results: response.meta.count,
                start,
                items_per_page: response.meta.per_page,
                papers,
            })
        })
    }
}

fn openalex_sort(sort_by: SortBy, sort_order: SortOrder) -> Result<&'static str> {
    let order = match sort_order {
        SortOrder::Ascending => "asc",
        SortOrder::Descending => "desc",
    };
    match sort_by {
        SortBy::Relevance => Ok(if order == "asc" {
            "relevance_score:asc"
        } else {
            "relevance_score:desc"
        }),
        SortBy::LastUpdatedDate => Err(Error::Api(
            "OpenAlex updated-date sorting requires a paid API plan".to_string(),
        )),
        SortBy::SubmittedDate => Ok(if order == "asc" {
            "publication_date:asc"
        } else {
            "publication_date:desc"
        }),
    }
}

fn work_to_paper(work: Work) -> Result<Paper> {
    let doi = work.doi.map(|doi| {
        doi.trim()
            .trim_start_matches("https://doi.org/")
            .trim_start_matches("http://doi.org/")
            .to_string()
    });
    let mut links = Vec::new();
    if let Some(url) = work.id.as_str().strip_prefix("https://openalex.org/") {
        links.push(PaperLink {
            rel: PaperLinkRel::Abstract,
            href: format!("https://openalex.org/{url}"),
            content_type: Some("text/html".to_string()),
            title: None,
        });
    } else if !work.id.is_empty() {
        links.push(PaperLink {
            rel: PaperLinkRel::Abstract,
            href: work.id.clone(),
            content_type: Some("text/html".to_string()),
            title: None,
        });
    }
    let locations = [work.best_oa_location, work.primary_location];
    for location in locations.into_iter().flatten() {
        if let Some(url) = location.pdf_url
            && !links.iter().any(|link| link.href == url)
        {
            links.push(PaperLink {
                rel: PaperLinkRel::Pdf,
                href: url,
                content_type: Some("application/pdf".to_string()),
                title: None,
            });
        }
        if let Some(url) = location.landing_page_url
            && !links.iter().any(|link| link.href == url)
        {
            links.push(PaperLink {
                rel: PaperLinkRel::Abstract,
                href: url,
                content_type: Some("text/html".to_string()),
                title: None,
            });
        }
    }

    let published = work
        .publication_date
        .or_else(|| work.publication_year.map(|year| year.to_string()))
        .unwrap_or_default();
    let id = if work.id.is_empty() {
        doi.clone().ok_or_else(|| {
            Error::Parse("OpenAlex result is missing its work ID and DOI".to_string())
        })?
    } else {
        work.id
    };

    Ok(Paper {
        id,
        title: work.title.unwrap_or_default().trim().to_string(),
        authors: work
            .authorships
            .into_iter()
            .filter_map(|authorship| authorship.author)
            .filter_map(|author| author.display_name)
            .collect(),
        summary: work
            .abstract_inverted_index
            .map(reconstruct_abstract)
            .unwrap_or_default(),
        published,
        doi,
        links,
    })
}

fn reconstruct_abstract(index: HashMap<String, Vec<usize>>) -> String {
    let mut words = index
        .into_iter()
        .flat_map(|(word, positions)| {
            positions
                .into_iter()
                .map(move |position| (position, word.clone()))
        })
        .collect::<Vec<_>>();
    words.sort_by(|(left_position, left_word), (right_position, right_word)| {
        left_position
            .cmp(right_position)
            .then_with(|| left_word.cmp(right_word))
    });
    words
        .into_iter()
        .map(|(_, word)| word)
        .collect::<Vec<_>>()
        .join(" ")
}
