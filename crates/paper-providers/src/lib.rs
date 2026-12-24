pub mod arxiv;
pub mod crossref;
mod requester;
pub mod testing;

pub use arxiv::ArxivClient;
pub use crossref::CrossrefClient;
pub use requester::{RequestFuture, Requester, ReqwestRequester};
pub use testing::MockRequester;
