use crate::{PaperSearcher, Requester, Result, SearchQuery, SearchResults};
use std::sync::{Arc, Mutex};
use url::Url;

#[derive(Clone, Debug)]
pub struct MockRequester {
    body: Arc<String>,
    urls: Arc<Mutex<Vec<Url>>>,
}

impl MockRequester {
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: Arc::new(body.into()),
            urls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn urls(&self) -> Vec<Url> {
        self.urls.lock().unwrap().clone()
    }
}

impl Requester for MockRequester {
    async fn get(&self, url: &Url) -> Result<String> {
        self.urls.lock().unwrap().push(url.clone());
        Ok((*self.body).clone())
    }

    async fn get_bytes(&self, url: &Url) -> Result<Vec<u8>> {
        self.urls.lock().unwrap().push(url.clone());
        Ok((*self.body).as_bytes().to_vec())
    }
}

#[derive(Clone, Debug)]
pub struct MockPaperSearcher {
    results: SearchResults,
    queries: Arc<Mutex<Vec<SearchQuery>>>,
}

impl MockPaperSearcher {
    pub fn new(results: SearchResults) -> Self {
        Self {
            results,
            queries: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn queries(&self) -> Vec<SearchQuery> {
        self.queries.lock().unwrap().clone()
    }
}

impl PaperSearcher for MockPaperSearcher {
    async fn search(&self, query: &SearchQuery) -> Result<SearchResults> {
        self.queries.lock().unwrap().push(query.clone());
        Ok(self.results.clone())
    }
}
