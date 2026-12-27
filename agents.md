# findpapers

Rust project for paper discovery and research review. It is a Cargo
workspace with explicit crate boundaries; the target architecture and
next phases are in [docs/workspace-plan.md](docs/workspace-plan.md).

## Current Status

- `paper-models` — shared paper and search models.
- `paper-finder` — search contracts, per-provider coordination,
  deduplication, deterministic ranking/date filtering, shared errors,
  and mock searcher.
- `paper-providers` — arXiv, Crossref, Semantic Scholar, and OpenAlex
  clients, injected/rate-limited requesters, fixtures, and tests.
- `paper-parsing` — injectable PDF downloading, text extraction,
  heuristic sections, and numbered references.
- `paper-review` — provider-independent agent contract, structured
  research plans/reviews/synthesis, and evidence/citation validation.
- `paper-report` — Russian report view model, Markdown/HTML rendering,
  and optional WeasyPrint PDF compilation.
- `paper-jobs` — asynchronous research pipeline, SQLite job lifecycle,
  cancellation, partial failures, and filesystem artifacts.
- `paper-cli` — arXiv search/download and remote research-job commands.
- `paper-server` — authenticated REST/SSE adapter with request and
  concurrent-job and SSE-stream limits.
- The finder returns per-provider outcomes and also offers a ranked,
  deduplicated aggregate.
- `paper-review` has a mock backend and validation layer; no live LLM
  backend is configured. `paper-server` is an injected library adapter;
  the embedding app supplies the job service and agent backend.

## Workspace Layout

```text
crates/
  paper-models/
  paper-finder/
  paper-providers/
  paper-parsing/
  paper-review/
  paper-report/
  paper-jobs/
  paper-server/
  paper-cli/
docs/
```

## Documentation

- [docs/workspace-plan.md](docs/workspace-plan.md) — crate boundaries,
  dependency rules, and migration.
- [docs/architecture.md](docs/architecture.md) — current and target
  architecture summary.
- [docs/traits.md](docs/traits.md) — current contracts and future
  ownership.
- [docs/providers.md](docs/providers.md) — current providers and
  provider addition recipe.
- [docs/testing.md](docs/testing.md) — fixture and mock strategy.
- [docs/roadmap.md](docs/roadmap.md) — next implementation phases.

## Build and Tests

```sh
cargo build
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p paper-providers -- --ignored # optional live tests
```

Normal tests do not require network access.

## Change and Commit Discipline

- Treat each completed user-requested task or meaningful milestone as
  a reviewable unit; do not accumulate unrelated finished work.
- After implementation and relevant validation, commit the task's
  changes in a focused commit.
- Review the staged diff and stage only files belonging to that task;
  preserve unrelated or pre-existing worktree changes.
- Use a concise Conventional Commit message and include:

  ```text
  Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>
  ```

- Report the commit hash and validation outcome in the task handoff.
