use anyhow::Result;

const API_URL: &str = "https://export.arxiv.org/api/query";

use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ArxivError {
    #[error("HTTP request failed: {0}")]
    RequestError(#[from] reqwest::Error),

    #[error("URL parsing error: {0}")]
    UrlError(#[from] url::ParseError),

    #[error("XML parsing error: {0}")]
    XmlError(#[from] serde_xml_rs::Error),

    #[error("API error: {0}")]
    ApiError(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortBy {
    Relevance,
    LastUpdatedDate,
    SubmittedDate,
}

impl fmt::Display for SortBy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SortBy::Relevance => write!(f, "relevance"),
            SortBy::LastUpdatedDate => write!(f, "lastUpdatedDate"),
            SortBy::SubmittedDate => write!(f, "submittedDate"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl fmt::Display for SortOrder {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SortOrder::Ascending => write!(f, "ascending"),
            SortOrder::Descending => write!(f, "descending"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Author {
    #[serde(rename = "name")]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Link {
    #[serde(rename = "@href")]
    pub href: String,
    #[serde(rename = "@rel")]
    pub rel: Option<String>,
    #[serde(rename = "@title")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(rename = "id")]
    pub id: String,

    #[serde(rename = "updated")]
    pub updated: String,

    #[serde(rename = "published")]
    pub published: String,

    #[serde(rename = "title")]
    pub title: String,

    #[serde(rename = "summary")]
    pub summary: String,

    #[serde(rename = "author", default)]
    pub authors: Vec<Author>,

    #[serde(rename = "link", default)]
    pub links: Vec<Link>,

    #[serde(rename = "arxiv:doi", default)]
    pub doi: Option<String>,

    #[serde(rename = "arxiv:comment", default)]
    pub comment: Option<String>,

    #[serde(rename = "arxiv:journal_ref", default)]
    pub journal_ref: Option<String>,

    #[serde(rename = "arxiv:primary_category")]
    pub primary_category: String,

    #[serde(rename = "category", default)]
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feed {
    #[serde(rename = "title")]
    pub title: String,

    #[serde(rename = "id")]
    pub id: String,

    #[serde(rename = "updated")]
    pub updated: String,

    #[serde(rename = "entry", default)]
    pub entries: Vec<Entry>,

    #[serde(rename = "opensearch:totalResults")]
    pub total_results: usize,

    #[serde(rename = "opensearch:startIndex")]
    pub start_index: usize,

    #[serde(rename = "opensearch:itemsPerPage")]
    pub items_per_page: usize,
}

pub struct ArxivClient {
    client: Client,
    base_url: String,
}

impl Default for ArxivClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ArxivClient {
    pub fn new() -> Self {
        Self {
            client: Client::new(),
            base_url: "http://export.arxiv.org/api/query".to_string(),
        }
    }

    pub async fn search(
        &self,
        query: &str,
        max_results: Option<usize>,
        start: Option<usize>,
        sort_by: Option<SortBy>,
        sort_order: Option<SortOrder>,
    ) -> Result<Feed, ArxivError> {
        let mut url = Url::parse(&self.base_url)?;

        url.query_pairs_mut()
            .append_pair("search_query", query)
            .append_pair("max_results", &max_results.unwrap_or(10).to_string())
            .append_pair("start", &start.unwrap_or(0).to_string())
            .append_pair("sortBy", &sort_by.unwrap_or(SortBy::Relevance).to_string())
            .append_pair(
                "sortOrder",
                &sort_order.unwrap_or(SortOrder::Descending).to_string(),
            );

        let response = self.client.get(url).send().await?;

        if !response.status().is_success() {
            return Err(ArxivError::ApiError(format!(
                "HTTP error: {}",
                response.status()
            )));
        }

        let body = response.text().await?;
        let feed: Feed = serde_xml_rs::from_str(&body)?;

        Ok(feed)
    }

    pub async fn search_by_id(&self, id: &str) -> Result<Feed, ArxivError> {
        let query = format!("id_list:{}", id);
        self.search(&query, Some(1), None, None, None).await
    }

    pub async fn search_by_author(&self, author: &str) -> Result<Feed, ArxivError> {
        let query = format!("au:{}", author);
        self.search(&query, None, None, None, None).await
    }

    pub async fn search_by_title(&self, title: &str) -> Result<Feed, ArxivError> {
        let query = format!("ti:{}", title);
        self.search(&query, None, None, None, None).await
    }

    pub async fn search_by_category(&self, category: &str) -> Result<Feed, ArxivError> {
        let query = format!("cat:{}", category);
        self.search(&query, None, None, None, None).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_search() {
        let client = ArxivClient::new();
        let result = client
            .search(
                "cat:cs.AI",
                Some(5),
                Some(0),
                Some(SortBy::SubmittedDate),
                Some(SortOrder::Descending),
            )
            .await;
        assert!(result.is_ok());
        let feed = result.unwrap();
        assert!(!feed.entries.is_empty());
        assert!(feed.total_results > 0);
    }

    #[tokio::test]
    async fn test_search_by_id() {
        let client = ArxivClient::new();
        let result = client.search_by_id("2101.00001");
        assert!(result.await.is_ok());
    }
}
