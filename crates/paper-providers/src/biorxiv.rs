use crate::{RateLimitedRequester, RequestConfig, Requester, ReqwestRequester, default_requester};
use chrono::{Days, NaiveDate, Utc};
use paper_finder::{
    Error, Paper, PaperLink, PaperLinkRel, PaperSearcher, Result, SearchFuture, SearchQuery,
    SearchResults,
};
use serde::Deserialize;
use std::{collections::HashSet, time::Duration};
use url::Url;

const API_URL: &str = "https://api.biorxiv.org/details/biorxiv";
/// Minimum spacing between requests to this provider.
const MINIMUM_REQUEST_INTERVAL: Duration = Duration::from_secs(1);
const API_PAGE_SIZE: usize = 30;
const DEFAULT_LOOKBACK_DAYS: u64 = 90;
const MAX_PAGES: usize = 3;

#[derive(Debug, Deserialize)]
struct Response {
    #[serde(default)]
    messages: Vec<ApiMessage>,
    #[serde(default)]
    collection: Vec<PaperRecord>,
}

#[derive(Debug, Deserialize)]
struct ApiMessage {
    #[serde(default)]
    status: String,
    #[serde(default)]
    total: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PaperRecord {
    doi: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    authors: String,
    #[serde(default)]
    date: String,
    #[serde(rename = "abstract", default)]
    abstract_text: String,
    #[serde(default)]
    jatsxml: Option<String>,
}

pub struct BioRxivClient<R = RateLimitedRequester<ReqwestRequester>> {
    requester: R,
    base_url: Url,
}

impl Default for BioRxivClient<RateLimitedRequester<ReqwestRequester>> {
    fn default() -> Self {
        Self::new()
    }
}

impl BioRxivClient<RateLimitedRequester<ReqwestRequester>> {
    pub fn new() -> Self {
        Self::new_with_config(&RequestConfig::from_env())
    }

    /// Builds a client whose requests honour `config` (retries, timeouts, and the
    /// cooldown that follows a `429`).
    pub fn new_with_config(config: &RequestConfig) -> Self {
        Self {
            requester: default_requester(MINIMUM_REQUEST_INTERVAL, config),
            base_url: Url::parse(API_URL).expect("built-in bioRxiv URL is valid"),
        }
    }
}

impl<R: Requester> BioRxivClient<R> {
    pub fn with_requester(requester: R) -> Self {
        Self {
            requester,
            base_url: Url::parse(API_URL).expect("built-in bioRxiv URL is valid"),
        }
    }

    pub fn with_requester_and_base_url(requester: R, base_url: impl AsRef<str>) -> Result<Self> {
        Ok(Self {
            requester,
            base_url: Url::parse(base_url.as_ref())
                .map_err(|error| Error::Parse(error.to_string()))?,
        })
    }

    async fn fetch(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        cursor: usize,
    ) -> Result<Response> {
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .map_err(|_| Error::Parse("bioRxiv API URL cannot accept path segments".to_string()))?
            .push(&start_date.format("%Y-%m-%d").to_string())
            .push(&end_date.format("%Y-%m-%d").to_string())
            .push(&cursor.to_string())
            .push("json");

        let body = self.requester.get(&url).await?;
        let response: Response =
            serde_json::from_str(&body).map_err(|error| Error::Parse(error.to_string()))?;
        if let Some(message) = response.messages.first() {
            if message.status != "ok" {
                return Err(Error::Api(message.status.clone()));
            }
        } else {
            return Err(Error::Parse(
                "bioRxiv response is missing its status message".to_string(),
            ));
        }
        Ok(response)
    }
}

impl<R: Requester> PaperSearcher for BioRxivClient<R> {
    fn provider_name(&self) -> &'static str {
        "biorxiv"
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            let end_date = Utc::now().date_naive();
            let start_date = query
                .published_since
                .map(cutoff_start_date)
                .unwrap_or_else(|| {
                    end_date
                        .checked_sub_days(Days::new(DEFAULT_LOOKBACK_DAYS))
                        .unwrap_or(end_date)
                });
            if start_date > end_date {
                return Ok(SearchResults {
                    papers: Vec::new(),
                    total_results: 0,
                    start: query.start.unwrap_or(0),
                    items_per_page: query
                        .max_results
                        .unwrap_or(10)
                        .clamp(1, API_PAGE_SIZE * MAX_PAGES),
                });
            }

            let metadata = self.fetch(start_date, end_date, 0).await?;
            let total_records = metadata
                .messages
                .first()
                .and_then(|message| message.total.as_deref())
                .ok_or_else(|| {
                    Error::Parse("bioRxiv response is missing its total count".to_string())
                })?
                .parse::<usize>()
                .map_err(|error| Error::Parse(error.to_string()))?;
            let mut initial_collection = metadata.collection;

            let page_size = query
                .max_results
                .unwrap_or(10)
                .clamp(1, API_PAGE_SIZE * MAX_PAGES);
            let offset = query.start.unwrap_or(0);
            let target_count = offset.saturating_add(page_size);
            let mut cursor = total_records.saturating_sub(1) / API_PAGE_SIZE * API_PAGE_SIZE;
            let mut seen_dois = HashSet::new();
            let mut matches = Vec::new();
            let mut pages_read = 0;

            loop {
                let collection = if total_records <= API_PAGE_SIZE {
                    std::mem::take(&mut initial_collection)
                } else {
                    self.fetch(start_date, end_date, cursor).await?.collection
                };
                pages_read += 1;
                for record in collection {
                    if !seen_dois.insert(record.doi.to_ascii_lowercase()) {
                        continue;
                    }
                    let paper = record_to_paper(record)?;
                    let score = relevance_score(&query.text, &paper);
                    if query.text.trim().is_empty() || score > 0 {
                        matches.push((paper, score));
                    }
                }

                if matches.len() >= target_count
                    || cursor == 0
                    || pages_read >= MAX_PAGES
                    || total_records <= API_PAGE_SIZE
                {
                    break;
                }
                cursor = cursor.saturating_sub(API_PAGE_SIZE);
            }

            matches.sort_by(|(left, left_score), (right, right_score)| {
                right_score
                    .cmp(left_score)
                    .then_with(|| right.published.cmp(&left.published))
                    .then_with(|| left.id.cmp(&right.id))
            });
            let total_results = matches.len();
            let papers = matches
                .into_iter()
                .skip(offset)
                .take(page_size)
                .map(|(paper, _)| paper)
                .collect();

            Ok(SearchResults {
                total_results,
                papers,
                start: offset,
                items_per_page: page_size,
            })
        })
    }
}

fn cutoff_start_date(cutoff: paper_finder::DateCutoff) -> NaiveDate {
    NaiveDate::from_ymd_opt(
        i32::from(cutoff.year()),
        u32::from(cutoff.month().unwrap_or(1)),
        u32::from(cutoff.day().unwrap_or(1)),
    )
    .expect("DateCutoff guarantees a valid calendar date")
}

fn record_to_paper(record: PaperRecord) -> Result<Paper> {
    if record.doi.trim().is_empty() {
        return Err(Error::Parse(
            "bioRxiv result is missing its DOI".to_string(),
        ));
    }
    let doi = record.doi.trim().to_string();
    let mut links = vec![PaperLink {
        rel: PaperLinkRel::Doi,
        href: format!("https://doi.org/{doi}"),
        content_type: None,
        title: None,
    }];
    if let Some(pdf_url) = record
        .jatsxml
        .as_deref()
        .and_then(|url| url.strip_suffix(".source.xml"))
        .map(|url| format!("{url}.full.pdf"))
    {
        links.push(PaperLink {
            rel: PaperLinkRel::Pdf,
            href: pdf_url,
            content_type: Some("application/pdf".to_string()),
            title: None,
        });
    }

    Ok(Paper {
        id: format!("biorxiv:{doi}"),
        title: record.title.trim().to_string(),
        authors: record
            .authors
            .split(';')
            .map(str::trim)
            .filter(|author| !author.is_empty())
            .map(str::to_string)
            .collect(),
        summary: record.abstract_text.trim().to_string(),
        published: record.date.trim().to_string(),
        doi: Some(doi),
        links,
    })
}

fn relevance_score(query: &str, paper: &Paper) -> usize {
    let terms = query_terms(query);
    if terms.is_empty() {
        return 0;
    }
    let title = paper.title.to_lowercase();
    let summary = paper.summary.to_lowercase();
    terms
        .iter()
        .map(|term| {
            let title_score = usize::from(title.contains(term)) * 3;
            let abstract_score = usize::from(summary.contains(term));
            title_score + abstract_score
        })
        .sum()
}

fn query_terms(query: &str) -> Vec<String> {
    query
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| term.len() > 1)
        .map(str::to_lowercase)
        .filter(|term| {
            !matches!(
                term.as_str(),
                "a" | "an"
                    | "and"
                    | "by"
                    | "for"
                    | "from"
                    | "in"
                    | "of"
                    | "on"
                    | "the"
                    | "to"
                    | "with"
            )
        })
        .collect()
}
