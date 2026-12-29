# Roadmap

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md)

Phases 1–6 (workspace foundations, paper parsing, search intelligence,
review agents, research jobs, and interfaces) are complete.
See [workspace-plan.md](workspace-plan.md) for crate responsibilities
and dependency direction.

## Phase 1 — Workspace Foundations

- [x] Convert the root manifest to a Cargo workspace.
- [x] Extract `paper-models`.
- [x] Create `paper-finder` and move provider-independent search
      contracts and orchestration there.
- [x] Create `paper-providers`; move arXiv and Crossref there.
- [x] Preserve fixture-based tests and ignored live tests.

## Phase 2 — Paper Parsing

- [x] Create `paper-parsing` as the public Rust API for download and
      parsing.
- [x] Add PDF text extraction and structured parsed-paper output.
- [x] Extract sections and references where possible.
- [x] Add parser fixtures and tests for malformed or text-poor PDFs.

## Phase 3 — Search Intelligence

- [x] Add Semantic Scholar and OpenAlex providers.
- [x] Add provider pagination and provider-aware rate limiting.
- [x] Deduplicate by DOI and stable provider identifiers, with
      conservative title/year matching as fallback.
- [x] Add deterministic ranking and date-cutoff filtering.

## Phase 4 — Review Agents

- [x] Create `paper-review` and a provider-independent
      `AgentBackend`.
- [x] Plan structured search tasks from natural-language prompts.
- [x] Summarize papers and compare themes/findings.
- [x] Identify coverage gaps and verify citations.
- [x] Require structured outputs and record uncertainty.

## Phase 5 — Research Jobs

- [x] Create `paper-jobs` to compose finding, parsing, and review.
- [x] Add job status, progress events, cancellation, and partial
      failure reporting.
- [x] Start with SQLite job state and filesystem artifacts.
- [x] Add end-to-end tests with mocked providers, parser, and agent.

## Phase 6 — Interfaces

- [x] Move the existing CLI into `paper-cli`.
- [x] Extend the CLI with download and research commands.
- [x] Create `paper-server` with REST job endpoints.
- [x] Stream progress with SSE; add WebSockets only if bidirectional
      interaction is needed.
- [x] Add authentication and limits before exposing a server.

## Phase 7 — Agent-backed Research API

- [x] Add an OpenAI-compatible `AgentBackend` in its own `paper-agent`
      crate; keep model-specific HTTP out of `paper-review`.
- [x] Load model and server configuration from environment variables
      with optional root `.env` support.
- [x] Support OpenAI-compatible gateway environment settings and
      per-research model selection.
- [x] Add a runnable `paper-server` application that assembles academic
      providers, parsing, review, and job services for external clients.
- [x] Keep Paper Orchestra and manuscript/LaTeX generation outside the
      runtime; clients such as a separate Telegram bot use the REST/SSE
      API.

## Phase 8 — Human-Readable Reports

- [x] Add `paper-report`: a report view model that joins review
      claims with parsed-paper bibliographic metadata.
- [x] Render a seven-column summary table plus per-paper notes,
      synthesis, and uncertainties as Markdown and printable HTML.
- [x] Compile the HTML to PDF with an injected, optional WeasyPrint
      step controlled by `PAPERS_PDF_REPORT`/`PAPERS_WEASYPRINT_BIN`.
- [x] Emit the report artifacts from `paper-jobs` in a dedicated
      `reporting` stage.
- [x] Ask the live agent backend for free-text values with English JSON
      keys and English search queries.

## Phase 9 — Full-Text Reviews Worth Reading

- [x] Screen ranked candidates with a dedicated model call and review at
      most `PAPERS_MAX_REVIEWED_PAPERS` (30) of the most relevant ones,
      dropping verdicts below `PAPERS_MIN_RELEVANCE_PERCENT` (50).
- [x] Review the extracted article instead of the annotation: the prompt
      asks for the study kind, its conditions, and the main results, and
      long texts are cut by section priority, not by head.
- [x] Reshape the table into `Title`, `Authors`, `Year`,
      `Experiment/model`, `Setup`, `Results`, `Link` and replace the
      per-paper abstract notes with one `Overall overview` paragraph.
- [x] Fail the job with a message instead of shipping a metadata-only
      report when no model review survives.
- [x] Render the report in English with content-first column widths:
      `Setup` and `Results` get most of the page, `Year`/`Authors`/
      `Experiment/model` stay narrow.
- [x] Tighten research accuracy: plan queries must combine all core
      concepts (material AND method AND property), screening scores
      near-miss materials/phases below the threshold, and plain arXiv
      keyword queries are rewritten to AND-joined `all:` terms instead
      of arXiv's default OR expansion.
- [x] Recover paywalled papers through full-text fallbacks: Unpaywall
      open-access PDF lookup (`PAPERS_UNPAYWALL_EMAIL`) and Elsevier
      Article Retrieval XML (`PAPERS_ELSEVIER_API_KEY`, optional
      `PAPERS_ELSEVIER_INSTTOKEN`), tried in order when the direct PDF
      download fails or returns a login page.
- [ ] Verify live end-to-end output against a real article set.

## Later

- Persistent caching and job recovery.
- Retry policies, provider quotas, and cost tracking.
- Additional providers (including medRxiv) and document formats.
- Human approval steps and a web/chat client.
