use crate::{PaperSearcher, SearchFuture, SearchQuery, SearchResults};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct MockPaperSearcher {
    provider: &'static str,
    results: SearchResults,
    failure: Option<String>,
    queries: Arc<Mutex<Vec<SearchQuery>>>,
}

impl MockPaperSearcher {
    pub fn new(results: SearchResults) -> Self {
        Self {
            provider: "mock",
            results,
            failure: None,
            queries: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn with_provider_name(mut self, provider: &'static str) -> Self {
        self.provider = provider;
        self
    }

    pub fn with_failure(mut self, message: impl Into<String>) -> Self {
        self.failure = Some(message.into());
        self
    }

    pub fn queries(&self) -> Vec<SearchQuery> {
        self.queries.lock().unwrap().clone()
    }
}

impl PaperSearcher for MockPaperSearcher {
    fn provider_name(&self) -> &'static str {
        self.provider
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            self.queries.lock().unwrap().push(query.clone());
            match self.failure.as_ref() {
                Some(message) => Err(crate::Error::Api(message.clone())),
                None => Ok(self.results.clone()),
            }
        })
    }
}
