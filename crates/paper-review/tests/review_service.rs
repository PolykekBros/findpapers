use paper_models::{
    CitationStatus, CitationVerification, Evidence, EvidenceClaim, LiteratureSynthesis, Paper,
    PaperLink, PaperReview, ResearchBrief, SearchTask,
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
async fn rejects_evidence_not_present_in_the_parsed_paper() {
    let mut review = paper_review();
    review.summary.evidence[0].quote = "A quote not in the source".to_string();
    let backend = backend().with_review(review);
    let service = PaperReviewService::new(backend);

    let error = service.review_paper(&parsed_paper()).await.unwrap_err();

    assert!(matches!(error, ReviewError::InvalidOutput(_)));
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
async fn rejects_citation_checks_that_do_not_cover_extracted_references() {
    let backend = backend().with_citations(Vec::new());
    let service = PaperReviewService::new(backend);

    let error = service
        .review_literature(&brief(), &[parsed_paper()])
        .await
        .unwrap_err();

    assert!(matches!(error, ReviewError::InvalidOutput(_)));
}
