# Architecture

[← agents.md](../agents.md) · [traits.md](traits.md) ·
[providers.md](providers.md) · [roadmap.md](roadmap.md)

## Current state

One private module `src/arxiv.rs` holds everything arXiv: HTTP call,
XML models, error enum. `lib.rs` declares `mod arxiv;` privately and
the re-exports are commented out; `main.rs` is dead code.

Consequences:

- No single interface: consumers would depend on arXiv types.
- `ArxivClient` builds its own `reqwest::Client`; nothing is
  injectable, so nothing is mockable.
- Provider-specific types (`Feed`, `Entry`) would leak outward.

## Target

One direction of dependencies: providers depend on traits, traits
depend on models. Models and errors depend on nothing.

```
src/
  lib.rs           crate root, re-exports
  models.rs        Paper, SearchQuery, PaperLink, sort enums
  error.rs         Error shared by all providers
  traits.rs        PaperSearcher, Requester
  providers/
    mod.rs
    arxiv.rs       ArxivClient implements PaperSearcher
    ...            future: crossref, semanticscholar, pubmed
  main.rs          CLI over the traits
```

Rules:

- Providers never expose native types across the crate boundary;
  they convert to `Paper` / `SearchResults`.
- Traits never name a provider.
- `Requester` abstracts HTTP so providers can be tested without
  network (see [testing.md](testing.md)).
- `lib.rs` re-exports traits, models, errors, and providers.

## Why traits

- Extensibility: a new source is one new file implementing
  `PaperSearcher`; callers and the CLI do not change.
- Separation of concerns: query building, HTTP, parsing, and model
  mapping become separate steps.
- Testability: mock `Requester` / `PaperSearcher` impls replace the
  network in unit tests.
