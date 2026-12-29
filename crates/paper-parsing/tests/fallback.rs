use paper_models::{Paper, PaperLink, PaperLinkRel};
use paper_parsing::{
    DownloadedPaper, Error, FallbackDownloader, FullTextFuture, FullTextSource, PaperDownloader,
    PaperSection, ParsedPaper, PdfDownloader, PdfFetchFuture, PdfFetcher,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use url::Url;

struct FailingFetcher;

impl PdfFetcher for FailingFetcher {
    fn fetch<'a>(&'a self, _url: &'a Url) -> PdfFetchFuture<'a> {
        Box::pin(async { Err(Error::Download("HTTP error: 403 Forbidden".to_string())) })
    }
}

struct HtmlFetcher;

impl PdfFetcher for HtmlFetcher {
    fn fetch<'a>(&'a self, _url: &'a Url) -> PdfFetchFuture<'a> {
        Box::pin(async { Ok(b"<html>Sign in to view this article</html>".to_vec()) })
    }
}

struct CountingSource {
    calls: AtomicUsize,
    answer: Option<String>,
}

impl CountingSource {
    fn new(answer: Option<&str>) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            answer: answer.map(str::to_string),
        }
    }
}

impl FullTextSource for CountingSource {
    fn fetch_fulltext<'a>(&'a self, paper: &'a Paper) -> FullTextFuture<'a> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.answer.as_ref().map(|text| ParsedPaper {
                paper: paper.clone(),
                text: text.clone(),
                sections: vec![PaperSection {
                    title: "Results".to_string(),
                    text: text.clone(),
                }],
                references: Vec::new(),
            }))
        })
    }
}

fn paper(doi: Option<&str>) -> Paper {
    Paper {
        id: "paywalled".to_string(),
        title: "Paywalled paper".to_string(),
        authors: Vec::new(),
        summary: String::new(),
        published: String::new(),
        doi: doi.map(str::to_string),
        links: vec![PaperLink {
            rel: PaperLinkRel::Pdf,
            href: "https://publisher.test/paper.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            title: None,
        }],
    }
}

#[tokio::test]
async fn fallback_answers_when_the_pdf_link_fails() {
    let source = Arc::new(CountingSource::new(Some("Full text from the API.")));
    let downloader = FallbackDownloader::new(
        PdfDownloader::with_fetcher(FailingFetcher),
        vec![source.clone()],
    );

    let downloaded = downloader
        .download_paper(&paper(Some("10.1234/paywalled")))
        .await
        .unwrap();
    match downloaded {
        DownloadedPaper::Parsed(parsed) => {
            assert_eq!(parsed.text, "Full text from the API.");
            assert_eq!(parsed.sections[0].title, "Results");
        }
        DownloadedPaper::Pdf(_) => panic!("expected an already-parsed document"),
    }
    assert_eq!(source.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn html_login_pages_are_treated_as_download_failures() {
    let source = Arc::new(CountingSource::new(Some("Open-access copy.")));
    let downloader = FallbackDownloader::new(
        PdfDownloader::with_fetcher(HtmlFetcher),
        vec![source.clone()],
    );

    let downloaded = downloader
        .download_paper(&paper(Some("10.1234/paywalled")))
        .await
        .unwrap();
    assert!(matches!(downloaded, DownloadedPaper::Parsed(_)));
    assert_eq!(source.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn sources_are_skipped_in_order_and_errors_are_combined() {
    let first = Arc::new(CountingSource::new(None));
    let second = Arc::new(CountingSource::new(Some("Second source text.")));
    let downloader = FallbackDownloader::new(
        PdfDownloader::with_fetcher(FailingFetcher),
        vec![first.clone(), second.clone()],
    );
    let downloaded = downloader
        .download_paper(&paper(Some("10.1234/paywalled")))
        .await
        .unwrap();
    assert!(matches!(downloaded, DownloadedPaper::Parsed(_)));
    assert_eq!(first.calls.load(Ordering::SeqCst), 1);
    assert_eq!(second.calls.load(Ordering::SeqCst), 1);

    let none = Arc::new(CountingSource::new(None));
    let downloader = FallbackDownloader::new(
        PdfDownloader::with_fetcher(FailingFetcher),
        vec![none],
    );
    let error = downloader
        .download_paper(&paper(Some("10.1234/paywalled")))
        .await
        .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("403 Forbidden"));
    assert!(message.contains("no accessible copy"));
}

#[tokio::test]
async fn without_sources_the_original_error_is_kept() {
    let downloader =
        FallbackDownloader::new(PdfDownloader::with_fetcher(FailingFetcher), Vec::new());
    let error = downloader
        .download(&paper(Some("10.1234/paywalled")))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Download(message) if message == "HTTP error: 403 Forbidden"));
}
