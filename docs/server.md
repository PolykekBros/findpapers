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

Set `GATEWAY_API_KEY` to a key for an OpenAI-compatible chat-completions
provider and set `PAPERS_API_KEY` to a random secret of at least 32
bytes. The gateway key is sent as a bearer token. Use HTTPS for public
hosts; HTTP is allowed for loopback and private IP addresses such as
`10.50.0.1`. Optionally set:

- `GATEWAY_BASE_URL` (defaults to `https://api.openai.com/v1`)
- `GATEWAY_MODEL` (default model name configured in LiteLLM)
- `OPENAI_API_KEY`, `OPENAI_BASE_URL`, and `OPENAI_MODEL` as equivalent
  settings; if both prefixes are configured, `OPENAI_*` takes precedence
- `OPENAI_TIMEOUT_SECONDS` and `OPENAI_MAX_TOKENS`
- `OPENAI_SCHEMA_RETRIES` (default 2, max 10) — extra model attempts when the reply does
  not fit the expected JSON shape; each retry sends the rejected answer back with a note
  about what was wrong
- `PAPERS_BIND` (defaults to `127.0.0.1:8080`)
- `PAPERS_DATA_DIR` (defaults to `./data`)

### Provider throttling and retries

Every provider request already retries transient failures (408, 425, 429,
500, 502, 503, 504, 509) with exponential backoff, and a `429` that keeps
failing parks that provider for a cooldown before the next request is
attempted. A numeric `Retry-After` header overrides the backoff and can
extend the cooldown. These settings have safe built-in defaults, so you do
not need to configure them; set any of them only to tune behaviour:

- `PAPERS_HTTP_TIMEOUT_SECONDS` (default `30`) — per-request HTTP timeout
- `PAPERS_HTTP_MAX_RETRIES` (default `3`) — retries after the first attempt
- `PAPERS_INITIAL_BACKOFF_MS` (default `1000`) — first backoff, doubled each retry
- `PAPERS_MAX_RETRY_DELAY_SECONDS` (default `30`) — cap on any single retry wait
- `PAPERS_COOLDOWN_SECONDS` (default `60`) — minimum park time after a `429`
- `PAPERS_MAX_COOLDOWN_SECONDS` (default `300`) — cap on a `Retry-After`-driven park
- `PAPERS_PDF_TIMEOUT_SECONDS` (default `120`) — per-PDF download timeout

Unset, empty, or unparsable values fall back to the defaults, so a typo can
never disable the protections. Because the defaults are sensible, a deployment
does not need to set any of these variables.

The `.env` file is optional if these values are already in the process
environment. It is ignored by Git; do not commit credentials.

For Podman or Docker secrets, set `PAPERS_API_KEY_FILE` and
`GATEWAY_API_KEY_FILE` to paths containing the corresponding secret
values. Direct variables take precedence if both forms are set.
`OPENAI_API_KEY_FILE` is also supported and takes precedence over
`GATEWAY_API_KEY_FILE`, matching the existing `OPENAI_API_KEY` alias
behavior. Secret files may end with a newline.

Start the API with:

```sh
cargo run -p paper-server
```

The CLI also supports a per-job override:

```sh
cargo run -p paper-cli -- research --model "your-litellm-model-id" \
  "Review recent evidence on graph neural networks"
```

The default bind address is loopback-only. For remote bot access, bind
only as needed and terminate TLS at a trusted reverse proxy. Keep the
bearer token private.

## Job lifecycle across restarts

Job workers run in memory, so a server restart cannot resume them. On
startup, after opening the SQLite store, the executable settles every
job still recorded as `queued` or `running`: it marks the job `failed`
with the error `Job was interrupted by a server restart before it
finished.` and appends a matching terminal event, then logs the
recovered ids. Artifacts written before the interruption stay
downloadable. Clients should therefore treat a `running` status as a
live worker only for the lifetime of the process that produced it.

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

- Choose a model per job by including `"model":"<gateway-model-id>"` in
  the request. If omitted, the server uses `GATEWAY_MODEL`.

- Poll `GET /jobs/{id}` for status, progress events, failures, and
  artifact names.
- Subscribe to `GET /jobs/{id}/events` for SSE progress.
- Fetch an artifact with `GET /jobs/{id}/artifacts/{name}`. Common
  outputs include `research-brief.json`, `search-results.json`,
  `relevance-screening.json`, `paper-0001.txt`, `review-report.json`,
  `review-report.md`, `review-report.html`, and `review-report.pdf`.
- Request cancellation with `DELETE /jobs/{id}`.

The same API can be embedded as a library; the executable supplies the
default academic providers, PDF parser, OpenAI-compatible agent, and
SQLite/filesystem job stores.

## Research report artifacts

After the reviewing stage the `reporting` stage renders an English-language
summary of every reviewed paper into `review-report.md` and `review-report.html`,
and then compiles the HTML into `review-report.pdf`. The table columns are
`Title`, `Authors`, `Year`, `Experiment/model`, `Setup`, `Results`, `Link`.
The HTML uses fixed column widths that give `Setup` and `Results` most of the
page while `Year`, `Authors`, and `Experiment/model` stay narrow. DOI is
preferred as the link, falling back to the provider PDF or abstract URL.
Every cell comes from the structured review of the full article text:
`Experiment/model` states only whether the work is experimental, a
computational or mathematical model, or both; `Setup` carries the
experimental/modelling conditions; `Results` carries the main findings.
Below the table, a single `Overall overview` paragraph summarises everything
the run found; it replaces the earlier per-paper abstract notes.

Individual backend problems no longer abort the whole review: malformed or
ungrounded answers are repaired per paper, and each repair or skipped stage is
recorded as a job failure (the job ends in `partial` instead of losing every
review). A report built without model reviews would only restate provider
metadata, so when the reviewing stage fails outright, or no paper review
survives, the job ends in `failed` with an explanatory `error` message and no
`review-report.*` artifacts are written; the collected
`search-results.json` and `paper-*.txt` artifacts stay available for
diagnostics. A PDF compiler failure is recorded as a `reporting` stage failure
and the Markdown/HTML artifacts remain available.

## Selecting which papers to review

Ranked candidates are not reviewed blindly. A `screening` stage asks the model
for one relevance verdict per candidate (title plus a short abstract), keeps
the verdicts at or above the relevance threshold, and caps the survivors, so
only the most useful papers are downloaded, parsed, and reviewed in full.
The screening prompt requires every core concept of the objective (the exact
material or system AND the requested method); a different material, phase, or
polymorph, or a shared method on an unrelated system, scores below the
threshold. Research plans likewise combine all core concepts into each search
query instead of searching for single keywords. The
verdicts are stored in the `relevance-screening.json` artifact. If the
screening call itself fails, the pipeline falls back to the ranking order
instead of aborting; if nothing passes the threshold, the job fails.

| Variable | Default | Meaning |
| --- | --- | --- |
| `PAPERS_MAX_REVIEWED_PAPERS` | `30` | Upper bound on fully reviewed papers per job. |
| `PAPERS_MIN_RELEVANCE_PERCENT` | `50` | Relevance verdicts below this percentage are dropped. |
| `PAPERS_REVIEW_TEXT_CHARS` | `180000` | How much extracted article text the model is shown per review. |

The last variable matters because long articles do not fit into a single
context window: the pipeline keeps the Methods/Experiments, Results, and
Conclusions sections first and marks the omitted tail, so quoted evidence stays
verbatim and checkable.

Compilation uses [WeasyPrint](https://weasyprint.readthedocs.io/) and is
controlled by environment variables:

| Variable | Default | Meaning |
| --- | --- | --- |
| `PAPERS_PDF_REPORT` | enabled | Set to `0`, `false`, `off`, or `no` to skip PDF compilation and ship only Markdown/HTML. |
| `PAPERS_WEASYPRINT_BIN` | `weasyprint` | Alternative compiler executable (for example a virtualenv path). |

The runtime image installs `weasyprint` and `fonts-dejavu-core`, so PDF output
works out of the box. An empty value for either variable is treated as unset.

## Full-text fallbacks for paywalled papers

A provider PDF link often points at a publisher landing or login page instead
of an actual PDF. When the direct download fails — or returns HTML rather than
a `%PDF` document — the pipeline tries configured full-text sources in order
before recording a `downloading` failure:

1. **Unpaywall** (free): looks up the paper's DOI and downloads the best legal
   open-access copy (repository or publisher OA). Enabled by setting
   `PAPERS_UNPAYWALL_EMAIL` to a real contact email, which the Unpaywall API
   requires.
2. **Elsevier full text** (subscription): retrieves the article XML through the
   Elsevier Article Retrieval API and parses its sections and references
   directly, without a PDF. Enabled by setting `PAPERS_ELSEVIER_API_KEY`.
   Entitlement comes from the registered institution: register the key from
   the campus network at [dev.elsevier.com](https://dev.elsevier.com/), or set
   `PAPERS_ELSEVIER_INSTTOKEN` to an institutional token issued by Elsevier.
   University library credentials (Shibboleth/SSO logins) cannot be replayed
   by the server; the API key plus institutional entitlement is the supported
   route.

| Variable | Default | Meaning |
| --- | --- | --- |
| `PAPERS_UNPAYWALL_EMAIL` | unset (disabled) | Contact email required by the Unpaywall API; enables the open-access PDF fallback. |
| `PAPERS_ELSEVIER_API_KEY` | unset (disabled) | Elsevier API key; enables full-text XML retrieval for entitled DOIs. |
| `PAPERS_ELSEVIER_INSTTOKEN` | unset | Optional Elsevier institutional token for off-campus entitlement. |

Sources are tried in the order above; a source that has no copy (or no
entitlement) passes the paper to the next one. If every route fails, the
combined reasons are recorded as a single per-paper failure and the job
continues with the remaining papers.

## Container image and remote Podman

The root `Dockerfile` builds the `paper-server` binary into a runtime
image. It listens on `0.0.0.0:8080` in the container, stores SQLite and
artifacts under `/var/lib/findpapers`, and runs as an unprivileged user. Mount a
writable persistent volume at `/var/lib/findpapers`. Configure `PAPERS_API_KEY_FILE`
and `GATEWAY_API_KEY_FILE` for mounted secret paths; `GATEWAY_BASE_URL`,
`GATEWAY_MODEL`, `OPENAI_TIMEOUT_SECONDS`, and `OPENAI_MAX_TOKENS` can
also be set as ordinary environment variables. `PAPERS_BIND` and
`PAPERS_DATA_DIR` default to the container-appropriate values in the
image.

Build and transfer the image from this repository to a host available
through SSH:

```sh
./scripts/push-image.sh user@server
```

The script requires local Podman and SSH access to the remote host. The
remote host must have Podman installed. It builds
`localhost/findpapers:latest` locally, streams the image archive over
SSH, and loads it into the remote Podman image store (no registry is
used). Use an SSH config alias for non-default ports or identities. Set
`FINDPAPERS_IMAGE` to change the tag on both sides, for example:

```sh
FINDPAPERS_IMAGE=localhost/findpapers:2026-12-27 \
  ./scripts/push-image.sh research-host
```

An external bot `compose.yaml` can refer to that local image tag. Its
backend service should expose port 8080 as needed, persist `/var/lib/findpapers`, set
the gateway base URL/model, and mount its Podman secrets at the file
paths passed in the corresponding `_FILE` variables. For example:

```yaml
services:
  backend:
    image: ${FINDPAPERS_IMAGE:-localhost/findpapers:latest}
    environment:
      PAPERS_BIND: 0.0.0.0:8080
      PAPERS_DATA_DIR: /var/lib/findpapers
      PAPERS_API_KEY_FILE: /run/secrets/papers_api_key
      GATEWAY_API_KEY_FILE: /run/secrets/gateway_api_key
      GATEWAY_BASE_URL: ${GATEWAY_BASE_URL:-https://api.openai.com/v1}
      GATEWAY_MODEL: ${GATEWAY_MODEL:-gpt-4o-mini}
    volumes:
      - papers-data:/var/lib/findpapers
    secrets:
      - papers_api_key
      - gateway_api_key
    ports:
      - "127.0.0.1:8080:8080"

volumes:
  papers-data:

secrets:
  papers_api_key:
    external: true
  gateway_api_key:
    external: true
```

  On the server, run the bot repository's compose project with the same
  image override if a non-default tag was used:

  ```sh
  FINDPAPERS_IMAGE=localhost/findpapers:2026-12-27 \
    podman compose up --build -d
  ```

The backend exposes unauthenticated `GET /health`, returning
`{"status":"ok"}` with HTTP 200, for container health checks. All job
routes remain bearer-authenticated.
