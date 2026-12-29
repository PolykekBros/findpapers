//! Adapters connecting provider clients to the parsing crate's full-text
//! fallback contract. This is the composition point where provider-specific
//! responses become parsed papers.

use paper_models::Paper;
use paper_parsing::{FullTextFuture, FullTextSource, PdfDownloader, PaperDownloader};
use paper_providers::{ElsevierClient, UnpaywallClient};

/// Finds a legal open-access PDF copy via Unpaywall and parses it like any
/// downloaded PDF.
pub struct UnpaywallSource {
    client: UnpaywallClient,
    downloader: PdfDownloader,
    parser: paper_parsing::PdfParser,
}

impl UnpaywallSource {
    pub fn new(client: UnpaywallClient) -> Self {
        Self {
            client,
            downloader: PdfDownloader::new(),
            parser: paper_parsing::PdfParser::new(),
        }
    }
}

impl FullTextSource for UnpaywallSource {
    fn fetch_fulltext<'a>(&'a self, paper: &'a Paper) -> FullTextFuture<'a> {
        Box::pin(async move {
            let Some(doi) = paper.doi.as_deref() else {
                return Ok(None);
            };
            let Some(pdf_url) = self
                .client
                .open_access_pdf_url(doi)
                .await
                .map_err(|error| paper_parsing::Error::Download(format!("unpaywall: {error}")))?
            else {
                return Ok(None);
            };
            let mut oa_paper = paper.clone();
            oa_paper.links = vec![paper_models::PaperLink {
                rel: paper_models::PaperLinkRel::Pdf,
                href: pdf_url,
                content_type: Some("application/pdf".to_string()),
                title: Some("Unpaywall open-access copy".to_string()),
            }];
            let bytes = self.downloader.download(&oa_paper).await?;
            if !bytes.starts_with(b"%PDF") {
                return Err(paper_parsing::Error::Download(
                    "unpaywall: the open-access link returned no PDF document".to_string(),
                ));
            }
            let parser = self.parser.clone();
            let parsed = tokio::task::spawn_blocking(move || {
                paper_parsing::PaperParser::parse(&parser, oa_paper, &bytes)
            })
            .await
            .map_err(|error| {
                paper_parsing::Error::Parse(format!("unpaywall parser task failed: {error}"))
            })??;
            Ok(Some(parsed))
        })
    }
}

/// Fetches subscribed full text from the Elsevier ScienceDirect API and
/// parses the native XML.
pub struct ElsevierSource {
    client: ElsevierClient,
}

impl ElsevierSource {
    pub fn new(client: ElsevierClient) -> Self {
        Self { client }
    }
}

impl FullTextSource for ElsevierSource {
    fn fetch_fulltext<'a>(&'a self, paper: &'a Paper) -> FullTextFuture<'a> {
        Box::pin(async move {
            let Some(doi) = paper.doi.as_deref() else {
                return Ok(None);
            };
            let Some(xml) = self
                .client
                .fulltext_xml(doi)
                .await
                .map_err(|error| paper_parsing::Error::Download(format!("elsevier: {error}")))?
            else {
                return Ok(None);
            };
            let paper_for_parse = paper.clone();
            let parsed = tokio::task::spawn_blocking(move || {
                paper_parsing::parse_elsevier_fulltext(paper_for_parse, &xml)
            })
            .await
            .map_err(|error| {
                paper_parsing::Error::Parse(format!("elsevier parser task failed: {error}"))
            })??;
            Ok(Some(parsed))
        })
    }
}
