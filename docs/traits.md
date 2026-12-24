# Traits

[← agents.md](../agents.md) · [architecture.md](architecture.md) ·
[testing.md](testing.md)

Sketches below are the design target, not yet in the code. They use
native `async fn` in traits (stable since Rust 1.75; crate is
edition 2024).

## PaperSearcher

The single interface for searching papers.

```rust
pub trait PaperSearcher {
    async fn search(&self, query: &SearchQuery) -> Result<SearchResults>;
}
```

- `SearchQuery` is provider-agnostic.
- `SearchResults` holds `Vec<Paper>` plus pagination info
  (`total_results`, `start`, `items_per_page`).
- Providers translate their native query syntax internally; arXiv's
  `ti:` / `au:` / `cat:` prefixes are an arXiv detail.
- `async fn` traits are not dyn-compatible: use generics
  (`impl PaperSearcher`) or box the future if dynamic dispatch is
  ever needed.

## Requester

HTTP abstraction so providers can be tested without network.

```rust
pub trait Requester {
    async fn get(&self, url: &Url) -> Result<String>;
}
```

- Production impl wraps `reqwest::Client`.
- Test impl returns canned bodies (see [testing.md](testing.md)).
- Providers take a `Requester` instead of building their own client.

## Models

```rust
pub struct SearchQuery {
    pub text: String,
    pub max_results: Option<usize>,
    pub start: Option<usize>,
    pub sort: Option<(SortBy, SortOrder)>,
}

pub struct Paper {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub summary: String,
    pub published: String,
    pub doi: Option<String>,
    pub links: Vec<PaperLink>,
}

pub struct PaperLink {
    pub rel: PaperLinkRel, // Pdf, Abstract, Doi, Other
    pub href: String,
}
```

Notes:

- `SortBy` / `SortOrder` move out of `arxiv.rs` into shared models;
  arXiv's `relevance | lastUpdatedDate | submittedDate` maps onto
  them.
- `Paper.id` keeps the provider-native identifier (arXiv id or URL).

## Error

```rust
#[derive(Debug, Error)]
pub enum Error {
    #[error("network: {0}")]
    Network(#[from] reqwest::Error),
    #[error("parse: {0}")]
    Parse(String),
    #[error("api: {0}")]
    Api(String),
}
```

Providers map native errors (e.g. `ArxivError`) into `Error` at the
boundary, or keep theirs and implement `From`.

## Downloading

The crate targets paper downloading as well as search. Add when
needed:

```rust
pub trait PaperDownloader {
    async fn download(&self, paper: &Paper) -> Result<Vec<u8>>;
}
```

arXiv lists PDF links among an entry's `link` elements (type
`application/pdf`); the downloader picks the PDF href from
`Paper.links`. The current `Link` model does not capture `type`, so
that must be added first (see [roadmap.md](roadmap.md)).
