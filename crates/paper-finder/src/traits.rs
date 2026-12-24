use crate::{Paper, Result, SearchQuery, SearchResults};
use std::future::Future;
use std::pin::Pin;

pub type SearchFuture<'a> = Pin<Box<dyn Future<Output = Result<SearchResults>> + Send + 'a>>;
pub type DownloadFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + 'a>>;

pub trait PaperSearcher: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a>;
}

pub trait PaperDownloader: Send + Sync {
    fn download<'a>(&'a self, paper: &'a Paper) -> DownloadFuture<'a>;
}
