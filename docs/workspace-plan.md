# Workspace Architecture and Plan

[← agents.md](../agents.md) · [architecture.md](architecture.md) ·
[roadmap.md](roadmap.md)

The project is evolving from a single Rust crate into a workspace for
paper discovery, parsing, and research review. Transport interfaces
such as CLI and HTTP/WebSocket APIs remain separate applications.

## Workspace Layout

```text
crates/
  paper-models/       Shared provider-independent domain types
  paper-finder/       Search coordination, deduplication, and ranking
  paper-providers/    arXiv, bioRxiv, Crossref, Semantic Scholar, OpenAlex, and others
  paper-parsing/      Downloading and parsing paper documents
  paper-review/       LLM-backed planning, review, and synthesis
  paper-agent/        OpenAI-compatible live model backend
  paper-report/       English report rendering and PDF compilation
  paper-jobs/         Pipeline, job state, storage, and progress events
  paper-cli/          Command-line application
  paper-server/       REST/SSE adapter and server lifecycle helper
```

The workspace root contains only workspace configuration and shared
development settings. Each crate has its own manifest, tests, and
public API.

## Current Progress

The workspace foundations, paper parsing, search intelligence,
review-agent interface, research jobs, and interfaces phases are complete:
`paper-models`, `paper-finder`, `paper-providers`, `paper-parsing`,
`paper-review`, `paper-agent`, `paper-jobs`, `paper-cli`, and
`paper-server` exist.
The finder invokes
registered providers and returns a separate success or error for each,
so one provider failure does not discard other outcomes. Its ranked search
merges successful provider pages, deduplicates records, ranks
deterministically, applies optional publication-date cutoffs, and
includes provider failures in its result.
arXiv, bioRxiv, Crossref, Semantic Scholar, and OpenAlex fixture tests
live in the provider crate. The CLI remains the default member, preserving
`cargo run` from the workspace root; it provides arXiv search/download
and remote research-job commands. `paper-review` defines a typed
`AgentBackend` and validates structured plans, evidence-backed paper
reviews, literature synthesis, uncertainties, and citation matches
against the supplied paper set. `paper-agent` implements the backend
using an OpenAI-compatible API and strict typed JSON decoding.
`paper-jobs` composes those APIs behind an asynchronous job service,
persists job states, events, failures, and artifact references in
SQLite, stores generated files on disk, and supports cancellation at
pipeline checkpoints. Its vertical tests use mocked components.
`paper-cli` searches and downloads arXiv papers and can submit/wait for
research jobs on a configured server. `paper-server` exposes REST
endpoints for job creation, status, cancellation, and artifacts, plus
SSE job events. It requires a bearer key and enforces a global request rate, prompt-size cap,
active-job cap, and concurrent SSE-stream cap. It includes a runnable
binary that assembles the providers, PDF parser, review backend, and
job service; embedding applications can still use the library adapter.
The `.env` file is optional and is never committed. Terminate TLS at a
trusted reverse proxy before exposing the API beyond a trusted network.

`paper-parsing` owns `PaperDownloader`, injectable PDF fetching, PDF
text extraction, best-effort common section detection, and extraction
of numbered references. Heading and reference detection are
heuristics, not a full scholarly document structure parser.

## Crate Responsibilities

### `paper-models`

Own provider-independent data types: `Paper`, `PaperLink`,
`SearchQuery`, `SearchResults`, `DateCutoff`, `ResearchBrief`,
`SearchTask`, `Evidence`, `EvidenceClaim`, `PaperReview`,
`LiteratureSynthesis`, and `CitationVerification`. It has no HTTP,
database, PDF, or LLM dependencies.

### `paper-finder`

Own search abstractions and provider-independent search workflows:

- `PaperSearcher` contract.
- Search coordination across supplied providers.
- Result normalization, deduplication, and deterministic ranking.
- Pagination and provider failure handling.

It accepts provider implementations through its interfaces; it does
not construct or depend on specific API clients.

### `paper-providers`

Own academic API implementations. Each provider translates its native
request and response formats to `paper-models` types. Implementations
are arXiv, bioRxiv, Crossref, Semantic Scholar, and OpenAlex; PubMed
and medRxiv remain planned additions.

This crate implements the search contract from `paper-finder` and
depends on `paper-models`. Provider-specific response structures stay
private.

### `paper-parsing`

Own the main Rust API for obtaining and parsing paper documents:

- PDF/document downloading.
- PDF text extraction.
- Section and reference extraction.
- Parsed document models and parser errors.

This is the public library surface for consumers that need to parse
papers. It depends on `paper-models`, not on search providers. A
provider or URL can be supplied as a paper link to its downloader.

### `paper-review`

Own research planning, paper review, coverage analysis, citation
matching, and synthesis. It hides model-specific clients behind an
`AgentBackend` interface and returns validated structured domain
results rather than transport responses. Citation matches are limited
to the supplied corpus and must retain uncertainty when unresolved.

### `paper-agent`

Own the live OpenAI-compatible chat-completions client implementing
`paper-review::AgentBackend`. It reads model credentials and options
from process environment variables; the server executable optionally
loads them from the workspace-root `.env`. This crate never places
credentials in domain models or responses.

### `paper-report`

Owns the human-readable research report: a presentation view model
joining `ReviewReport` claims with parsed-paper bibliographic metadata,
English Markdown/HTML rendering with a fixed seven-column summary
table, and optional WeasyPrint PDF compilation. It performs no network
I/O and is injected into `paper-jobs` through a `PdfCompiler` value.

### `paper-jobs`

Own the reusable application pipeline and long-running job lifecycle:

```text
prompt -> research brief -> search -> deduplicate -> rank -> screen
       -> download -> parse -> review -> verify -> synthesize -> report
```

`screen` asks the backend for one relevance verdict per ranked candidate and
keeps at most `PipelineConfig::max_reviewed` of them, so download, parse, and
review run only for the papers worth reading. A report always reflects model
reviews: when none survive, the job fails with a message instead of writing a
metadata-only `review-report.*`.

It assembles finder, provider, parsing, and review components and
exposes status, cancellation, progress events, and artifacts without
depending on a CLI or network server.

### `paper-cli`

Own terminal commands and human-readable output. Search and download
use the finder/provider and parsing APIs; research is a client of
`paper-server`. It does not implement the research pipeline itself.

### `paper-server`

Own REST and SSE APIs. It translates transport DTOs to `paper-jobs`
requests and must not expose provider native models. It requires a
bearer API key (at least 32 bytes) and configurable rate, prompt-size,
active-job, and concurrent SSE-stream limits. WebSockets are
unnecessary unless bidirectional interaction is later required.

## Dependency Direction

```text
paper-cli ──> paper-providers ──> paper-finder ──> paper-models
    ├───────> paper-parsing ────────────────────> paper-models
    ├───────> paper-jobs (response models)
    └─ HTTP ─> paper-server ──> paper-jobs
                                  ├──> paper-finder
                                  ├──> paper-parsing
                                  ├──> paper-report ──> paper-review
                                  └──> paper-review ──> paper-parsing
paper-server ──> paper-agent ──> paper-review
```

More precisely:

- `paper-finder` depends on `paper-models`; its shared `Error` is
currently defined in the finder crate.
- `paper-providers` depends on `paper-models` and implements traits
  declared by `paper-finder`.
- `paper-parsing` depends on `paper-models` and owns the download and
  parsing contracts, including the `FullTextSource` fallback contract
  and Elsevier full-text XML parsing.
- `paper-review` depends on `paper-models` and parsed-paper contracts
  from `paper-parsing`.
- `paper-jobs` composes finder, parsing, review, report, and models.
  The host application injects provider implementations into
  `paper-finder`.
- `paper-report` depends on `paper-models`, `paper-parsing`, and
  `paper-review` types only to shape a presentation view model; it
  never performs network calls.
- `paper-cli` uses providers and parsing for local search/download, and
  talks to `paper-server` over HTTP for remote research jobs.
- `paper-agent` implements the `paper-review` backend contract.
- `paper-server` adapts REST/SSE requests to `paper-jobs` and its
  runnable binary wires the default providers and live model backend.
  It also adapts `paper-providers` full-text clients (Unpaywall,
  Elsevier) to `paper-parsing::FullTextSource` and uses `paper-report`
  for PDF compilation and `paper-models` for paper link adjustments.

The finder must not depend on provider implementations. This avoids
cycles and lets callers inject any provider. Since async traits are
not directly dyn-compatible, use a boxed-future or `async-trait`
contract if runtime provider registration is needed.

Domain crates do not depend on CLI, HTTP server, or socket types.
Provider credentials and model keys stay in application configuration,
never in shared models or API responses.

## Job and Result Boundaries

Represent progress as domain events such as status changes, search
completion, paper download, parse completion, and job completion.
`paper-server` maps those events to SSE or WebSocket messages, while
`paper-cli` renders them to the terminal.

A literature result should distinguish:

- Provider metadata and identifiers.
- Parsed text and references.
- Ranking signals and relevance explanations.
- Agent-generated summaries and review.
- Verified citations and uncertainty.

Every generated claim should point to paper evidence or be explicitly
marked uncertain. Keep partial provider failures and warnings visible
in the job result.

## External Client Integration

Paper Orchestra is a design reference only; it is not imported,
modified, or run by this project. External applications (including a
separate Telegram bot) use the REST/SSE API:

1. Configure model access and the API bearer token with environment
   variables or the root `.env` file.
2. Submit a natural-language prompt to `POST /jobs`.
3. Poll `GET /jobs/{id}` or subscribe to `GET /jobs/{id}/events`.
4. Download the research brief, search results, parsed text, and review
   report through the artifact endpoints.

Full paper writing and LaTeX generation remain outside this API.

## Migration Strategy

Do not split all crates in one large change. Extract one boundary at a
time while preserving the existing arXiv, Crossref, and mock tests.

1. [x] Convert the repository root to a Cargo workspace and move shared
   types into `paper-models`.
2. [x] Extract provider contracts and implementations into
   `paper-finder` and `paper-providers`.
3. [x] Create `paper-parsing` and move downloading behind its public
   API.
4. [x] Add Semantic Scholar and OpenAlex, provider pagination and
   rate limits, and finder ranking/deduplication/date filtering.
5. [x] Add `paper-review` with a mock backend before configuring a live
   model provider.
6. [x] Add `paper-jobs` and exercise a fully mocked vertical pipeline.
7. [x] Extend `paper-cli` with search, download, and research commands.
8. [x] Add `paper-server` with REST and SSE; add sockets as a separate
   adapter when needed.
9. Integrate Paper Orchestra through stable request/result models.

Each phase should preserve independent crate builds, fixture-based
tests, and opt-in live API tests.

## Workspace Manifest Sketch

```toml
[workspace]
members = [
  "crates/paper-models",
  "crates/paper-finder",
  "crates/paper-providers",
  "crates/paper-parsing",
  "crates/paper-review",
  "crates/paper-jobs",
  "crates/paper-cli",
  "crates/paper-server",
]
resolver = "2"
```
