use paper_models::{Paper, PaperLink, PaperLinkRel};
use paper_parsing::{Error, PaperDownloader, PdfDownloader, PdfFetchFuture, PdfFetcher};
use std::sync::{Arc, Mutex};
use url::Url;

#[derive(Clone)]
struct MockPdfFetcher {
    body: Vec<u8>,
    urls: Arc<Mutex<Vec<Url>>>,
}

impl MockPdfFetcher {
    fn new(body: impl Into<Vec<u8>>) -> Self {
        Self {
            body: body.into(),
            urls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn urls(&self) -> Vec<Url> {
        self.urls.lock().unwrap().clone()
    }
}

impl PdfFetcher for MockPdfFetcher {
    fn fetch<'a>(&'a self, url: &'a Url) -> PdfFetchFuture<'a> {
        Box::pin(async move {
            self.urls.lock().unwrap().push(url.clone());
            Ok(self.body.clone())
        })
    }
}

fn paper(links: Vec<PaperLink>) -> Paper {
    Paper {
        id: "sample-paper".to_string(),
        title: "Sample paper".to_string(),
        authors: Vec::new(),
        summary: String::new(),
        published: String::new(),
        doi: None,
        links,
    }
}

#[tokio::test]
async fn downloads_the_pdf_link_and_returns_binary_content() {
    let fetcher = MockPdfFetcher::new(b"%PDF-1.7 bytes".to_vec());
    let downloader = PdfDownloader::with_fetcher(fetcher.clone());
    let paper = paper(vec![
        PaperLink {
            rel: PaperLinkRel::Abstract,
            href: "https://example.test/abstract".to_string(),
            content_type: Some("text/html".to_string()),
            title: None,
        },
        PaperLink {
            rel: PaperLinkRel::Pdf,
            href: "https://example.test/paper.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            title: Some("pdf".to_string()),
        },
    ]);

    let bytes = downloader.download(&paper).await.unwrap();

    assert_eq!(bytes, b"%PDF-1.7 bytes");
    assert_eq!(fetcher.urls()[0].as_str(), "https://example.test/paper.pdf");
}

#[tokio::test]
async fn reports_missing_pdf_links() {
    let downloader = PdfDownloader::with_fetcher(MockPdfFetcher::new(Vec::<u8>::new()));

    let error = downloader.download(&paper(Vec::new())).await.unwrap_err();

    assert!(matches!(error, Error::PdfLinkNotFound(_)));
}

#[tokio::test]
async fn rejects_non_http_pdf_links() {
    let fetcher = MockPdfFetcher::new(Vec::<u8>::new());
    let downloader = PdfDownloader::with_fetcher(fetcher.clone());
    let paper = paper(vec![PaperLink {
        rel: PaperLinkRel::Pdf,
        href: "file:///tmp/paper.pdf".to_string(),
        content_type: Some("application/pdf".to_string()),
        title: None,
    }]);

    let error = downloader.download(&paper).await.unwrap_err();

    assert!(matches!(error, Error::InvalidUrl(_)));
    assert!(fetcher.urls().is_empty());
}

struct FallbackFetcher {
    urls: Arc<Mutex<Vec<Url>>>,
}

impl PdfFetcher for FallbackFetcher {
    fn fetch<'a>(&'a self, url: &'a Url) -> PdfFetchFuture<'a> {
        Box::pin(async move {
            self.urls.lock().unwrap().push(url.clone());
            if url.host_str() == Some("blocked.test") {
                Err(Error::Download("HTTP error: 403 Forbidden".to_string()))
            } else {
                Ok(b"%PDF-1.7 alternate".to_vec())
            }
        })
    }
}

#[tokio::test]
async fn tries_later_pdf_links_after_a_download_failure() {
    let fetcher = FallbackFetcher {
        urls: Arc::new(Mutex::new(Vec::new())),
    };
    let urls = Arc::clone(&fetcher.urls);
    let downloader = PdfDownloader::with_fetcher(fetcher);
    let paper = paper(vec![
        PaperLink {
            rel: PaperLinkRel::Pdf,
            href: "https://blocked.test/paper.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            title: None,
        },
        PaperLink {
            rel: PaperLinkRel::Pdf,
            href: "https://archive.test/paper.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            title: None,
        },
    ]);

    let bytes = downloader.download(&paper).await.unwrap();

    assert_eq!(bytes, b"%PDF-1.7 alternate");
    assert_eq!(urls.lock().unwrap().len(), 2);
}
