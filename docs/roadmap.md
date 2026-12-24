# Roadmap

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md)

The initial single-crate milestones are complete: shared search API,
arXiv and Crossref providers, mocks and fixture tests, and arXiv PDF
download. The next milestone is a workspace migration that preserves
those behaviors. See [workspace-plan.md](workspace-plan.md) for
crate responsibilities and dependency direction.

## Phase 1 — Workspace Foundations

- [x] Convert the root manifest to a Cargo workspace.
- [x] Extract `paper-models`.
- [x] Create `paper-finder` and move provider-independent search
      contracts and orchestration there.
- [x] Create `paper-providers`; move arXiv and Crossref there.
- [x] Preserve fixture-based tests and ignored live tests.

## Phase 2 — Paper Parsing

- [ ] Create `paper-parsing` as the public Rust API for download and
      parsing.
- [ ] Add PDF text extraction and structured parsed-paper output.
- [ ] Extract sections and references where possible.
- [ ] Add parser fixtures and tests for malformed or text-poor PDFs.

## Phase 3 — Search Intelligence

- [ ] Add Semantic Scholar and OpenAlex providers.
- [ ] Add pagination and provider-aware rate limiting.
- [ ] Deduplicate by DOI and stable provider identifiers, with
      conservative title/year matching as fallback.
- [ ] Add deterministic ranking and date-cutoff filtering.

## Phase 4 — Review Agents

- [ ] Create `paper-review` and a provider-independent
      `AgentBackend`.
- [ ] Plan structured search tasks from natural-language prompts.
- [ ] Summarize papers and compare themes/findings.
- [ ] Identify coverage gaps and verify citations.
- [ ] Require structured outputs and record uncertainty.

## Phase 5 — Research Jobs

- [ ] Create `paper-jobs` to compose finding, parsing, and review.
- [ ] Add job status, progress events, cancellation, and partial
      failure reporting.
- [ ] Start with SQLite job state and filesystem artifacts.
- [ ] Add end-to-end tests with mocked providers, parser, and agent.

## Phase 6 — Interfaces

- [ ] Move the existing CLI into `paper-cli` and expose search,
      download, and research commands.
- [ ] Create `paper-server` with REST job endpoints.
- [ ] Stream progress with SSE; add WebSockets only if bidirectional
      interaction is needed.
- [ ] Add authentication and limits before exposing a server.

## Phase 7 — Paper Orchestra

- [ ] Adapt outline queries to the `ResearchBrief` model.
- [ ] Feed verified literature and citations into the literature
      stage.
- [ ] Keep paper writing and LaTeX generation optional and separate
      from the core research API.

## Later

- Persistent caching and job recovery.
- Retry policies, provider quotas, and cost tracking.
- Additional providers and document formats.
- Human approval steps and a web/chat client.
