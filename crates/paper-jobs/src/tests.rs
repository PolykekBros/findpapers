use crate::{
    FilesystemArtifactStore, JobStatus, PipelineConfig, ResearchJobService, SqliteJobStore,
};
use paper_finder::{PaperFinder, PaperSearcher, SearchFuture, SearchQuery, SearchResults};
use paper_models::{
    Evidence, EvidenceClaim, LiteratureSynthesis, Paper, PaperLink, PaperLinkRel, PaperReview,
    RelevanceAssessment, ResearchBrief, SearchTask, StudyType,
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
            overview: "A single fixture work; there is nothing to generalize.".to_string(),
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
            evidence: vec![evidence.clone()],
            confidence_percent: 100,
            uncertainty: None,
        },
        study_type: StudyType::Experimental,
        conditions: vec![EvidenceClaim {
            statement: "Measurements at room temperature.".to_string(),
            evidence: vec![evidence.clone()],
            confidence_percent: 90,
            uncertainty: None,
        }],
        methods: Vec::new(),
        findings: vec![EvidenceClaim {
            statement: "The effect reproduces on every sample.".to_string(),
            evidence: vec![evidence.clone()],
            confidence_percent: 85,
            uncertainty: None,
        }],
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
    // The reviewed columns carry the structured review content, not raw text.
    assert!(markdown.contains("Experimental"));
    assert!(markdown.contains("Measurements at room temperature."));
    assert!(markdown.contains("The effect reproduces on every sample."));
    assert!(markdown.contains("## Overall overview"));
    assert!(
        record
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "relevance-screening.json")
    );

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
async fn review_failure_fails_the_job_without_writing_a_report() {
    let root = artifact_root("review-failure");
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
                overview: String::new(),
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
    assert_eq!(record.status, JobStatus::Failed);
    // The user is told what failed, in the field clients display.
    let error = record.error.expect("failed job must carry a message");
    assert!(
        error.contains("no report was produced"),
        "unexpected error: {error}"
    );
    assert!(
        record
            .events
            .iter()
            .any(|event| event.message.contains("no report was produced"))
    );
    // The gathered material is kept, but no report file is produced.
    assert!(
        record
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "search-results.json")
    );
    for name in [
        "review-report.md",
        "review-report.html",
        "review-report.pdf",
    ] {
        assert!(
            !record
                .artifacts
                .iter()
                .any(|artifact| artifact.name == name),
            "unexpected artifact {name}"
        );
    }

    tokio::fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn screening_caps_the_reviewed_papers_at_the_configured_limit() {
    let root = artifact_root("top-n");
    let artifacts = Arc::new(FilesystemArtifactStore::new(&root));
    let candidates: Vec<Paper> = (0..5)
        .map(|index| Paper {
            id: format!("fixture-paper-{index}"),
            title: format!("Fixture paper {index}"),
            authors: vec!["A. Author".to_string()],
            summary: "A fixture summary".to_string(),
            published: "2025-01-01".to_string(),
            doi: None,
            links: Vec::new(),
        })
        .collect();
    // The mock review is registered only for the papers the pipeline should keep.
    let mut agent = MockAgentBackend::new(
        brief(),
        LiteratureSynthesis {
            overview: String::new(),
            themes: Vec::new(),
            agreements: Vec::new(),
            disagreements: Vec::new(),
            coverage_gaps: Vec::new(),
            uncertainties: Vec::new(),
        },
        Vec::new(),
    );
    for candidate in &candidates {
        agent = agent.with_review(PaperReview {
            paper_id: candidate.id.clone(),
            summary: EvidenceClaim {
                statement: "Review of the fixture work.".to_string(),
                evidence: Vec::new(),
                confidence_percent: 80,
                uncertainty: None,
            },
            study_type: StudyType::Experimental,
            conditions: Vec::new(),
            methods: Vec::new(),
            findings: Vec::new(),
            limitations: Vec::new(),
            uncertainties: Vec::new(),
        });
    }
    // Only the two weakest-ranked candidates are relevant enough to survive screening.
    agent = agent.with_relevance(
        candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| RelevanceAssessment {
                paper_id: candidate.id.clone(),
                relevance_percent: if index >= 3 { 90 } else { 10 },
                reason: "relevant to the fixture".to_string(),
            })
            .collect(),
    );
    let finder = PaperFinder::new(vec![Box::new(FixedSearcher {
        results: SearchResults {
            papers: candidates.clone(),
            total_results: candidates.len(),
            start: 0,
            items_per_page: candidates.len(),
        },
        failure: false,
    })]);
    let store = store();
    let jobs = ResearchJobService::with_pipeline_config(
        finder,
        FixedDownloader,
        FixedParser,
        agent,
        Arc::clone(&store),
        Arc::clone(&artifacts),
        PdfCompiler::disabled(),
        PipelineConfig {
            max_reviewed: 2,
            min_relevance_percent: 50,
        },
    );

    let id = jobs.submit("Review fixture topic").await.unwrap();
    let record = jobs.wait(id).await.unwrap();
    assert_eq!(record.status, JobStatus::Completed, "{:?}", record.error);

    let screening = record
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "relevance-screening.json")
        .unwrap();
    let selected: Vec<RelevanceAssessment> =
        serde_json::from_slice(&artifacts.read(screening).await.unwrap()).unwrap();
    assert_eq!(
        selected
            .iter()
            .map(|assessment| assessment.paper_id.as_str())
            .collect::<Vec<_>>(),
        vec!["fixture-paper-3", "fixture-paper-4"]
    );
    // The three rejected candidates were never downloaded or parsed.
    assert_eq!(
        record
            .artifacts
            .iter()
            .filter(|artifact| artifact.name.starts_with("paper-"))
            .count(),
        2
    );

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

#[test]
fn recover_interrupted_jobs_settles_only_unfinished_records() {
    let store = SqliteJobStore::open_in_memory().unwrap();
    let running = store.create_job("running topic").unwrap();
    let finished = store.create_job("finished topic").unwrap();
    store
        .set_status(finished, JobStatus::Completed, None)
        .unwrap();
    store.set_status(running, JobStatus::Running, None).unwrap();

    let recovered = store
        .recover_interrupted_jobs("interrupted by restart")
        .unwrap();

    assert_eq!(recovered, vec![running]);
    let job = store.get_job(running).unwrap().unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.error.as_deref(), Some("interrupted by restart"));
    assert!(
        job.events
            .iter()
            .any(|event| event.message == "interrupted by restart")
    );
    assert_eq!(
        store.get_job(finished).unwrap().unwrap().status,
        JobStatus::Completed
    );
    // A second pass is a no-op.
    assert!(store.recover_interrupted_jobs("again").unwrap().is_empty());
}

struct FailingDownloader;

impl PaperDownloader for FailingDownloader {
    fn download<'a>(&'a self, _paper: &'a Paper) -> PdfFetchFuture<'a> {
        Box::pin(async {
            Err(paper_parsing::Error::Download(
                "HTTP error: 403 Forbidden".to_string(),
            ))
        })
    }
}

struct XmlFullTextSource;

impl paper_parsing::FullTextSource for XmlFullTextSource {
    fn fetch_fulltext<'a>(&'a self, paper: &'a Paper) -> paper_parsing::FullTextFuture<'a> {
        Box::pin(async move {
            Ok(Some(ParsedPaper {
                paper: paper.clone(),
                text: "Grounded fixture text".to_string(),
                sections: Vec::new(),
                references: Vec::new(),
            }))
        })
    }
}

#[tokio::test]
async fn fulltext_fallback_rescues_papers_whose_pdf_download_fails() {
    let root = artifact_root("fulltext-fallback");
    let artifacts = Arc::new(FilesystemArtifactStore::new(&root));
    let mut fixture = paper();
    fixture.doi = Some("10.1234/fixture".to_string());
    let finder = PaperFinder::new(vec![Box::new(FixedSearcher {
        results: SearchResults {
            papers: vec![fixture],
            total_results: 1,
            start: 0,
            items_per_page: 1,
        },
        failure: false,
    })]);
    let store = store();
    let jobs = ResearchJobService::with_fulltext_fallbacks(
        finder,
        FailingDownloader,
        vec![Arc::new(XmlFullTextSource)],
        FixedParser,
        backend(),
        Arc::clone(&store),
        Arc::clone(&artifacts),
        PdfCompiler::disabled(),
        PipelineConfig::default(),
    );

    let id = jobs.submit("Review fixture topic").await.unwrap();
    let record = jobs.wait(id).await.unwrap();
    assert_eq!(record.status, JobStatus::Completed);
    assert!(record.failures.is_empty());
    let text_artifact = record
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "paper-0001.txt")
        .expect("parsed fallback text artifact");
    let text = String::from_utf8(artifacts.read(text_artifact).await.unwrap()).unwrap();
    assert_eq!(text, "Grounded fixture text");

    tokio::fs::remove_dir_all(root).await.unwrap();
}
