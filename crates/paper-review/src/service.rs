use crate::{AgentBackend, Result, ReviewError};
use paper_models::{
    CitationStatus, CitationVerification, Evidence, EvidenceClaim, LiteratureSynthesis,
    PaperReview, ResearchBrief,
};
use paper_parsing::ParsedPaper;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Note attached to a claim whose quoted evidence could not be grounded in the paper text.
pub const UNVERIFIED_NOTE: &str = "точное цитатное подтверждение в тексте не найдено";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFailure {
    pub target: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewReport {
    pub reviews: Vec<PaperReview>,
    pub synthesis: LiteratureSynthesis,
    pub citations: Vec<CitationVerification>,
    /// Per-stage problems that were repaired or skipped instead of aborting the review.
    #[serde(default)]
    pub failures: Vec<ReviewFailure>,
}

pub struct PaperReviewService<B> {
    backend: B,
}

impl<B: AgentBackend> PaperReviewService<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    pub async fn plan(&self, prompt: &str) -> Result<ResearchBrief> {
        self.plan_using(prompt, None).await
    }

    pub async fn plan_with_model(&self, prompt: &str, model: &str) -> Result<ResearchBrief> {
        self.plan_using(prompt, Some(model)).await
    }

    async fn plan_using(&self, prompt: &str, model: Option<&str>) -> Result<ResearchBrief> {
        if prompt.trim().is_empty() {
            return Err(ReviewError::InvalidInput(
                "research prompt must not be empty".to_string(),
            ));
        }
        let brief = match model {
            Some(model) => self.backend.plan_with_model(prompt, model).await?,
            None => self.backend.plan(prompt).await?,
        };
        validate_brief(&brief)?;
        Ok(brief)
    }

    pub async fn review_paper(&self, paper: &ParsedPaper) -> Result<PaperReview> {
        self.review_paper_using(paper, None).await
    }

    pub async fn review_paper_with_model(
        &self,
        paper: &ParsedPaper,
        model: &str,
    ) -> Result<PaperReview> {
        self.review_paper_using(paper, Some(model)).await
    }

    async fn review_paper_using(
        &self,
        paper: &ParsedPaper,
        model: Option<&str>,
    ) -> Result<PaperReview> {
        if paper.paper.id.trim().is_empty() || paper.text.trim().is_empty() {
            return Err(ReviewError::InvalidInput(
                "parsed paper must have a non-empty ID and text".to_string(),
            ));
        }
        let review = match model {
            Some(model) => self.backend.review_paper_with_model(paper, model).await?,
            None => self.backend.review_paper(paper).await?,
        };
        let mut papers = HashMap::with_capacity(1);
        papers.insert(paper.paper.id.as_str(), paper);
        Ok(repair_paper_review(review, paper, &papers))
    }

    pub async fn review_literature(
        &self,
        brief: &ResearchBrief,
        papers: &[ParsedPaper],
    ) -> Result<ReviewReport> {
        self.review_literature_using(brief, papers, None).await
    }

    pub async fn review_literature_with_model(
        &self,
        brief: &ResearchBrief,
        papers: &[ParsedPaper],
        model: &str,
    ) -> Result<ReviewReport> {
        self.review_literature_using(brief, papers, Some(model))
            .await
    }

    async fn review_literature_using(
        &self,
        brief: &ResearchBrief,
        papers: &[ParsedPaper],
        model: Option<&str>,
    ) -> Result<ReviewReport> {
        validate_brief(brief)?;
        if papers.is_empty() {
            return Err(ReviewError::InvalidInput(
                "at least one parsed paper is required".to_string(),
            ));
        }

        let mut paper_map = HashMap::with_capacity(papers.len());
        for paper in papers {
            if paper.paper.id.trim().is_empty()
                || paper.text.trim().is_empty()
                || paper_map.insert(paper.paper.id.as_str(), paper).is_some()
            {
                return Err(ReviewError::InvalidInput(
                    "parsed papers must have unique, non-empty IDs and text".to_string(),
                ));
            }
            if paper.references.iter().any(|reference| {
                reference.label.trim().is_empty() || reference.text.trim().is_empty()
            }) {
                return Err(ReviewError::InvalidInput(format!(
                    "references in paper {} must have labels and text",
                    paper.paper.id
                )));
            }
        }

        // One malformed backend answer must not discard the whole literature review:
        // collect per-paper failures and continue with whatever succeeded.
        let mut reviews = Vec::with_capacity(papers.len());
        let mut failures = Vec::new();
        for paper in papers {
            match self.review_paper_using(paper, model).await {
                Ok(review) => reviews.push(review),
                Err(error) => failures.push(ReviewFailure {
                    target: paper.paper.id.clone(),
                    message: error.to_string(),
                }),
            }
        }

        let mut synthesis = LiteratureSynthesis {
            themes: Vec::new(),
            agreements: Vec::new(),
            disagreements: Vec::new(),
            coverage_gaps: Vec::new(),
            uncertainties: Vec::new(),
        };
        if reviews.is_empty() {
            failures.push(ReviewFailure {
                target: "synthesis".to_string(),
                message: "no paper reviews succeeded, skipping synthesis".to_string(),
            });
        } else {
            let synthesis_result = match model {
                Some(model) => {
                    self.backend
                        .synthesize_with_model(brief, &reviews, model)
                        .await
                }
                None => self.backend.synthesize(brief, &reviews).await,
            };
            match synthesis_result {
                Ok(value) => synthesis = repair_synthesis(value, &paper_map),
                Err(error) => failures.push(ReviewFailure {
                    target: "synthesis".to_string(),
                    message: error.to_string(),
                }),
            }
        }

        let citations_result = match model {
            Some(model) => {
                self.backend
                    .verify_citations_with_model(papers, model)
                    .await
            }
            None => self.backend.verify_citations(papers).await,
        };
        let citations = match citations_result {
            Ok(value) => repair_citations(value, papers, &paper_map),
            Err(error) => {
                failures.push(ReviewFailure {
                    target: "citations".to_string(),
                    message: error.to_string(),
                });
                Vec::new()
            }
        };
        let expected_references = papers
            .iter()
            .map(|paper| paper.references.len())
            .sum::<usize>();
        if citations.len() < expected_references {
            failures.push(ReviewFailure {
                target: "citations".to_string(),
                message: format!(
                    "citation verification covered {} of {} extracted references",
                    citations.len(),
                    expected_references
                ),
            });
        }

        Ok(ReviewReport {
            reviews,
            synthesis,
            citations,
            failures,
        })
    }
}

fn repair_paper_review(
    mut review: PaperReview,
    paper: &ParsedPaper,
    papers: &HashMap<&str, &ParsedPaper>,
) -> PaperReview {
    if review.paper_id.trim().is_empty() || review.paper_id != paper.paper.id {
        review.paper_id = paper.paper.id.clone();
    }
    review.summary = repair_claim(review.summary, papers);
    for claims in [
        &mut review.methods,
        &mut review.findings,
        &mut review.limitations,
    ] {
        *claims = claims
            .drain(..)
            .map(|claim| repair_claim(claim, papers))
            .filter(|claim| !claim.statement.trim().is_empty())
            .collect();
    }
    review.uncertainties.retain(|text| !text.trim().is_empty());
    review
}

fn repair_claim(claim: EvidenceClaim, papers: &HashMap<&str, &ParsedPaper>) -> EvidenceClaim {
    let statement = claim.statement.trim().to_string();
    let confidence_percent = claim.confidence_percent.min(100);
    let had_evidence = !claim.evidence.is_empty();
    let evidence = repair_evidence(claim.evidence, papers);
    let mut uncertainty = claim
        .uncertainty
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    if had_evidence && evidence.is_empty() {
        uncertainty = Some(match uncertainty.take() {
            Some(existing) if existing.contains(UNVERIFIED_NOTE) => existing,
            Some(existing) => format!("{existing}; {UNVERIFIED_NOTE}"),
            None => UNVERIFIED_NOTE.to_string(),
        });
    }
    EvidenceClaim {
        statement,
        confidence_percent,
        evidence,
        uncertainty,
    }
}

fn repair_evidence(evidence: Vec<Evidence>, papers: &HashMap<&str, &ParsedPaper>) -> Vec<Evidence> {
    evidence
        .into_iter()
        .filter_map(|item| {
            let paper_id = item.paper_id.trim();
            let quote = item.quote.trim();
            if paper_id.is_empty() || quote.is_empty() {
                return None;
            }
            let paper = papers.get(paper_id)?;
            if !paper.text.contains(quote) {
                return None;
            }
            let section = item.section.as_deref().and_then(|title| {
                if paper.sections.iter().any(|section| {
                    section.title.eq_ignore_ascii_case(title) && section.text.contains(quote)
                }) {
                    return Some(title.to_string());
                }
                // The model named a section that does not contain the quote; fall back to
                // the section that actually does, if any.
                paper
                    .sections
                    .iter()
                    .find(|section| section.text.contains(quote))
                    .map(|section| section.title.clone())
            });
            Some(Evidence {
                paper_id: paper_id.to_string(),
                quote: quote.to_string(),
                section,
            })
        })
        .collect()
}

fn repair_synthesis(
    synthesis: LiteratureSynthesis,
    papers: &HashMap<&str, &ParsedPaper>,
) -> LiteratureSynthesis {
    let repair_list = |claims: Vec<EvidenceClaim>| {
        claims
            .into_iter()
            .map(|claim| repair_claim(claim, papers))
            .filter(|claim| !claim.statement.trim().is_empty())
            .collect::<Vec<_>>()
    };
    LiteratureSynthesis {
        themes: repair_list(synthesis.themes),
        agreements: repair_list(synthesis.agreements),
        disagreements: repair_list(synthesis.disagreements),
        coverage_gaps: repair_list(synthesis.coverage_gaps),
        uncertainties: synthesis
            .uncertainties
            .into_iter()
            .filter(|text| !text.trim().is_empty())
            .collect(),
    }
}

fn repair_citations(
    citations: Vec<CitationVerification>,
    papers: &[ParsedPaper],
    paper_map: &HashMap<&str, &ParsedPaper>,
) -> Vec<CitationVerification> {
    let expected = papers
        .iter()
        .flat_map(|paper| {
            paper.references.iter().map(|reference| {
                (
                    paper.paper.id.clone(),
                    reference.label.clone(),
                    reference.text.clone(),
                )
            })
        })
        .collect::<HashSet<_>>();
    let paper_ids = paper_map.keys().copied().collect::<HashSet<_>>();

    let mut seen = HashSet::new();
    citations
        .into_iter()
        .filter(|citation| {
            expected.contains(&(
                citation.source_paper_id.clone(),
                citation.reference_label.clone(),
                citation.reference_text.clone(),
            ))
        })
        .filter(|citation| {
            seen.insert((
                citation.source_paper_id.clone(),
                citation.reference_label.clone(),
                citation.reference_text.clone(),
            ))
        })
        .map(|citation| {
            let CitationVerification {
                source_paper_id,
                reference_label,
                reference_text,
                status,
                matched_paper_id,
                candidate_paper_ids,
                confidence_percent,
                uncertainty,
            } = citation;
            let candidates = candidate_paper_ids
                .into_iter()
                .filter(|id| paper_ids.contains(id.as_str()))
                .collect::<Vec<_>>();
            let matched_paper_id = matched_paper_id.filter(|id| paper_ids.contains(id.as_str()));
            let mut status = status;
            if status == CitationStatus::Matched && matched_paper_id.is_none() {
                status = CitationStatus::Unmatched;
            }
            if status == CitationStatus::Ambiguous && candidates.len() < 2 {
                status = CitationStatus::Unmatched;
            }
            let mut uncertainty = uncertainty
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty());
            if status != CitationStatus::Matched && uncertainty.is_none() {
                uncertainty = Some("подтверждение не предоставлено моделью".to_string());
            }
            CitationVerification {
                source_paper_id,
                reference_label,
                reference_text,
                status,
                matched_paper_id,
                candidate_paper_ids: candidates,
                confidence_percent: confidence_percent.min(100),
                uncertainty,
            }
        })
        .collect()
}

fn validate_brief(brief: &ResearchBrief) -> Result<()> {
    if brief.objective.trim().is_empty() {
        return invalid_output("research brief objective must not be empty");
    }
    if brief.search_tasks.is_empty() {
        return invalid_output("research brief must contain at least one search task");
    }
    for (index, task) in brief.search_tasks.iter().enumerate() {
        if task.query.trim().is_empty() || task.purpose.trim().is_empty() {
            return invalid_output(format!("search task {index} must have a query and purpose"));
        }
        if task.max_results == Some(0) {
            return invalid_output(format!(
                "search task {index} max_results must be greater than zero"
            ));
        }
        validate_text_items(
            &task.key_concepts,
            &format!("search task {index} key concepts"),
        )?;
    }
    validate_text_items(&brief.inclusion_criteria, "inclusion criteria")?;
    validate_text_items(&brief.exclusion_criteria, "exclusion criteria")?;
    validate_text_items(&brief.uncertainties, "research brief uncertainties")
}

fn validate_text_items(items: &[String], name: &str) -> Result<()> {
    if items.iter().any(|item| item.trim().is_empty()) {
        return invalid_output(format!("{name} must not contain empty entries"));
    }
    Ok(())
}

fn invalid_output<T>(message: impl Into<String>) -> Result<T> {
    Err(ReviewError::InvalidOutput(message.into()))
}
