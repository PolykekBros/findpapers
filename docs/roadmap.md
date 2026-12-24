# Roadmap

[← agents.md](../agents.md)

Prioritized; P0 blocks the rest.

## P0 — wire up the crate

- [x] `lib.rs`: make modules public, re-export traits/models.
- [x] Define shared models (`Paper`, `SearchQuery`, `PaperLink`,
      sort enums) and `Error` (see [traits.md](traits.md)).
- [x] Define `PaperSearcher` and `Requester` traits.
- [x] Refactor `ArxivClient` to implement `PaperSearcher`; inject a
      `Requester` instead of building `reqwest::Client`.
- [x] Fix `http` → `https` base URL; drop or use the unused
      `API_URL` const.
- [x] Verify `search_by_id`: `id_list` is a separate arXiv request
      parameter, not a `search_query` prefix.
- [x] `main.rs`: restore the CLI using the traits.

## P1 — testing

- [x] `MockRequester` + fixture-based tests (see
      [testing.md](testing.md)).
- [x] Gate live arXiv tests behind `#[ignore]` or a feature.
- [x] `MockPaperSearcher` for consumer tests.

## P2 — downloading

- [x] Capture link `type` / `title` attributes in `Link` so PDF
      links are identifiable.
- [x] `PaperDownloader` trait + arXiv PDF implementation.

## P3 — more providers

- [x] One new provider end to end (candidate: Crossref), proving the
      recipe in [providers.md](providers.md).

## Later

- Pagination helper (`next_page`).
- Rate limiting / retry policy per provider.
- Caching.
