# Providers

[← agents.md](../agents.md) · [traits.md](traits.md) ·
[testing.md](testing.md) · [roadmap.md](roadmap.md)

## arXiv (implemented, needs reshaping)

`src/arxiv.rs` exists; it must be reshaped to fit [traits.md](traits.md).

- `ArxivClient::search` → `PaperSearcher::search`, mapping
  `SearchQuery` to arXiv params (`search_query`, `max_results`,
  `start`, `sortBy`, `sortOrder`).
- `search_by_id`, `search_by_author`, `search_by_title`,
  `search_by_category` become helpers building `SearchQuery` with
  arXiv field prefixes (`au:`, `ti:`, `cat:`).
- `Feed` / `Entry` / `Author` / `Link` stay private to the module;
  convert to `Paper` at the boundary.
- `SortBy` / `SortOrder` move to shared models.

Known issues to fix while reshaping:

- The `API_URL` const says `https://` but `ArxivClient::new`
  hardcodes `http://export.arxiv.org/api/query`.
- `search_by_id` puts `id_list:` inside `search_query`; arXiv treats
  `id_list` as its own request parameter. Verify and fix.
- `use anyhow::Result;` is unused (`search` returns
  `Result<Feed, ArxivError>`).

## Adding a provider

1. Create `src/providers/<name>.rs`.
2. Implement `PaperSearcher` for its client, using `Requester` for
   HTTP.
3. Convert native response types to `Paper`.
4. Add fixture-based tests (see [testing.md](testing.md)).
5. Re-export from `lib.rs`.

## Candidates

- Crossref — DOI-centric, JSON, free API.
- Semantic Scholar — graph API, JSON, rate limits.
- PubMed (E-utilities) — biomedical, XML.
- OpenAlex — JSON, broad coverage, polite pool.

One at a time; each is one module plus fixtures.
