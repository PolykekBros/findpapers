mod downloader;
mod error;
mod parser;

pub use downloader::{
    DEFAULT_PDF_TIMEOUT, PaperDownloader, PdfDownloader, PdfFetchFuture, PdfFetcher,
    ReqwestPdfFetcher,
};
pub use error::{Error, Result};
pub use parser::{PaperParser, PaperSection, ParsedPaper, PdfParser, Reference};
