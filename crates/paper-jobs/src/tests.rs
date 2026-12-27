use crate::{FilesystemArtifactStore, JobStage, JobStatus, ResearchJobService, SqliteJobStore};
use paper_finder::{PaperFinder, PaperSearcher, SearchFuture, SearchQuery, SearchResults};
use paper_models::{
    Evidence, EvidenceClaim, LiteratureSynthesis, Paper, PaperLink, PaperLinkRel, PaperReview,
    ResearchBrief, SearchTask,
};
use paper_parsing::{PaperDownloader, PaperParser, ParsedPaper, PdfFetchFuture};
use paper_report::PdfCompiler;
use paper_review::testing::MockAgentBackend;
use paper_review::{AgentBackend, AgentFuture, ReviewReport};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::Notify;

#[derive(Clone)]
struct FixedSearcher {
    results: SearchResults,
    failure: bool,
}

impl PaperSearcher for FixedSearcher {
    fn provider_name(&self) -> &'static str {
        if self.failure { "failing" } else { "fixture" }
    }

    fn search<'a>(&'a self, _query: &'a SearchQuery) -> SearchFuture<'a> {
        Box::pin(async move {
            if self.failure {
                Err(paper_finder::Error::Api(
                    "fixture provider failed".to_string(),
                ))
            } else {
                Ok(self.results.clone())
            }
        })
    }
}

struct FixedDownloader;

impl PaperDownloader for FixedDownloader {
    fn download<'a>(&'a self, _paper: &'a Paper) -> PdfFetchFuture<'a> {
        Box::pin(async { Ok(b"pdf fixture".to_vec()) })
    }
}

struct FixedParser;

impl PaperParser for FixedParser {
    fn parse(&self, paper: Paper, _pdf: &[u8]) -> paper_parsing::Result<ParsedPaper> {
        Ok(ParsedPaper {
            paper,
            text: "Grounded fixture text".to_string(),
            sections: Vec::new(),
            references: Vec::new(),
        })
    }
}

struct WaitingBackend {
    brief: ResearchBrief,
    started: Arc<Notify>,
    release: Arc<Notify>,
}

impl AgentBackend for WaitingBackend {
    fn plan<'a>(&'a self, _prompt: &'a str) -> AgentFuture<'a, ResearchBrief> {
        Box::pin(async move {
            self.started.notify_one();
            self.release.notified().await;
            Ok(self.brief.clone())
        })
    }

    fn review_paper<'a>(&'a self, _paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview> {
        Box::pin(async { Err(paper_review::ReviewError::Backend("unused".to_string())) })
    }

    fn synthesize<'a>(
        &'a self,
        _brief: &'a ResearchBrief,
        _reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        Box::pin(async { Err(paper_review::ReviewError::Backend("unused".to_string())) })
    }

    fn verify_citations<'a>(
        &'a self,
        _papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<paper_models::CitationVerification>> {
        Box::pin(async { Err(paper_review::ReviewError::Backend("unused".to_string())) })
    }
}

fn brief() -> ResearchBrief {
    ResearchBrief {
        objective: "Study the fixture topic".to_string(),
        search_tasks: vec![SearchTask {
            query: "fixture topic".to_string(),
            purpose: "Find the fixture paper".to_string(),
            key_concepts: vec!["fixture".to_string()],
            published_since: None,
            max_results: Some(5),
        }],
        inclusion_criteria: Vec::new(),
        exclusion_criteria: Vec::new(),
        uncertainties: Vec::new(),
    }
}

fn paper() -> Paper {
    Paper {
        id: "fixture-paper".to_string(),
        title: "Fixture paper on the topic".to_string(),
        authors: vec!["A. Author".to_string()],
        summary: "A fixture summary".to_string(),
        published: "2025-01-01".to_string(),
        doi: None,
        links: vec![PaperLink {
            rel: PaperLinkRel::Pdf,
            href: "https://example.test/fixture.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            title: Some("PDF".to_string()),
        }],
    }
}

fn backend() -> MockAgentBackend {
    let evidence = Evidence {
        paper_id: "fixture-paper".to_string(),
        section: None,
        quote: "Grounded fixture text".to_string(),
    };
    MockAgentBackend::new(
        brief(),
        LiteratureSynthesis {
            themes: Vec::new(),
            agreements: Vec::new(),
            disagreements: Vec::new(),
            coverage_gaps: Vec::new(),
            uncertainties: Vec::new(),
        },
        Vec::new(),
    )
    .with_review(PaperReview {
        paper_id: "fixture-paper".to_string(),
        summary: EvidenceClaim {
            statement: "The fixture paper contains the extracted text".to_string(),
            evidence: vec![evidence],
            confidence_percent: 100,
            uncertainty: None,
        },
        methods: Vec::new(),
        findings: Vec::new(),
        limitations: Vec::new(),
        uncertainties: Vec::new(),
    })
}

fn artifact_root(label: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("paper-jobs-{label}-{}-{nonce}", std::process::id()))
}

fn store() -> Arc<SqliteJobStore> {
    Arc::new(SqliteJobStore::open_in_memory().unwrap())
}

#[tokio::test]
async fn completes_pipeline_and_persists_report_artifacts() {
    let root = artifact_root("complete");
    let artifacts = Arc::new(FilesystemArtifactStore::new(&root));
    let finder = PaperFinder::new(vec![Box::new(FixedSearcher {
        results: SearchResults {
            papers: vec![paper()],
            total_results: 1,
            start: 0,
            items_per_page: 1,
        },
        failure: false,
    })]);
    let store = store();
    let jobs = ResearchJobService::with_pdf_compiler(
        finder,
        FixedDownloader,
        FixedParser,
        backend(),
        Arc::clone(&store),
        Arc::clone(&artifacts),
        PdfCompiler::disabled(),
    );

    let id = jobs.submit("Review fixture topic").await.unwrap();
    let record = jobs.wait(id).await.unwrap();
    assert_eq!(record.status, JobStatus::Completed);
    assert!(record.failures.is_empty());
    assert!(
        record
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "research-brief.json")
    );
    assert!(
        record
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "review-report.json")
    );
    let report_artifact = record
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "review-report.json")
        .unwrap();
    let report: ReviewReport =
        serde_json::from_slice(&artifacts.read(report_artifact).await.unwrap()).unwrap();
    assert_eq!(report.reviews.len(), 1);

    let markdown = record
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "review-report.md")
        .unwrap();
    let markdown = String::from_utf8(artifacts.read(markdown).await.unwrap()).unwrap();
    for column in paper_report::COLUMNS {
        assert!(markdown.contains(column), "missing column {column}");
    }
    assert!(markdown.contains("Fixture paper on the topic"));
    assert!(markdown.contains("A. Author"));
    assert!(markdown.contains("2025"));

    let html = record
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "review-report.html")
        .unwrap();
    let html = String::from_utf8(artifacts.read(html).await.unwrap()).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(
        !record
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "review-report.pdf")
    );
    assert!(
        record
            .events
            .iter()
            .any(|event| { event.kind == crate::JobEventKind::Completed })
    );

    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn review_failure_still_produces_a_metadata_only_report() {
    let root = artifact_root("report-fallback");
    let artifacts = Arc::new(FilesystemArtifactStore::new(&root));
    let finder = PaperFinder::new(vec![Box::new(FixedSearcher {
        results: SearchResults {
            papers: vec![paper()],
            total_results: 1,
            start: 0,
            items_per_page: 1,
        },
        failure: false,
    })]);
    let store = store();
    let jobs = ResearchJobService::with_pdf_compiler(
        finder,
        FixedDownloader,
        FixedParser,
        // No registered review: the backend fails during the reviewing stage.
        MockAgentBackend::new(
            brief(),
            LiteratureSynthesis {
                themes: Vec::new(),
                agreements: Vec::new(),
                disagreements: Vec::new(),
                coverage_gaps: Vec::new(),
                uncertainties: Vec::new(),
            },
            Vec::new(),
        ),
        Arc::clone(&store),
        Arc::clone(&artifacts),
        PdfCompiler::disabled(),
    );

    let id = jobs.submit("Review fixture topic").await.unwrap();
    let record = jobs.wait(id).await.unwrap();
    assert_eq!(record.status, JobStatus::Partial);
    assert!(
        record
            .failures
            .iter()
            .any(|failure| failure.stage == Some(JobStage::Reviewing))
    );
    assert!(
        !record
            .failures
            .iter()
            .any(|failure| failure.stage == Some(JobStage::Reporting))
    );
    assert!(
        !record
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "review-report.json")
    );
    let markdown = record
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "review-report.md")
        .unwrap();
    let markdown = String::from_utf8(artifacts.read(markdown).await.unwrap()).unwrap();
    assert!(markdown.contains("Fixture paper on the topic"));
    assert!(markdown.contains("https://example.test/fixture.pdf"));

    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn provider_failure_is_retained_as_a_partial_result() {
    let root = artifact_root("partial");
    let artifacts = Arc::new(FilesystemArtifactStore::new(&root));
    let results = SearchResults {
        papers: vec![paper()],
        total_results: 1,
        start: 0,
        items_per_page: 1,
    };
    let finder = PaperFinder::new(vec![
        Box::new(FixedSearcher {
            results: results.clone(),
            failure: false,
        }),
        Box::new(FixedSearcher {
            results,
            failure: true,
        }),
    ]);
    let jobs = ResearchJobService::with_pdf_compiler(
        finder,
        FixedDownloader,
        FixedParser,
        backend(),
        store(),
        artifacts,
        PdfCompiler::disabled(),
    );

    let record = jobs.submit("Review fixture topic").await.unwrap();
    let record = jobs.wait(record).await.unwrap();
    assert_eq!(record.status, JobStatus::Partial);
    assert_eq!(record.failures.len(), 1);
    assert_eq!(record.failures[0].source.as_deref(), Some("failing"));

    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn cancellation_stops_at_the_next_pipeline_checkpoint() {
    let root = artifact_root("cancel");
    tokio::fs::create_dir_all(&root).await.unwrap();
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let finder = PaperFinder::new(Vec::new());
    let jobs = ResearchJobService::with_pdf_compiler(
        finder,
        FixedDownloader,
        FixedParser,
        WaitingBackend {
            brief: brief(),
            started: Arc::clone(&started),
            release: Arc::clone(&release),
        },
        store(),
        Arc::new(FilesystemArtifactStore::new(&root)),
        PdfCompiler::disabled(),
    );

    let id = jobs.submit("Review fixture topic").await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), started.notified())
        .await
        .unwrap();
    assert!(jobs.cancel(id).await.unwrap());
    release.notify_one();
    let record = jobs.wait(id).await.unwrap();
    assert_eq!(record.status, JobStatus::Cancelled);
    assert!(
        record
            .events
            .iter()
            .any(|event| { event.kind == crate::JobEventKind::CancellationRequested })
    );
    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[test]
fn sqlite_store_rejects_missing_job_records() {
    let store = SqliteJobStore::open_in_memory().unwrap();
    assert!(store.get_job(99).unwrap().is_none());
}
