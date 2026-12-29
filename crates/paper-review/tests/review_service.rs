use paper_models::{
    CitationStatus, CitationVerification, Evidence, EvidenceClaim, LiteratureSynthesis, Paper,
    PaperLink, PaperReview, RelevanceAssessment, ResearchBrief, SearchTask, StudyType,
};
use paper_parsing::{PaperSection, ParsedPaper, Reference};
use paper_review::{PaperReviewService, ReviewError, testing::MockAgentBackend};

fn brief() -> ResearchBrief {
    ResearchBrief {
        objective: "Review graph methods for paper search".to_string(),
        search_tasks: vec![SearchTask {
            query: "graph methods paper search".to_string(),
            purpose: "Find methods that rank research papers".to_string(),
            key_concepts: vec!["graph methods".to_string()],
            published_since: None,
            max_results: Some(20),
        }],
        inclusion_criteria: vec!["Peer-reviewed research".to_string()],
        exclusion_criteria: Vec::new(),
        uncertainties: vec!["The available sources may be incomplete".to_string()],
    }
}

fn parsed_paper() -> ParsedPaper {
    ParsedPaper {
        paper: Paper {
            id: "paper-1".to_string(),
            title: "Graph Methods for Research".to_string(),
            authors: vec!["A. Author".to_string()],
            summary: "A graph method".to_string(),
            published: "2024".to_string(),
            doi: None,
            links: vec![PaperLink {
                rel: paper_models::PaperLinkRel::Abstract,
                href: "https://example.test/paper-1".to_string(),
                content_type: None,
                title: None,
            }],
        },
        text: "Abstract\nA graph method ranks candidate papers.".to_string(),
        sections: vec![PaperSection {
            title: "Abstract".to_string(),
            text: "A graph method ranks candidate papers.".to_string(),
        }],
        references: vec![Reference {
            label: "1".to_string(),
            text: "A. Writer. Graph ranking. 2022.".to_string(),
        }],
    }
}

fn claim(statement: &str, paper_id: &str, quote: &str) -> EvidenceClaim {
    EvidenceClaim {
        statement: statement.to_string(),
        evidence: vec![Evidence {
            paper_id: paper_id.to_string(),
            section: Some("Abstract".to_string()),
            quote: quote.to_string(),
        }],
        confidence_percent: 85,
        uncertainty: None,
    }
}

fn paper_review() -> PaperReview {
    PaperReview {
        paper_id: "paper-1".to_string(),
        summary: claim(
            "The paper describes a graph method for ranking papers.",
            "paper-1",
            "A graph method ranks candidate papers.",
        ),
        study_type: StudyType::ComputationalModel,
        conditions: vec![EvidenceClaim {
            statement: "The graph is trained on a corpus of 10k abstracts.".to_string(),
            evidence: vec![Evidence {
                paper_id: "paper-1".to_string(),
                section: Some("Methods".to_string()),
                quote: "A corpus of 10k abstracts.".to_string(),
            }],
            confidence_percent: 65,
            uncertainty: None,
        }],
        methods: Vec::new(),
        findings: Vec::new(),
        limitations: vec![EvidenceClaim {
            statement: "The available text does not specify evaluation limits.".to_string(),
            evidence: Vec::new(),
            confidence_percent: 60,
            uncertainty: Some("The parsed text may omit relevant sections.".to_string()),
        }],
        uncertainties: vec!["Only one parsed paper was supplied.".to_string()],
    }
}

fn synthesis() -> LiteratureSynthesis {
    LiteratureSynthesis {
        overview: "Graph methods rank papers, but the evidence base is thin.".to_string(),
        themes: vec![claim(
            "Graph methods can rank papers.",
            "paper-1",
            "A graph method ranks candidate papers.",
        )],
        agreements: Vec::new(),
        disagreements: Vec::new(),
        coverage_gaps: vec![EvidenceClaim {
            statement: "Comparative evidence is missing.".to_string(),
            evidence: Vec::new(),
            confidence_percent: 55,
            uncertainty: Some("Only one paper was available.".to_string()),
        }],
        uncertainties: vec!["This synthesis is limited to the supplied paper.".to_string()],
    }
}

fn citations() -> Vec<CitationVerification> {
    vec![CitationVerification {
        source_paper_id: "paper-1".to_string(),
        reference_label: "1".to_string(),
        reference_text: "A. Writer. Graph ranking. 2022.".to_string(),
        status: CitationStatus::Unmatched,
        matched_paper_id: None,
        candidate_paper_ids: Vec::new(),
        confidence_percent: 70,
        uncertainty: Some("The cited work was not among the supplied papers.".to_string()),
    }]
}

fn backend() -> MockAgentBackend {
    MockAgentBackend::new(brief(), synthesis(), citations()).with_review(paper_review())
}

#[tokio::test]
async fn plans_and_reviews_with_validated_structured_outputs() {
    let service = PaperReviewService::new(backend());
    let plan = service.plan("Review graph approaches").await.unwrap();

    assert_eq!(plan.search_tasks.len(), 1);
    assert_eq!(plan.search_tasks[0].query, "graph methods paper search");

    let parsed = parsed_paper();
    let report = service
        .review_literature(&plan, std::slice::from_ref(&parsed))
        .await
        .unwrap();

    assert_eq!(report.reviews.len(), 1);
    assert_eq!(report.synthesis.themes.len(), 1);
    assert_eq!(report.citations.len(), 1);
    assert_eq!(report.citations[0].status, CitationStatus::Unmatched);
}

#[tokio::test]
async fn repairs_evidence_not_present_in_the_parsed_paper() {
    let mut review = paper_review();
    review.summary.evidence[0].quote = "A quote not in the source".to_string();
    review.findings.push(claim(
        "Grounded finding.",
        "paper-1",
        "A graph method ranks candidate papers.",
    ));
    let backend = backend().with_review(review);
    let service = PaperReviewService::new(backend);

    let repaired = service.review_paper(&parsed_paper()).await.unwrap();

    // The ungrounded quote is dropped and the claim carries an explicit uncertainty.
    assert!(repaired.summary.evidence.is_empty());
    assert_eq!(
        repaired.summary.uncertainty.as_deref(),
        Some(paper_review::UNVERIFIED_NOTE)
    );
    // Grounded evidence survives untouched.
    assert_eq!(repaired.findings.len(), 1);
    assert_eq!(repaired.findings[0].evidence.len(), 1);
}

#[tokio::test]
async fn keeps_other_papers_when_one_review_fails() {
    let mut second = parsed_paper();
    second.paper.id = "paper-2".to_string();
    let service = PaperReviewService::new(backend());

    let report = service
        .review_literature(&brief(), &[parsed_paper(), second])
        .await
        .unwrap();

    // paper-2 has no registered mock review; its failure is recorded, paper-1 survives.
    assert_eq!(report.reviews.len(), 1);
    assert_eq!(report.reviews[0].paper_id, "paper-1");
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.target == "paper-2")
    );
}

#[tokio::test]
async fn rejects_unstructured_or_empty_research_plans() {
    let mut invalid_brief = brief();
    invalid_brief.search_tasks.clear();
    let backend = backend().with_brief(invalid_brief);
    let service = PaperReviewService::new(backend);

    let error = service.plan("Review graph approaches").await.unwrap_err();

    assert!(matches!(error, ReviewError::InvalidOutput(_)));
}

#[tokio::test]
async fn records_failures_when_citation_checks_miss_extracted_references() {
    let backend = backend().with_citations(Vec::new());
    let service = PaperReviewService::new(backend);

    let report = service
        .review_literature(&brief(), &[parsed_paper()])
        .await
        .unwrap();

    assert!(report.citations.is_empty());
    assert!(
        report
            .failures
            .iter()
            .any(|failure| failure.target == "citations"
                && failure.message.contains("0 of 1 extracted references"))
    );
}

fn candidate(id: &str, summary: &str) -> Paper {
    Paper {
        id: id.to_string(),
        title: format!("Candidate {id}"),
        authors: Vec::new(),
        summary: summary.to_string(),
        published: "2024".to_string(),
        doi: None,
        links: Vec::new(),
    }
}

fn verdict(paper_id: &str, relevance_percent: u8, reason: &str) -> RelevanceAssessment {
    RelevanceAssessment {
        paper_id: paper_id.to_string(),
        relevance_percent,
        reason: reason.to_string(),
    }
}

#[tokio::test]
async fn screening_keeps_the_best_candidates_up_to_the_limit() {
    let candidates = vec![
        candidate("paper-a", "Graph ranking of papers."),
        candidate("paper-b", "Unrelated survey of compilers."),
        candidate("paper-c", "Graph ranking with transformers."),
    ];
    let backend = backend().with_relevance(vec![
        verdict("paper-b", 61, "Смежная область."),
        verdict("paper-c", 90, "Прямое применение графов."),
        verdict("paper-a", 90, "Прямое применение графов."),
        verdict("paper-unknown", 100, "Выдуманная работа."),
    ]);
    let service = PaperReviewService::new(backend);

    let selected = service
        .screen_relevance(&brief(), &candidates, 2)
        .await
        .unwrap();

    // Unknown IDs are dropped, the two 90% verdicts win, and the finder order breaks the tie.
    assert_eq!(
        selected
            .iter()
            .map(|assessment| assessment.paper_id.as_str())
            .collect::<Vec<_>>(),
        vec!["paper-a", "paper-c"]
    );
}

#[tokio::test]
async fn screening_applies_the_relevance_threshold_and_repairs_reasons() {
    let candidates = vec![
        candidate("paper-a", "Graph ranking of papers."),
        candidate("paper-b", "A generic review mentioning graphs once."),
    ];
    let objective = brief().objective;
    let strict_backend = backend().with_relevance(vec![
        verdict("paper-a", 40, &objective),
        verdict("paper-b", 10, ""),
    ]);
    let service = PaperReviewService::new(strict_backend).with_min_relevance(50);

    let selected = service
        .screen_relevance(&brief(), &candidates, 10)
        .await
        .unwrap();

    assert!(selected.is_empty());

    let lenient =
        PaperReviewService::new(backend().with_relevance(vec![verdict("paper-a", 70, &objective)]))
            .screen_relevance(&brief(), &candidates, 10)
            .await
            .unwrap();

    // An echoed objective is replaced by something the reader can actually use.
    assert_eq!(lenient.len(), 1);
    assert!(lenient[0].reason.starts_with("from the abstract: "));
}

#[tokio::test]
async fn review_keeps_the_study_kind_conditions_and_synthesis_overview() {
    let service = PaperReviewService::new(backend());
    let report = service
        .review_literature(&brief(), &[parsed_paper()])
        .await
        .unwrap();

    assert_eq!(report.reviews[0].study_type, StudyType::ComputationalModel);
    assert_eq!(report.reviews[0].conditions.len(), 1);
    // The conditions claim has no grounded quote, so it is marked instead of silently dropped.
    assert_eq!(
        report.reviews[0].conditions[0].uncertainty.as_deref(),
        Some(paper_review::UNVERIFIED_NOTE)
    );
    assert_eq!(
        report.synthesis.overview,
        "Graph methods rank papers, but the evidence base is thin."
    );
}
