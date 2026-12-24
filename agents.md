# findpapers

Rust project for paper discovery and research review. The current
single-crate implementation is a prototype; the target is a workspace
with explicit crate boundaries. See [docs/workspace-plan.md](docs/workspace-plan.md).

## Current Status

- `src/arxiv.rs` — arXiv search and PDF download.
- `src/providers/crossref.rs` — Crossref works search.
- Shared models, errors, search/downloader traits, and injectable
  requester are re-exported from the library.
- `src/main.rs` — basic CLI search; it does not download papers or
  orchestrate a literature review yet.
- Fixture tests use mocks. Live arXiv and Crossref tests are ignored
  by default.

## Current Layout

```text
src/
  main.rs
  lib.rs
  models.rs
  error.rs
  traits.rs
  testing.rs
  arxiv.rs
  providers/
    crossref.rs
tests/
  fixtures/
docs/
```

## Documentation

- [docs/workspace-plan.md](docs/workspace-plan.md) — proposed crate
  boundaries, dependency rules, and migration.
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
cargo test
cargo test -- --ignored # optional live provider tests
```

Normal tests do not require network access.
