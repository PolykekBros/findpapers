pub mod arxiv;
pub mod biorxiv;
pub mod crossref;
pub mod elsevier;
pub mod openalex;
mod requester;
pub mod semantic_scholar;
pub mod testing;
pub mod unpaywall;

pub use arxiv::ArxivClient;
pub use biorxiv::BioRxivClient;
pub use crossref::CrossrefClient;
pub use elsevier::ElsevierClient;
pub use openalex::OpenAlexClient;
pub use requester::{
    DEFAULT_COOLDOWN, DEFAULT_INITIAL_BACKOFF, DEFAULT_MAX_COOLDOWN, DEFAULT_MAX_RETRIES,
    DEFAULT_MAX_RETRY_DELAY, DEFAULT_TIMEOUT, RateLimitedRequester, RequestConfig, RequestFuture,
    Requester, ReqwestRequester, ThrottleSignal, default_requester,
};
pub use semantic_scholar::SemanticScholarClient;
pub use testing::MockRequester;
pub use unpaywall::UnpaywallClient;
