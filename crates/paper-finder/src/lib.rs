mod error;
mod finder;
mod traits;

pub mod testing;

pub use error::{Error, Result};
pub use finder::{PaperFinder, ProviderSearchResult};
pub use paper_models::*;
pub use testing::MockPaperSearcher;
pub use traits::{DownloadFuture, PaperDownloader, PaperSearcher, SearchFuture};
