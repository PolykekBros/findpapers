use crate::Result;
use paper_models::{CitationVerification, LiteratureSynthesis, PaperReview, ResearchBrief};
use paper_parsing::ParsedPaper;
use std::{future::Future, pin::Pin};

pub type AgentFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait AgentBackend: Send + Sync {
    fn plan<'a>(&'a self, prompt: &'a str) -> AgentFuture<'a, ResearchBrief>;

    fn review_paper<'a>(&'a self, paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview>;

    fn synthesize<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis>;

    fn verify_citations<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<CitationVerification>>;
}

impl<T: AgentBackend + ?Sized> AgentBackend for Box<T> {
    fn plan<'a>(&'a self, prompt: &'a str) -> AgentFuture<'a, ResearchBrief> {
        (**self).plan(prompt)
    }

    fn review_paper<'a>(&'a self, paper: &'a ParsedPaper) -> AgentFuture<'a, PaperReview> {
        (**self).review_paper(paper)
    }

    fn synthesize<'a>(
        &'a self,
        brief: &'a ResearchBrief,
        reviews: &'a [PaperReview],
    ) -> AgentFuture<'a, LiteratureSynthesis> {
        (**self).synthesize(brief, reviews)
    }

    fn verify_citations<'a>(
        &'a self,
        papers: &'a [ParsedPaper],
    ) -> AgentFuture<'a, Vec<CitationVerification>> {
        (**self).verify_citations(papers)
    }
}
