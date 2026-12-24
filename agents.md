# findpapers

Bare-bones Rust crate for searching papers through public academic
APIs. Goal: one Rust interface for searching (and later downloading)
papers, where new sources are added by implementing traits.

## Status

- `src/arxiv.rs` — `ArxivClient` against the arXiv API (search,
  search by id/author/title/category). Not wired up: `lib.rs` keeps
  the module private and `main.rs` is commented out.
- No trait abstraction yet; the client is arXiv-specific and builds
  its own `reqwest::Client`, so nothing is injectable or mockable.
- Tests hit the live arXiv API.

What needs to be done is tracked in [docs/roadmap.md](docs/roadmap.md).

## Layout

```
src/
  main.rs     CLI entry point (commented out)
  lib.rs      crate root (module private for now)
  arxiv.rs    arXiv API client + XML models
docs/         project documentation
```

## Docs

- [docs/architecture.md](docs/architecture.md) — current vs target
  architecture and module layout.
- [docs/traits.md](docs/traits.md) — trait design: `PaperSearcher`,
  `Requester`, shared models, errors.
- [docs/providers.md](docs/providers.md) — arXiv mapping and the
  recipe for adding a new provider.
- [docs/testing.md](docs/testing.md) — mock-based testing strategy.
- [docs/roadmap.md](docs/roadmap.md) — prioritized TODO.

## Build

```sh
cargo build
cargo test
```

Tests currently require network access to `export.arxiv.org`.
