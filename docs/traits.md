# Traits and Models

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[architecture.md](architecture.md) · [testing.md](testing.md)

The workspace now separates shared models, provider search, HTTP
request, and paper download interfaces. Search/download contracts and
shared errors currently live in `paper-finder`; the HTTP requester
contract lives in `paper-providers`.

## Current Search Contract

```rust
pub trait PaperSearcher {
    fn provider_name(&self) -> &'static str;
    fn search<'a>(&'a self, query: &'a SearchQuery) -> SearchFuture<'a>;
}
```

`SearchQuery` is provider-independent. Provider clients translate it
to native query syntax and return shared `Paper` values with
pagination metadata. `PaperFinder` invokes registered searchers and
returns a separate success/error result for each provider.

## Current Request and Download Contracts

```rust
pub trait Requester {
    fn get<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, String>;
    fn get_bytes<'a>(&'a self, url: &'a Url) -> RequestFuture<'a, Vec<u8>>;
}

pub trait PaperDownloader {
    fn download<'a>(&'a self, paper: &'a Paper) -> DownloadFuture<'a>;
}
```

`ReqwestRequester` is the production HTTP implementation; test mocks
return fixture content. arXiv implements `PaperDownloader` and selects
a link marked as PDF. Move `PaperDownloader` and download behavior to
`paper-parsing` when that crate is extracted.

## Current Models

`Paper` contains provider identity, bibliographic fields, and links.
`PaperLink` includes relation, URL, content type, and title. `SearchResults`
contains papers plus total count and page information. See
`crates/paper-models/src/lib.rs` for the concrete definitions.

## Target Ownership

- `paper-models`: provider-independent domain models.
- `paper-finder`: `PaperSearcher` and search coordination interfaces.
- `paper-providers`: implementations of provider search contracts.
- `paper-parsing`: download, text extraction, and parsed-paper
  contracts.
- `paper-review`: agent backend and structured review interfaces.
- `paper-jobs`: pipeline and job lifecycle interfaces.

Avoid putting provider-specific details in shared models. Keep
transport DTOs in `paper-server`, not domain crates.

## Async Trait Dispatch

`PaperSearcher` and `Requester` use boxed `Send` futures so
implementations can be stored behind trait objects in the current
workspace. The downloader contract uses the same pattern. This keeps
runtime provider registration possible without requiring an async
trait macro.
