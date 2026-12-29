# Architecture

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [providers.md](providers.md) ·
[server.md](server.md)

## Current Implementation

The repository is a Cargo workspace with nine crates:

- `paper-models` — shared provider-independent paper/search models.
- `paper-finder` — search coordination, DOI/ID/title-year
  deduplication, deterministic ranking, date filtering, shared errors,
  and mock searcher.
- `paper-providers` — arXiv, bioRxiv, Crossref, Semantic Scholar, and
  OpenAlex clients, rate-limited HTTP requester, and provider fixtures/tests.
- `paper-parsing` — PDF downloading, full-text fallbacks (Unpaywall OA
  lookup, Elsevier XML), text extraction, heuristic sections, and
  numbered reference extraction.
- `paper-review` — typed agent-backend contract and validated
  evidence-grounded review outputs.
- `paper-agent` — OpenAI-compatible live implementation of the
  `paper-review` agent contract.
- `paper-report` — English-language report view model, Markdown/HTML
  rendering, and optional WeasyPrint PDF compilation.
- `paper-jobs` — asynchronous research-job orchestration, SQLite
  lifecycle/progress persistence, cancellation, and filesystem
  artifacts.
- `paper-cli` — arXiv search/download commands and a remote research
  job client.
- `paper-server` — runnable REST/SSE API, wiring the provider,
  parsing, agent, and job crates for external clients.

The CLI remains the default workspace member, so `cargo run -- words`
continues to work. The finder can invoke registered providers and
preserves each result or error separately. Its ranked search merges
successful provider pages,
deduplicates records, and reports provider failures. Parsing extracts
text and heuristically identifies common headings and numbered
references. Research jobs compose planning, provider search, relevance
screening, download, parsing, full-text review, synthesis, and citation
verification, so the expensive stages run only for the papers closest to the
request (`PAPERS_MAX_REVIEWED_PAPERS`, `PAPERS_MIN_RELEVANCE_PERCENT`). Job records and events are
stored in SQLite; generated brief, result, parsed-text, and report
artifacts are stored on the filesystem. `paper-review` exposes a
backend interface and validation layer; `paper-agent` implements it
with configurable OpenAI-compatible chat completions and structured
JSON, including per-job model selection. The server binary loads `.env`
optionally and can be configured with `GATEWAY_API_KEY`,
`GATEWAY_BASE_URL`, `GATEWAY_MODEL` (or their `OPENAI_*` aliases), and
`PAPERS_API_KEY`. The CLI research command connects to a configured server using
`PAPERS_SERVER_URL` and `PAPERS_API_KEY`. `paper-server` exposes a
configurable `serve` function and router in addition to the runnable
binary. The binary assembles the academic providers and
`ResearchJobService`; embedding applications can still use the library
with their own backend.

CLI examples:

```sh
cargo run -p paper-cli -- search "graph neural networks"
cargo run -p paper-cli -- download "graph neural networks" --output paper.pdf
PAPERS_SERVER_URL=http://localhost:3000 cargo run -p paper-cli -- research \
  "Review graph neural networks" # PAPERS_API_KEY must also be set
```

See [server.md](server.md) for `.env` configuration and the REST/SSE
API contract used by external clients.

The download command selects the first arXiv result and refuses to
overwrite an existing output file. The server requires an API key of
at least 32 bytes; terminate TLS at a trusted reverse proxy before
using it outside a trusted network.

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
paper-review <- paper-agent
paper-finder + paper-parsing + paper-review -> paper-jobs <- paper-server
paper-cli -> paper-providers / paper-parsing
paper-cli --HTTP--> paper-server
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
- LLM planning, review, and synthesis contracts/validation belong to
  `paper-review`; model-specific network calls belong to `paper-agent`.
- Job lifecycle and cross-crate pipeline composition belong to
  `paper-jobs`.
- CLI search/download and remote job interaction belong in
  `paper-cli`; REST/SSE concerns belong to `paper-server`.

## Migration

The workspace, shared models, finder contracts, provider
implementations, parsing crate, search-intelligence features, review
interface, live agent adapter, research-job orchestration, and
CLI/server applications are in place with fixture coverage. See
[roadmap.md](roadmap.md) for current and later work.
