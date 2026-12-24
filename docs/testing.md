# Testing

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [providers.md](providers.md)

Tests should be deterministic by default. Live provider and model
tests are opt-in and must never be required by the normal test suite.

## Current Tests

- `MockRequester` returns canned response bodies and records requested
  URLs.
- `MockPaperSearcher` returns a fixed `SearchResults` for consumer
  tests.
- arXiv Atom and Crossref JSON responses live under
  `crates/paper-providers/tests/fixtures/`.
- `paper-parsing` uses synthetic valid, blank, and malformed PDF
  inputs to test extraction and errors without network access.
- Live provider tests carry `#[ignore]`.

Run all workspace tests with `cargo test --workspace`. Run live
provider tests explicitly with
`cargo test -p paper-providers -- --ignored`, understanding that this
requires network access.

## Workspace Test Placement

- Provider mapping and query-parameter tests live with
  `paper-providers`, using small fixtures.
- Deduplication, ranking, pagination, and provider-failure behavior
  live with `paper-finder`.
- Download and parser tests live with `paper-parsing`; use small
  licensed or synthetic documents.
- Agent prompt/output schema tests use a mock backend in
  `paper-review`.
- Pipeline tests in `paper-jobs` inject mock finder, parser, and
  reviewer components.
- CLI/server tests exercise their adapters without live external
  providers or model credentials.

Test failure paths, partial results, and metadata conflicts as well as
successful mappings. Do not mask errors with empty/default results.
