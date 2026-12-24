# Traits and Models

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[architecture.md](architecture.md) · [testing.md](testing.md)

The current single-crate prototype already defines shared paper/search
models, provider search, HTTP request, and paper download interfaces.
During workspace extraction, these interfaces should move to the
crates that own their behavior.

## Current Search Contract

```rust
pub trait PaperSearcher {
    async fn search(&self, query: &SearchQuery) -> Result<SearchResults>;
}
```

`SearchQuery` is provider-independent. Provider clients translate it
to native query syntax and return shared `Paper` values with
pagination metadata.

## Current Request and Download Contracts

```rust
pub trait Requester {
    async fn get(&self, url: &Url) -> Result<String>;
    async fn get_bytes(&self, url: &Url) -> Result<Vec<u8>>;
}

pub trait PaperDownloader {
    async fn download(&self, paper: &Paper) -> Result<Vec<u8>>;
}
```

`ReqwestRequester` is the production HTTP implementation; test mocks
return fixture content. arXiv implements `PaperDownloader` and selects
a link marked as PDF.

## Current Models

`Paper` contains provider identity, bibliographic fields, and links.
`PaperLink` includes relation, URL, content type, and title. `SearchResults`
contains papers plus total count and page information. See
`src/models.rs` for the concrete current definitions.

## Target Ownership

- `paper-models`: provider-independent domain models and shared errors.
- `paper-finder`: `PaperSearcher` and search coordination interfaces.
- `paper-providers`: implementations of provider search contracts.
- `paper-parsing`: download, text extraction, and parsed-paper
  contracts.
- `paper-review`: agent backend and structured review interfaces.
- `paper-jobs`: pipeline and job lifecycle interfaces.

Avoid putting provider-specific details in shared models. Keep
transport DTOs in `paper-server`, not domain crates.

## Async Trait Dispatch

Native async methods in traits are supported by this crate's Rust
edition, but such traits are not directly dyn-compatible. Use generic
composition by default. If applications need runtime registration of
arbitrary providers, select a boxed-future or `async-trait` contract
when extracting the provider interface.
