# Architecture

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [providers.md](providers.md)

## Current Implementation

The repository is a Cargo workspace with seven crates:

- `paper-models` — shared provider-independent paper/search models.
- `paper-finder` — search coordination, DOI/ID/title-year
  deduplication, deterministic ranking, date filtering, shared errors,
  and mock searcher.
- `paper-providers` — arXiv, Crossref, Semantic Scholar, and OpenAlex
  clients, rate-limited HTTP requester, and provider fixtures/tests.
- `paper-parsing` — PDF downloading, text extraction, heuristic
  sections, and numbered reference extraction.
- `paper-review` — typed agent-backend contract and validated
  evidence-grounded review outputs.
- `paper-jobs` — asynchronous research-job orchestration, SQLite
  lifecycle/progress persistence, cancellation, and filesystem
  artifacts.
- `paper-cli` — the existing basic arXiv search command.

The CLI remains the default workspace member, so `cargo run -- words`
continues to work. The finder can invoke registered providers and
preserves each result or error separately. Its ranked search merges
successful provider pages,
deduplicates records, and reports provider failures. Parsing extracts
text and heuristically identifies common headings and numbered
references. Research jobs compose planning, provider search, download,
parsing, review, and citation verification. Job records and events are
stored in SQLite; generated brief, result, parsed-text, and report
artifacts are stored on the filesystem. `paper-review` exposes a
backend interface and validation layer, but no live model client. The
CLI does not yet expose the job pipeline, and no network API exists.

## Target

The target is a Cargo workspace with separate crates for shared
models, search coordination, external academic providers, paper
parsing, review agents, job orchestration, CLI, and server/socket
transports. Responsibilities and dependency rules are described in
[workspace-plan.md](workspace-plan.md).

The intended dependency direction is inward:

```text
paper-models <- paper-finder <- paper-providers
paper-models <- paper-parsing <- paper-review
paper-finder + paper-providers + paper-parsing + paper-review
  -> paper-jobs -> paper-cli / paper-server
```

`paper-finder` defines the provider contract but does not depend on
specific providers. `paper-providers` implements that contract, and
the application layer will assemble provider implementations. CLI
and server are adapters, not locations for parsing or agent logic.

## Boundaries

- Provider response types stay inside `paper-providers`.
- Provider-independent metadata and research results live in
  `paper-models`.
- Search orchestration and ranking belong to `paper-finder`.
- PDF retrieval and text/reference extraction belong to
  `paper-parsing`.
- LLM planning, review, and synthesis belong to `paper-review`.
- Job lifecycle and cross-crate pipeline composition belong to
  `paper-jobs`.
- CLI, REST, SSE, and WebSocket concerns belong to their adapter
  crates.

## Migration

The workspace, shared models, finder contracts, provider
implementations, parsing crate, search-intelligence features, review
interface, and research-job orchestration have been extracted while
preserving fixture coverage. See [roadmap.md](roadmap.md) for the next
interface phase.
