# Running the Research API

[← architecture.md](architecture.md) · [workspace-plan.md](workspace-plan.md)

`paper-server` is a runnable REST/SSE API for clients such as a separate
Telegram bot. It handles research only; it does not depend on or run
Paper Orchestra or generate manuscripts/LaTeX.

## Configure and Start

From the repository root:

```sh
cp .env.example .env
```

Set `OPENAI_API_KEY` to a key for an OpenAI-compatible chat-completions
provider and set `PAPERS_API_KEY` to a random secret of at least 32
bytes. `OPENAI_BASE_URL` must use HTTPS except for a local loopback
endpoint. Optionally set:

- `OPENAI_BASE_URL` (defaults to `https://api.openai.com/v1`)
- `OPENAI_MODEL` (defaults to `gpt-4o-mini`)
- `OPENAI_TIMEOUT_SECONDS` and `OPENAI_MAX_TOKENS`
- `PAPERS_BIND` (defaults to `127.0.0.1:8080`)
- `PAPERS_DATA_DIR` (defaults to `./data`)

The `.env` file is optional if these values are already in the process
environment. It is ignored by Git; do not commit credentials.

Start the API with:

```sh
cargo run -p paper-server
```

The default bind address is loopback-only. For remote bot access, bind
only as needed and terminate TLS at a trusted reverse proxy. Keep the
bearer token private.

## Submit Research

Clients authenticate every request with
`Authorization: Bearer <PAPERS_API_KEY>`.

```sh
curl -X POST http://127.0.0.1:8080/jobs \
  -H "Authorization: Bearer $PAPERS_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"prompt":"Review recent evidence on graph neural networks for paper discovery"}'
```

The response contains the job `id`. Clients can:

- Poll `GET /jobs/{id}` for status, progress events, failures, and
  artifact names.
- Subscribe to `GET /jobs/{id}/events` for SSE progress.
- Fetch an artifact with `GET /jobs/{id}/artifacts/{name}`. Common
  outputs include `research-brief.json`, `search-results.json`,
  `paper-0001.txt`, and `review-report.json`.
- Request cancellation with `DELETE /jobs/{id}`.

The same API can be embedded as a library; the executable supplies the
default academic providers, PDF parser, OpenAI-compatible agent, and
SQLite/filesystem job stores.
