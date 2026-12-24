# Testing

[← agents.md](../agents.md) · [traits.md](traits.md) ·
[providers.md](providers.md)

Goal: unit tests never touch the network.

## Mock Requester

A test impl of `Requester` returns canned bodies:

```rust
struct MockRequester {
    body: String,
}

impl MockRequester {
    fn new(body: impl Into<String>) -> Self {
        Self { body: body.into() }
    }
}
```

Providers built on `Requester` can then be tested deterministically:
feed a fixture body, assert the parsed `SearchResults`.

## Fixtures

- Store sample API responses under `tests/fixtures/`.
- arXiv: save one real Atom feed per query shape used in tests.
- Keep fixtures small (trim to a few entries) but structurally
  complete.

## Mock PaperSearcher

`MockPaperSearcher` returns a fixed `SearchResults`. Use it to test
consumers (CLI, future aggregation) without any provider.

## Live tests

The current `#[tokio::test]`s in `arxiv.rs` hit the real API. Move
them:

- to `tests/integration_arxiv.rs`, or
- keep in-module behind `#[ignore]` or a `live-tests` feature.

CI runs only mock tests; live tests run on demand
(`cargo test -- --ignored`).
