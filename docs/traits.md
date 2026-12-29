# Traits and Models

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[architecture.md](architecture.md) · [testing.md](testing.md)

The workspace separates shared models, provider search, HTTP request,
and paper parsing interfaces. The search contract and shared errors
live in `paper-finder`; the HTTP requester contract lives in
`paper-providers`; downloading and parsing contracts live in
`paper-parsing`.

## Current Search Contract

```rust
pub trait PaperSearcher {
    fn provider_name(&self) -> &'static str;
    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a>;
}
```

`SearchQuery` is provider-independent. Provider clients translate it
to native query syntax and return shared `Paper` values with
pagination metadata. `max_results` and `start` describe a page for each
provider; providers may apply their own page-size ceilings. The optional
`published_since` cutoff is applied locally by the ranked finder.
`PaperFinder::search` returns a separate success/error result for each
provider. `search_ranked` merges successful pages and retains provider
errors alongside its ranked results.

`DateCutoff::new(year, month, day)` validates calendar values. Omitting
month or day makes the cutoff start at January 1 or the first of that
month, respectively.

## Current Request and Download Contracts

```rust
pub trait Requester {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String>;
}

pub trait PaperDownloader {
    fn download<'a>(&'a self, paper: &'a Paper) -> PdfFetchFuture<'a>;
}

pub trait PaperParser {
    fn parse(&self, paper: Paper, pdf: &[u8]) -> Result<ParsedPaper>;
}
```

`ReqwestRequester` is the production HTTP implementation; test mocks
return fixture content. `PdfDownloader` selects a PDF link and uses an
injectable fetcher; `PdfParser` extracts text and structural hints.

`paper-parsing` also declares a fallback contract for paywalled papers:

```rust
pub trait FullTextSource {
    fn fetch_fulltext<'a>(&'a self, paper: &'a Paper) -> FullTextFuture<'a>;
}
```

`FallbackDownloader` wraps a primary `PaperDownloader` plus ordered
`FullTextSource`s; when the direct download fails or returns HTML
instead of a PDF, each source is tried in turn. `paper-server` adapts
the Unpaywall and Elsevier clients to this trait, and
`paper-jobs::ResearchJobService::with_fulltext_fallbacks` wires the
chain into the pipeline.

```rust
use paper_parsing::{PaperDownloader, PaperParser, PdfDownloader, PdfParser};

let pdf_bytes = PdfDownloader::new().download(&paper).await?;
let parsed = PdfParser::new().parse(paper, &pdf_bytes)?;
```

## Current Models

`PaperReview` reports the `study_type` (experimental, computational
model, mathematical model, both, or unclear) and the `conditions` the
work was carried out under, in addition to its summary, methods,
findings, and limitations. `LiteratureSynthesis` ends with a single
`overview` paragraph for the whole run.

`Paper` contains provider identity, bibliographic fields, and links.
`PaperLink` includes relation, URL, content type, and title.
`SearchResults` contains papers plus total count and page information.
`ParsedPaper`, `PaperSection`, and `Reference` are owned by
`paper-parsing`. See `crates/paper-models/src/lib.rs` for the shared
metadata definitions.

## Review Backend

`paper-review::AgentBackend` is a provider-independent, typed boundary
for planning, relevance screening, paper review, synthesis, and citation
matching. The backend returns `ResearchBrief`, `RelevanceAssessment`,
`PaperReview`, `LiteratureSynthesis`, and `CitationVerification` values
rather than unvalidated prose. `screen_relevance` compares candidates
against the brief and is the pipeline's `screening` stage; its default
implementation accepts every candidate, so a backend that does not
implement it still works and the top-N cap alone bounds the work.
`ReviewService::with_min_relevance` sets the acceptance threshold. `PaperReviewService` validates the research brief and
input papers as hard requirements, then repairs each backend answer
instead of discarding the whole review: it forces the correct paper
identity, clamps confidence to 0-100, drops evidence quotes that do not
appear verbatim in the parsed text (recording an explicit uncertainty),
scopes citation matches to the supplied paper set, and downgrades
unsupported matched/ambiguous statuses. Every repaired or skipped item is
collected in `ReviewReport::failures` so the job can report a partial
result rather than losing all reviews to one malformed answer.

Evidence quotes must occur verbatim in the parsed paper text; a claim
whose only evidence could not be grounded keeps its statement but gains
an uncertainty noting the quote was not found. Citation matching is
scoped to the supplied paper set; an unmatched reference is not proof
that the cited work does not exist. Claims without evidence carry an
explicit uncertainty.

The ranked finder sorts by a deterministic lexical score (query-term
matches in title, then abstract, with a phrase boost) and stable tie
breakers. It deduplicates normalized DOIs and exact provider IDs; exact
normalized title plus publication year is a conservative fallback.
Date cutoffs are inclusive. Papers with missing or unrecognized dates
are excluded when a cutoff is set.

## Target Ownership

- `paper-models`: provider-independent domain models.
- `paper-finder`: `PaperSearcher` and search coordination interfaces.
- `paper-providers`: implementations of provider search contracts.
- `paper-parsing`: download, text extraction, and parsed-paper
  contracts (current).
- `paper-review`: agent backend and structured review interfaces.
- `paper-report`: report view model, renderer, and the injectable
  `PdfCompiler` boundary around the external WeasyPrint binary.
- `paper-jobs`: pipeline and job lifecycle interfaces.

Avoid putting provider-specific details in shared models. Keep
transport DTOs in `paper-server`, not domain crates.

## Async Trait Dispatch

`PaperSearcher`, `Requester`, and `PaperDownloader` use boxed `Send`
futures where asynchronous dispatch is needed. The PDF text parser is
synchronous because extraction is local CPU work; job orchestration
can move it to a blocking worker when added.
