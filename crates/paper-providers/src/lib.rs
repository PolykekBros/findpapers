pub mod arxiv;
pub mod biorxiv;
pub mod crossref;
pub mod openalex;
mod requester;
pub mod semantic_scholar;
pub mod testing;

pub use arxiv::ArxivClient;
pub use biorxiv::BioRxivClient;
pub use crossref::CrossrefClient;
pub use openalex::OpenAlexClient;
pub use requester::{RateLimitedRequester, RequestFuture, Requester, ReqwestRequester};
pub use semantic_scholar::SemanticScholarClient;
pub use testing::MockRequester;
