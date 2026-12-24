# Architecture

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [providers.md](providers.md)

## Current Implementation

The repository is currently a single Rust package. Its library has
shared paper/search models, a `PaperSearcher` and `Requester`
abstraction, arXiv and Crossref clients, mock helpers, and an arXiv
PDF downloader. The CLI is a basic arXiv search command.

Current code is a working prototype for validating provider mappings
and test seams. It is not yet a multi-provider research orchestrator,
PDF text parser, LLM review pipeline, persistent job service, or
network API.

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
specific providers. The job/application layer assembles provider
implementations. CLI and server are adapters over jobs, not locations
for search, parsing, or agent logic.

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

The next work is extraction, not a feature rewrite: establish the
workspace, move shared types and existing providers while retaining
the current behavior, then add parsing, review, jobs, and transport
crates incrementally. See [roadmap.md](roadmap.md).
