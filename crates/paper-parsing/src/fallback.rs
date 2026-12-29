//! DOI-based full-text fallbacks for papers whose PDF link is missing or
//! unreachable (typically paywalled publisher pages). Sources are injected;
//! the provider clients live in `paper-providers` and are adapted at the
//! composition root.

use crate::{Error, ParsedPaper, Result};
use paper_models::Paper;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FullTextFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<ParsedPaper>>> + Send + 'a>>;

/// A source that can produce a parsed full-text document for a paper (by DOI
/// or an open-access link). `Ok(None)` means the source knows no accessible
/// copy. Implementations parse their native format themselves.
pub trait FullTextSource: Send + Sync {
    fn fetch_fulltext<'a>(&'a self, paper: &'a Paper) -> FullTextFuture<'a>;
}

/// A download result: either raw PDF bytes for the regular parser, or a
/// document a fallback source already parsed from its native format.
#[derive(Debug)]
pub enum DownloadedPaper {
    Pdf(Vec<u8>),
    Parsed(Box<ParsedPaper>),
}

/// Downloads the paper's PDF link; when that fails, asks each full-text
/// source in order and keeps the first parsed document found.
pub struct FallbackDownloader<D> {
    primary: D,
    sources: Vec<Arc<dyn FullTextSource>>,
}

impl<D> FallbackDownloader<D> {
    pub fn new(primary: D, sources: Vec<Arc<dyn FullTextSource>>) -> Self {
        Self { primary, sources }
    }
}

impl<D: crate::PaperDownloader> crate::PaperDownloader for FallbackDownloader<D> {
    fn download<'a>(&'a self, paper: &'a Paper) -> crate::PdfFetchFuture<'a> {
        Box::pin(async move {
            match self.download_paper(paper).await? {
                DownloadedPaper::Pdf(bytes) => Ok(bytes),
                DownloadedPaper::Parsed(parsed) => Ok(parsed.text.into_bytes()),
            }
        })
    }
}

impl<D: crate::PaperDownloader> FallbackDownloader<D> {
    pub async fn download_paper(&self, paper: &Paper) -> Result<DownloadedPaper> {
        let primary_error = match self.primary.download(paper).await {
            Ok(bytes) if bytes.starts_with(b"%PDF") || self.sources.is_empty() => {
                return Ok(DownloadedPaper::Pdf(bytes));
            }
            // Paywalled "PDF" links often answer 200 with an HTML login page.
            Ok(_) => Error::Download("the link returned no PDF document".to_string()),
            Err(error) => error,
        };
        if self.sources.is_empty() {
            return Err(primary_error);
        }
        let mut notes: Vec<String> = Vec::new();
        for source in &self.sources {
            match source.fetch_fulltext(paper).await {
                Ok(Some(parsed)) => return Ok(DownloadedPaper::Parsed(Box::new(parsed))),
                Ok(None) => notes.push("no accessible copy".to_string()),
                Err(error) => notes.push(error.to_string()),
            }
        }
        Err(Error::Download(format!(
            "{primary_error}; full-text fallbacks: {}",
            notes.join("; ")
        )))
    }
}
