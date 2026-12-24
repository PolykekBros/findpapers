# Roadmap

[← agents.md](../agents.md)

Prioritized; P0 blocks the rest.

## P0 — wire up the crate

- [ ] `lib.rs`: make modules public, re-export traits/models.
- [ ] Define shared models (`Paper`, `SearchQuery`, `PaperLink`,
      sort enums) and `Error` (see [traits.md](traits.md)).
- [ ] Define `PaperSearcher` and `Requester` traits.
- [ ] Refactor `ArxivClient` to implement `PaperSearcher`; inject a
      `Requester` instead of building `reqwest::Client`.
- [ ] Fix `http` → `https` base URL; drop or use the unused
      `API_URL` const.
- [ ] Verify `search_by_id`: `id_list` is a separate arXiv request
      parameter, not a `search_query` prefix.
- [ ] `main.rs`: restore the CLI using the traits.

## P1 — testing

- [ ] `MockRequester` + fixture-based tests (see
      [testing.md](testing.md)).
- [ ] Gate live arXiv tests behind `#[ignore]` or a feature.
- [ ] `MockPaperSearcher` for consumer tests.

## P2 — downloading

- [ ] Capture link `type` / `title` attributes in `Link` so PDF
      links are identifiable.
- [ ] `PaperDownloader` trait + arXiv PDF implementation.

## P3 — more providers

- [ ] One new provider end to end (candidate: Crossref), proving the
      recipe in [providers.md](providers.md).

## Later

- Pagination helper (`next_page`).
- Rate limiting / retry policy per provider.
- Caching.
