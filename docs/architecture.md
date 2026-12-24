# Architecture

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [providers.md](providers.md)

## Current Implementation

The repository is a Cargo workspace with five crates:

- `paper-models` — shared provider-independent paper/search models.
- `paper-finder` — search coordination and contracts, shared errors,
  and mock searcher.
- `paper-providers` — arXiv and Crossref clients, HTTP requester, and
  provider fixtures/tests.
- `paper-parsing` — PDF downloading, text extraction, heuristic
  sections, and numbered reference extraction.
- `paper-cli` — the existing basic arXiv search command.

The CLI remains the default workspace member, so `cargo run -- words`
continues to work. The finder can invoke registered providers and
preserves each result or error separately. Parsing extracts text and
heuristically identifies common headings and numbered references.
Deduplication, ranking, LLM review, persistent jobs, and a network API
are not implemented yet.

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
implementations, and parsing crate have been extracted while
preserving fixture coverage. Next add search intelligence and review
capabilities. See [roadmap.md](roadmap.md).
