# Providers

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [testing.md](testing.md)

## Current Providers

The `paper-providers` crate currently includes:

- **arXiv** — Atom search, ID/author/title/category helpers, and PDF
  link metadata. Plain keyword queries are rewritten into AND-joined
  `all:` terms (quoted phrases stay phrases) because arXiv otherwise
  OR-expands bare multi-word queries; queries that already use field
  prefixes or boolean operators pass through untouched.
- **Crossref** — works search, bibliographic metadata, DOI, and
  available content links.
- **Semantic Scholar** — paper search, DOI and author metadata, and
  open-access PDF links.
- **OpenAlex** — works search, DOI and author metadata, reconstructed
  abstracts, and open-access locations.
- **bioRxiv** — preprint metadata, DOI links, and PDF links.

All clients map provider responses to `paper-models` and implement
`paper-finder::PaperSearcher`. They accept an injected `Requester`.
Production clients use provider-specific minimum request intervals
(arXiv 3s, bioRxiv 1s, Crossref 1s, Semantic Scholar 3s, OpenAlex 100ms)
through `RateLimitedRequester`; callers supplying a custom requester can
wrap it with their own interval. Fixture tests use a mock requester. PDF link
selection and downloading are provider-independent and live in
`paper-parsing`.

Semantic Scholar requests up to 100 results per page and uses its
offset/limit pagination. OpenAlex requests up to 100 results per page
and maps the zero-based `start` offset to its one-based page number;
returned metadata reports the actual page start. OpenAlex basic
page-based access is limited to the first 10,000 results; deeper cursor
pagination is not exposed yet. Its public API does not require a key for
basic use. The client does not expose OpenAlex's paid-plan updated-date
sort and returns an explicit error if requested. Semantic Scholar's
public search endpoint is used without a key; clients needing
authenticated quotas should provide a requester that adds their
credentials.

bioRxiv's public API lists records by date and cursor rather than
providing free-text search. The provider searches the most recent 90
days by default, or starts at `published_since` when supplied. It scans
at most three 30-record pages, newest first, and matches query terms
locally against titles and abstracts. Consequently its result count and
coverage are bounded to the pages scanned, not a count of all matches
in the full bioRxiv corpus. It uses explicit date ranges because the
documented `Nd` interval form is not currently accepted by the API.

## Full-text Clients (not search providers)

`paper-providers` also hosts two DOI-based clients used by the
full-text fallback pipeline (see [server.md](server.md)):

- **Unpaywall** — `UnpaywallClient::open_access_pdf_url(doi)` resolves
  the best legal open-access PDF for a DOI. Requires a contact email
  (`PAPERS_UNPAYWALL_EMAIL`); 100ms request interval. Closed-access
  DOIs return `None`, not an error.
- **Elsevier** — `ElsevierClient::fulltext_xml(doi)` fetches article
  full text as XML through the Article Retrieval API
  (`PAPERS_ELSEVIER_API_KEY`, optional `PAPERS_ELSEVIER_INSTTOKEN`);
  1s request interval. Missing articles (404) return `None`; missing
  entitlement surfaces as an API error. The XML is parsed by
  `paper-parsing::parse_elsevier_fulltext`.

These clients do not implement `PaperSearcher`; the server wires them
into `paper-parsing::FallbackDownloader` as `FullTextSource` adapters.

## Provider Crate Boundaries

The `PaperSearcher` contract lives in `paper-finder`, provider
implementations live in `paper-providers`, and the finder coordinates
supplied implementations without depending on provider types.

Provider modules should:

- Keep native request/response structures private.
- Map metadata and links to `paper-models`.
- Surface network, API, and parse failures explicitly.
- Respect provider pagination, rate limits, and attribution rules.
- Use an injectable HTTP boundary for deterministic tests.

## Adding a Provider

1. Add a module in `paper-providers`.
2. Implement the `paper-finder` search contract.
3. Map native results into shared paper/search models.
4. Add small, representative response fixtures and tests.
5. Add opt-in live tests only when useful; normal tests must not need
   network access.
6. Document credentials, quotas, attribution, and supported query
   features.

PubMed and medRxiv remain planned candidates. Build and test each
provider independently before wiring it into a research job configuration.
