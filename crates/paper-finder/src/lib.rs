mod error;
mod finder;
mod traits;

pub mod testing;

pub use error::{Error, Result};
pub use finder::{PaperFinder, ProviderSearchFailure, ProviderSearchResult, RankedSearchResults};
pub use paper_models::*;
pub use testing::MockPaperSearcher;
pub use traits::{PaperSearcher, SearchFuture};
