mod downloader;
mod error;
mod fallback;
mod fulltext;
mod parser;

pub use downloader::{
    DEFAULT_PDF_TIMEOUT, PaperDownloader, PdfDownloader, PdfFetchFuture, PdfFetcher,
    ReqwestPdfFetcher,
};
pub use error::{Error, Result};
pub use fallback::{DownloadedPaper, FallbackDownloader, FullTextFuture, FullTextSource};
pub use fulltext::parse_elsevier_fulltext;
pub use parser::{PaperParser, PaperSection, ParsedPaper, PdfParser, Reference};
