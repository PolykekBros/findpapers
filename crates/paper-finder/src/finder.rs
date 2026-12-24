use crate::{PaperSearcher, Result, SearchQuery, SearchResults};
use paper_models::Paper;
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub struct ProviderSearchResult {
    pub provider: &'static str,
    pub result: Result<SearchResults>,
}

#[derive(Debug)]
pub struct ProviderSearchFailure {
    pub provider: &'static str,
    pub message: String,
}

#[derive(Debug)]
pub struct RankedSearchResults {
    pub results: SearchResults,
    pub provider_errors: Vec<ProviderSearchFailure>,
}

pub struct PaperFinder {
    providers: Vec<Box<dyn PaperSearcher>>,
}

impl PaperFinder {
    pub fn new(providers: Vec<Box<dyn PaperSearcher>>) -> Self {
        Self { providers }
    }

    pub async fn search(&self, query: &SearchQuery) -> Vec<ProviderSearchResult> {
        let mut results = Vec::with_capacity(self.providers.len());
        for provider in &self.providers {
            results.push(ProviderSearchResult {
                provider: provider.provider_name(),
                result: provider.search(query).await,
            });
        }
        results
    }

    pub async fn search_ranked(&self, query: &SearchQuery) -> RankedSearchResults {
        let outcomes = self.search(query).await;
        let mut provider_errors = Vec::new();
        let mut papers = Vec::new();
        for outcome in outcomes {
            match outcome.result {
                Ok(results) => papers.extend(results.papers),
                Err(error) => provider_errors.push(ProviderSearchFailure {
                    provider: outcome.provider,
                    message: error.to_string(),
                }),
            }
        }
        RankedSearchResults {
            results: Self::rank_papers(query, papers),
            provider_errors,
        }
    }

    pub fn rank_papers(query: &SearchQuery, papers: Vec<Paper>) -> SearchResults {
        let mut papers = papers
            .into_iter()
            .filter(|paper| {
                query
                    .published_since
                    .is_none_or(|cutoff| is_after_cutoff(&paper.published, cutoff))
            })
            .map(|paper| {
                let score = relevance_score(&query.text, &paper);
                (paper, score)
            })
            .collect::<Vec<_>>();

        papers.sort_by(|(left, left_score), (right, right_score)| {
            right_score
                .cmp(left_score)
                .then_with(|| normalize_text(&left.title).cmp(&normalize_text(&right.title)))
                .then_with(|| parsed_date(&right.published).cmp(&parsed_date(&left.published)))
                .then_with(|| left.id.cmp(&right.id))
        });

        let mut identities = HashSet::new();
        let mut title_year_identities: HashMap<String, (bool, HashSet<String>)> = HashMap::new();
        let mut deduplicated = Vec::new();
        for (paper, _) in papers {
            let doi = paper.doi.as_deref().and_then(normalize_doi);
            let mut keys = Vec::new();
            if let Some(doi) = &doi {
                keys.push(format!("doi:{doi}"));
            }
            let id = paper.id.trim().trim_end_matches('/');
            if !id.is_empty() {
                keys.push(format!("id:{id}"));
            }
            if keys.iter().any(|key| identities.contains(key)) {
                continue;
            }

            let title_year = title_year_key(&paper);
            let duplicate_by_title = title_year.as_ref().is_some_and(|key| {
                title_year_identities.get(key).is_some_and(
                    |(seen_without_doi, seen_dois)| match doi.as_ref() {
                        Some(doi) => *seen_without_doi || seen_dois.contains(doi),
                        None => *seen_without_doi || seen_dois.len() == 1,
                    },
                )
            });
            if duplicate_by_title {
                continue;
            }

            identities.extend(keys);
            if let Some(key) = title_year {
                let (seen_without_doi, seen_dois) = title_year_identities.entry(key).or_default();
                if let Some(doi) = doi {
                    seen_dois.insert(doi);
                } else {
                    *seen_without_doi = true;
                }
            }
            deduplicated.push(paper);
        }
        let papers = deduplicated;
        let total_results = papers.len();

        SearchResults {
            papers,
            total_results,
            start: 0,
            items_per_page: total_results,
        }
    }
}

fn relevance_score(query: &str, paper: &Paper) -> usize {
    let query_text = normalize_text(query);
    let terms = query_text
        .split_whitespace()
        .filter(|term| term.len() > 1)
        .collect::<Vec<_>>();
    let title = normalize_text(&paper.title);
    let summary = normalize_text(&paper.summary);
    let title_terms = title.split_whitespace().collect::<HashSet<_>>();
    let summary_terms = summary.split_whitespace().collect::<HashSet<_>>();

    let title_score = terms
        .iter()
        .filter(|term| title_terms.contains(*term))
        .count()
        * 10;
    let summary_score = terms
        .iter()
        .filter(|term| summary_terms.contains(*term))
        .count();
    let phrase_score = if !query_text.is_empty() && title.contains(&query_text) {
        20
    } else {
        0
    };

    title_score + summary_score + phrase_score
}

fn title_year_key(paper: &Paper) -> Option<String> {
    let title = normalize_text(&paper.title);
    if title.len() >= 20
        && title.split_whitespace().count() >= 3
        && let Some((year, _, _)) = parsed_date(&paper.published)
    {
        return Some(format!("{title}:{year}"));
    }
    None
}

fn normalize_doi(doi: &str) -> Option<String> {
    let doi = doi.trim().to_ascii_lowercase();
    let doi = doi
        .strip_prefix("https://doi.org/")
        .or_else(|| doi.strip_prefix("http://doi.org/"))
        .or_else(|| doi.strip_prefix("doi:"))
        .unwrap_or(&doi)
        .trim()
        .trim_end_matches(['.', ',', ';', ')'])
        .to_string();
    (!doi.is_empty()).then_some(doi)
}

fn normalize_text(text: &str) -> String {
    let mut normalized = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() {
            normalized.extend(character.to_lowercase());
        } else {
            normalized.push(' ');
        }
    }
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parsed_date(date: &str) -> Option<(u16, u8, u8)> {
    let date = date.trim().split(['T', ' ']).next()?;
    let mut parts = date.split('-');
    let year = parts.next()?.parse::<u16>().ok()?;
    let month = parts
        .next()
        .map(str::parse::<u8>)
        .transpose()
        .ok()?
        .unwrap_or(1);
    let day = parts
        .next()
        .map(str::parse::<u8>)
        .transpose()
        .ok()?
        .unwrap_or(1);
    let cutoff = paper_models::DateCutoff::new(year, Some(month), Some(day))?;
    Some((cutoff.year(), cutoff.month()?, cutoff.day()?))
}

fn is_after_cutoff(date: &str, cutoff: paper_models::DateCutoff) -> bool {
    let Some(date) = parsed_date(date) else {
        return false;
    };
    let cutoff = (
        cutoff.year(),
        cutoff.month().unwrap_or(1),
        cutoff.day().unwrap_or(1),
    );
    date >= cutoff
}
