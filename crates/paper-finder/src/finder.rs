use crate::{PaperSearcher, Result, SearchQuery, SearchResults};

pub struct ProviderSearchResult {
    pub provider: &'static str,
    pub result: Result<SearchResults>,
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
}
