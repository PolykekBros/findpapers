# Testing

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [providers.md](providers.md)

Tests should be deterministic by default. Live provider and model
tests are opt-in and must never be required by the normal test suite.

## Current Tests

- `MockRequester` returns canned response bodies and records requested
  URLs and request times.
- `MockPaperSearcher` returns a fixed `SearchResults` for consumer
  tests.
- arXiv Atom and provider JSON responses live under
  `crates/paper-providers/tests/fixtures/`.
- bioRxiv, Semantic Scholar, and OpenAlex mapping/pagination tests use
  fixtures; rate-limit spacing is tested with concurrent mocked requests.
- `paper-review::testing::MockAgentBackend` returns typed fixtures;
  service tests verify plans, evidence grounding, and complete
  citation checks without model credentials.
- `paper-parsing` uses synthetic valid, blank, and malformed PDF
  inputs to test extraction and errors without network access.
- `paper-jobs` uses fixture searchers, a fixed downloader/parser, and
  a mock agent backend to test completion, artifact persistence,
  partial provider failures, report artifacts, and cancellation without
  network access. The PDF compiler is injected as disabled so the suite
  never shells out to WeasyPrint.
- `paper-report` tests column mapping, Markdown/HTML escaping, and the
  empty-report path with pure fixtures; the real WeasyPrint compile test
  skips itself when the binary is absent.
- `paper-server` tests bearer authentication, request/job limits, and
  terminal SSE event delivery through its in-process router.
- `paper-agent` tests its OpenAI-compatible request/response path against
  a local HTTP fixture; no model credentials or live provider are needed.
- Live provider tests carry `#[ignore]`.

Run all workspace tests with `cargo test --workspace`. Run live
provider tests explicitly with
`cargo test -p paper-providers -- --ignored`, understanding that this
requires network access.

## Workspace Test Placement

- Provider mapping and query-parameter tests live with
  `paper-providers`, using small fixtures.
- Deduplication, ranking, date cutoffs, and provider-failure behavior
  live with `paper-finder`; provider pagination tests live alongside
  each provider.
- Download and parser tests live with `paper-parsing`; use small
  licensed or synthetic documents.
- Agent prompt/output schema tests use a mock backend in
  `paper-review`.
- Pipeline tests in `paper-jobs` inject mock searchers, downloader,
  parser, and reviewer components.
- Rendering and escaping tests live with `paper-report`; compiler
  presence is treated as an environment detail, not a test
  requirement.
- `paper-server` uses a mock job API for HTTP boundary and
  authorization tests.
- `paper-agent` uses a local mock chat-completions endpoint for
  protocol tests; live model tests should remain opt-in.
- CLI/server tests exercise their adapters without live external
  providers or model credentials.

Test failure paths, partial results, and metadata conflicts as well as
successful mappings. Do not mask errors with empty/default results.
