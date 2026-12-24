pub mod arxiv;
pub mod error;
pub mod models;
pub mod providers;
pub mod testing;
pub mod traits;

pub use arxiv::ArxivClient;
pub use error::{Error, Result};
pub use models::{Paper, PaperLink, PaperLinkRel, SearchQuery, SearchResults, SortBy, SortOrder};
pub use providers::CrossrefClient;
pub use testing::{MockPaperSearcher, MockRequester};
pub use traits::{PaperDownloader, PaperSearcher, Requester, ReqwestRequester};
