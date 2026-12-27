use crate::{AgentBackend, Result, ReviewError};
use paper_models::{
    CitationStatus, CitationVerification, Evidence, EvidenceClaim, LiteratureSynthesis,
    PaperReview, ResearchBrief,
};
use paper_parsing::ParsedPaper;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewReport {
    pub reviews: Vec<PaperReview>,
    pub synthesis: LiteratureSynthesis,
    pub citations: Vec<CitationVerification>,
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
        let papers = HashMap::from([(paper.paper.id.as_str(), paper)]);
        validate_paper_review(&review, paper, &papers)?;
        Ok(review)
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

        let mut reviews = Vec::with_capacity(papers.len());
        for paper in papers {
            reviews.push(self.review_paper_using(paper, model).await?);
        }

        let synthesis = match model {
            Some(model) => {
                self.backend
                    .synthesize_with_model(brief, &reviews, model)
                    .await?
            }
            None => self.backend.synthesize(brief, &reviews).await?,
        };
        validate_synthesis(&synthesis, &paper_map)?;

        let citations = match model {
            Some(model) => {
                self.backend
                    .verify_citations_with_model(papers, model)
                    .await?
            }
            None => self.backend.verify_citations(papers).await?,
        };
        validate_citations(&citations, papers, &paper_map)?;

        Ok(ReviewReport {
            reviews,
            synthesis,
            citations,
        })
    }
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

fn validate_paper_review(
    review: &PaperReview,
    paper: &ParsedPaper,
    papers: &HashMap<&str, &ParsedPaper>,
) -> Result<()> {
    if review.paper_id != paper.paper.id {
        return invalid_output(format!(
            "review paper ID {} does not match input paper ID {}",
            review.paper_id, paper.paper.id
        ));
    }
    validate_claim(&review.summary, papers)?;
    for claim in review
        .methods
        .iter()
        .chain(&review.findings)
        .chain(&review.limitations)
    {
        validate_claim(claim, papers)?;
    }
    validate_text_items(&review.uncertainties, "paper review uncertainties")
}

fn validate_synthesis(
    synthesis: &LiteratureSynthesis,
    papers: &HashMap<&str, &ParsedPaper>,
) -> Result<()> {
    for claim in synthesis
        .themes
        .iter()
        .chain(&synthesis.agreements)
        .chain(&synthesis.disagreements)
        .chain(&synthesis.coverage_gaps)
    {
        validate_claim(claim, papers)?;
    }
    validate_text_items(&synthesis.uncertainties, "synthesis uncertainties")
}

fn validate_claim(claim: &EvidenceClaim, papers: &HashMap<&str, &ParsedPaper>) -> Result<()> {
    if claim.statement.trim().is_empty() {
        return invalid_output("claim statement must not be empty");
    }
    if claim.confidence_percent > 100 {
        return invalid_output("claim confidence must be between 0 and 100");
    }
    if claim.evidence.is_empty() && !has_text(claim.uncertainty.as_deref()) {
        return invalid_output(format!(
            "claim {:?} needs evidence or an explicit uncertainty",
            claim.statement
        ));
    }
    if claim
        .uncertainty
        .as_deref()
        .is_some_and(|text| !has_text(Some(text)))
    {
        return invalid_output("claim uncertainty must not be empty");
    }
    for evidence in &claim.evidence {
        validate_evidence(evidence, papers)?;
    }
    Ok(())
}

fn validate_evidence(evidence: &Evidence, papers: &HashMap<&str, &ParsedPaper>) -> Result<()> {
    let Some(paper) = papers.get(evidence.paper_id.as_str()) else {
        return invalid_output(format!(
            "evidence refers to unknown paper ID {}",
            evidence.paper_id
        ));
    };
    if evidence.quote.trim().is_empty() || !paper.text.contains(&evidence.quote) {
        return invalid_output(format!(
            "evidence quote is not present in paper {}",
            evidence.paper_id
        ));
    }
    if let Some(section_title) = evidence.section.as_deref() {
        let Some(section) = paper
            .sections
            .iter()
            .find(|section| section.title.eq_ignore_ascii_case(section_title))
        else {
            return invalid_output(format!(
                "evidence names unknown section {section_title:?} in paper {}",
                evidence.paper_id
            ));
        };
        if !section.text.contains(&evidence.quote) {
            return invalid_output(format!(
                "evidence quote is not present in section {section_title:?} of paper {}",
                evidence.paper_id
            ));
        }
    }
    Ok(())
}

fn validate_citations(
    citations: &[CitationVerification],
    papers: &[ParsedPaper],
    paper_map: &HashMap<&str, &ParsedPaper>,
) -> Result<()> {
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
    if citations.len() != expected.len() {
        return invalid_output(format!(
            "citation verification returned {} entries for {} extracted references",
            citations.len(),
            expected.len()
        ));
    }

    let paper_ids = paper_map.keys().copied().collect::<HashSet<_>>();
    let mut verified = HashSet::new();
    for citation in citations {
        let key = (
            citation.source_paper_id.clone(),
            citation.reference_label.clone(),
            citation.reference_text.clone(),
        );
        if !expected.contains(&key) || !verified.insert(key) {
            return invalid_output(
                "citation verification contains an unknown or duplicate reference",
            );
        }
        if citation.confidence_percent > 100 {
            return invalid_output("citation confidence must be between 0 and 100");
        }

        match citation.status {
            CitationStatus::Matched => {
                let Some(matched_id) = citation.matched_paper_id.as_deref() else {
                    return invalid_output("matched citation must name a paper ID");
                };
                if !paper_ids.contains(matched_id) || !citation.candidate_paper_ids.is_empty() {
                    return invalid_output(
                        "matched citation must point to a known paper and have no candidates",
                    );
                }
            }
            CitationStatus::Unmatched => {
                if citation.matched_paper_id.is_some()
                    || !citation.candidate_paper_ids.is_empty()
                    || !has_text(citation.uncertainty.as_deref())
                {
                    return invalid_output(
                        "unmatched citation needs no match and an explicit uncertainty",
                    );
                }
            }
            CitationStatus::Ambiguous => {
                let candidates = citation.candidate_paper_ids.iter().collect::<HashSet<_>>();
                if citation.matched_paper_id.is_some()
                    || candidates.len() < 2
                    || candidates.iter().any(|id| !paper_ids.contains(id.as_str()))
                    || !has_text(citation.uncertainty.as_deref())
                {
                    return invalid_output(
                        "ambiguous citation needs at least two known candidates and an uncertainty",
                    );
                }
            }
        }
    }
    Ok(())
}

fn validate_text_items(items: &[String], name: &str) -> Result<()> {
    if items.iter().any(|item| item.trim().is_empty()) {
        return invalid_output(format!("{name} must not contain empty entries"));
    }
    Ok(())
}

fn has_text(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.trim().is_empty())
}

fn invalid_output<T>(message: impl Into<String>) -> Result<T> {
    Err(ReviewError::InvalidOutput(message.into()))
}
