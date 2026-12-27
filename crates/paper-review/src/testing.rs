use crate::{AgentBackend, AgentFuture, ReviewError};
use paper_models::{
    CitationVerification, LiteratureSynthesis, Paper, PaperReview, RelevanceAssessment,
    ResearchBrief,
};
use paper_parsing::ParsedPaper;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct MockAgentBackend {
    brief: ResearchBrief,
    reviews: HashMap<String, PaperReview>,
    relevance: Option<Vec<RelevanceAssessment>>,
    synthesis: LiteratureSynthesis,
    citations: Vec<CitationVerification>,
}

impl MockAgentBackend {
    pub fn new(
        brief: ResearchBrief,
        synthesis: LiteratureSynthesis,
        citations: Vec<CitationVerification>,
    ) -> Self {
        Self {
            brief,
            reviews: HashMap::new(),
            relevance: None,
            synthesis,
            citations,
        }
    }

    pub fn with_review(mut self, review: PaperReview) -> Self {
        self.reviews.insert(review.paper_id.clone(), review);
        self
    }

    /// Overrides the relevance screening answer; `None` keeps the trait default.
    pub fn with_relevance(mut self, relevance: Vec<RelevanceAssessment>) -> Self {
        self.relevance = Some(relevance);
        self
    }

    pub fn with_brief(mut self, brief: ResearchBrief) -> Self {
        self.brief = brief;
        self
    }

    pub fn with_synthesis(mut self, synthesis: LiteratureSynthesis) -> Self {
        self.synthesis = synthesis;
        self
    }

    pub fn with_citations(mut self, citations: Vec<CitationVerification>) -> Self {
        self.citations = citations;
        self
    }
}

impl AgentBackend for MockAgentBackend {
    fn plan<'a>(&'a self, _prompt: &'a str) -> AgentFuture<'a, ResearchBrief> {
        Box::pin(async move { Ok(self.brief.clone()) })
    }

    fn screen_relevance<'a>(
        &'a self,
        _brief: &'a ResearchBrief,
        candidates: &'a [Paper],
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
        match self.relevance.clone() {
            Some(relevance) => Box::pin(async move { Ok(relevance) }),
            None => {
                // No override: every candidate is reported relevant so the caller's ranking wins.
                Box::pin(async move {
                    Ok(candidates
                        .iter()
                        .map(|paper| RelevanceAssessment {
                            paper_id: paper.id.clone(),
                            relevance_percent: 100,
                            reason: String::new(),
                        })
                        .collect())
                })
            }
        }
    }

    fn review_paper<'a>(&'a self, paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview> {
        Box::pin(async move {
            self.reviews.get(&paper.paper.id).cloned().ok_or_else(|| {
                ReviewError::Backend(format!("mock review missing for paper {}", paper.paper.id))
            })
        })
    }

    fn synthesize<'a>(
        &'a self,
        _brief: &'a ResearchBrief,
        _reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        Box::pin(async move { Ok(self.synthesis.clone()) })
    }

    fn verify_citations<'a>(
        &'a self,
        _papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        Box::pin(async move { Ok(self.citations.clone()) })
    }
}
