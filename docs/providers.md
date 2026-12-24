# Providers

[← agents.md](../agents.md) · [workspace-plan.md](workspace-plan.md) ·
[traits.md](traits.md) · [testing.md](testing.md)

## Current Providers

The single-package prototype currently includes:

- **arXiv** — Atom search, ID/author/title/category helpers, and PDF
  link metadata.
- **Crossref** — works search, bibliographic metadata, DOI, and
  available content links.

Both clients map provider responses to shared models and accept an
injected `Requester`. The production requester uses `reqwest`; fixture
tests use a mock requester.

## Target Provider Crate

During workspace extraction, provider implementations move to
`paper-providers`. The `PaperSearcher` contract remains in
`paper-finder`, and provider clients implement it. The finder
coordinates supplied implementations without depending on provider
types.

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

Planned candidates include Semantic Scholar, OpenAlex, and PubMed.
Build and test each provider independently before wiring it into a
research job configuration.
