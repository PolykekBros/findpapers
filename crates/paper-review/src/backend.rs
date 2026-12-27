use crate::Result;
use paper_models::{
    CitationVerification, LiteratureSynthesis, Paper, PaperReview, RelevanceAssessment,
    ResearchBrief,
};
use paper_parsing::ParsedPaper;
use std::{future::Future, pin::Pin};

pub type AgentFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait AgentBackend: Send + Sync {
    fn plan<'a>(&'a self, prompt: &'a str) -> AgentFuture<'a, ResearchBrief>;

    fn plan_with_model<'a>(
        &'a self,
        prompt: &'a str,
        _model: &'a str,
    ) -> AgentFuture<'a, ResearchBrief> {
        self.plan(prompt)
    }

    /// Ranks candidate papers by how well they fit the brief, using metadata only.
    ///
    /// Backends without a screening prompt keep the incoming order by reporting every candidate
    /// as fully relevant, which leaves the caller's ranking in charge.
    fn screen_relevance<'a>(
        &'a self,
        _brief: &'a ResearchBrief,
        candidates: &'a [Paper],
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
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

    fn screen_relevance_with_model<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        candidates: &'a [Paper],
        _model: &'a str,
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
        self.screen_relevance(brief, candidates)
    }

    fn review_paper<'a>(&'a self, paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview>;

    fn review_paper_with_model<'a>(
        &'a self,
        paper: &'a ParsedPaper,
        _model: &'a str,
    ) -> AgentFuture<'a, PaperReview> {
        self.review_paper(paper)
    }

    fn synthesize<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis>;

    fn synthesize_with_model<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
        _model: &'a str,
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        self.synthesize(brief, reviews)
    }

    fn verify_citations<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<CitationVerification>>;

    fn verify_citations_with_model<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
        _model: &'a str,
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        self.verify_citations(papers)
    }
}

impl<T: AgentBackend + ?Sized> AgentBackend for Box<T> {
    fn plan<'a>(&'a self, prompt: &'a str) -> AgentFuture<'a, ResearchBrief> {
        (**self).plan(prompt)
    }

    fn plan_with_model<'a>(
        &'a self,
        prompt: &'a str,
        model: &'a str,
    ) -> AgentFuture<'a, ResearchBrief> {
        (**self).plan_with_model(prompt, model)
    }

    fn screen_relevance<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        candidates: &'a [Paper],
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
        (**self).screen_relevance(brief, candidates)
    }

    fn screen_relevance_with_model<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        candidates: &'a [Paper],
        model: &'a str,
    ) -> AgentFuture<'a, Vec<RelevanceAssessment>> {
        (**self).screen_relevance_with_model(brief, candidates, model)
    }

    fn review_paper<'a>(&'a self, paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview> {
        (**self).review_paper(paper)
    }

    fn review_paper_with_model<'a>(
        &'a self,
        paper: &'a ParsedPaper,
        model: &'a str,
    ) -> AgentFuture<'a, PaperReview> {
        (**self).review_paper_with_model(paper, model)
    }

    fn synthesize<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        (**self).synthesize(brief, reviews)
    }

    fn synthesize_with_model<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
        model: &'a str,
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        (**self).synthesize_with_model(brief, reviews, model)
    }

    fn verify_citations<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        (**self).verify_citations(papers)
    }

    fn verify_citations_with_model<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
        model: &'a str,
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        (**self).verify_citations_with_model(papers, model)
    }
}
