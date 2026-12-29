//! Download-and-parse step of the pipeline. Plain downloaders produce PDF
//! bytes for the injected parser; a [`FallbackDownloader`] may instead return
//! a document a full-text source already parsed from its native format.

use paper_models::Paper;
use paper_parsing::{DownloadedPaper, FallbackDownloader, PaperParser, ParsedPaper};
use std::{future::Future, pin::Pin, sync::Arc};

pub type ParsedPaperFuture<'a> =
    Pin<Box<dyn Future<Output = paper_parsing::Result<ParsedPaper>> + Send + 'a>>;

/// Downloads a paper and returns it parsed. Construct one with [`plain`] for
/// an ordinary PDF downloader or [`with_fallbacks`] when full-text sources
/// should answer for papers whose PDF link fails.
pub struct FullTextDownloader {
    imp: Box<dyn FullTextDownloaderImpl>,
}

impl FullTextDownloader {
    pub async fn download_parsed(
        &self,
        paper: &Paper,
        parser: Arc<dyn PaperParser + Send + Sync>,
    ) -> paper_parsing::Result<ParsedPaper> {
        self.imp.download_parsed(paper, parser).await
    }
}

/// Wraps a plain PDF downloader: download bytes, then run the injected parser.
pub fn plain(downloader: impl paper_parsing::PaperDownloader + 'static) -> FullTextDownloader {
    FullTextDownloader {
        imp: Box::new(PlainDownloader { downloader }),
    }
}

/// Wraps a downloader with full-text fallback sources. Documents a source
/// already parsed from its native format skip the PDF parser.
pub fn with_fallbacks<D: paper_parsing::PaperDownloader + 'static>(
    downloader: FallbackDownloader<D>,
) -> FullTextDownloader {
    FullTextDownloader {
        imp: Box::new(FallbackPipeline { downloader }),
    }
}

trait FullTextDownloaderImpl: Send + Sync {
    fn download_parsed<'a>(
        &'a self,
        paper: &'a Paper,
        parser: Arc<dyn PaperParser + Send + Sync>,
    ) -> ParsedPaperFuture<'a>;
}

struct PlainDownloader<D> {
    downloader: D,
}

impl<D: paper_parsing::PaperDownloader + 'static> FullTextDownloaderImpl for PlainDownloader<D> {
    fn download_parsed<'a>(
        &'a self,
        paper: &'a Paper,
        parser: Arc<dyn PaperParser + Send + Sync>,
    ) -> ParsedPaperFuture<'a> {
        Box::pin(async move {
            let bytes = self.downloader.download(paper).await?;
            parse_blocking(paper.clone(), parser, bytes).await
        })
    }
}

struct FallbackPipeline<D> {
    downloader: FallbackDownloader<D>,
}

impl<D: paper_parsing::PaperDownloader + 'static> FullTextDownloaderImpl for FallbackPipeline<D> {
    fn download_parsed<'a>(
        &'a self,
        paper: &'a Paper,
        parser: Arc<dyn PaperParser + Send + Sync>,
    ) -> ParsedPaperFuture<'a> {
        Box::pin(async move {
            match self.downloader.download_paper(paper).await? {
                DownloadedPaper::Pdf(bytes) => parse_blocking(paper.clone(), parser, bytes).await,
                DownloadedPaper::Parsed(parsed) => Ok(*parsed),
            }
        })
    }
}

async fn parse_blocking(
    paper: Paper,
    parser: Arc<dyn PaperParser + Send + Sync>,
    bytes: Vec<u8>,
) -> paper_parsing::Result<ParsedPaper> {
    tokio::task::spawn_blocking(move || parser.parse(paper, &bytes))
        .await
        .map_err(|error| paper_parsing::Error::Parse(format!("parser task failed: {error}")))?
}
