# API conventions

## Access: deny by default

One middleware (`service/src/auth.rs`) guards every route, including unknown
ones. A request is allowed only if:

1. its path is on the public list below; or
2. it came from a **trusted network** (`TRUSTED_NETWORKS`, CIDRs for LAN and
   Tailscale) and carries no Cloudflare marker header; or
3. it came via Cloudflare (has `Cf-Access-Jwt-Assertion`, `Cf-Connecting-Ip` or
   `Cf-Ray`) and the Access token verifies for this app's audience.

Requests via Cloudflare never pass on source address, because the proxy in
front of the public hostname sits inside the trusted range. Until the token
verifier is built (it currently accepts nothing) the public hostname is closed.
`X-Forwarded-For` is never read. Anything that cannot be decided (no source
address, verifier error, panic) is denied.

Unknown routes: no valid caller gets `401`; a valid caller gets `404`. Never `200`.

### Public paths

The only routes reachable without a caller. A test fails if this list and
`PUBLIC_PATHS`/`PUBLIC_PREFIXES` in `auth.rs` differ.

<!-- public-paths:start -->
- `/healthz`
- `/readyz`
- `/metrics`
- `/assets/`
<!-- public-paths:end -->

`/assets/` is a prefix (static files of the app shell; `..`, `%` and `//` are
refused). The others are exact. `/readyz` answers 503 (generic JSON error) unless it is ready.

## Error shape

Every error, from any source (handlers, extractors, router, panics), is:

```json
{"error": "Not found.", "code": "not_found"}
```

`error` is generic human text; `code` is a stable machine value. Bodies never
contain stack traces, SQL, file paths or the caller's input. Details are logged
with `tracing` (field `detail`).

| Status | `code` |
|---|---|
| 400, 415, 422 | `bad_request` |
| 401 | `unauthenticated` |
| 403 | `forbidden` |
| 404 | `not_found` |
| 405 | `method_not_allowed` |
| 413 | `payload_too_large` |
| 429 | `rate_limited` |
| 5xx | `internal` |

Handlers return `Result<_, AppError>`; use `AppError::internal(detail)` for
unexpected failures. Errors carry `Cache-Control: no-store`.

## Logs

Structured JSON, one object per line, on stdout (`RUST_LOG` sets the level,
default `info`). Secrets, tokens and PINs are never logged.

## Health and metrics

| Route | Meaning | Healthy | Unhealthy |
|---|---|---|---|
| `GET /healthz` | process is alive; touches nothing else | 200 `ok` | - |
| `GET /readyz` | database answers, every migration in this build is recorded in `_sqlx_migrations`, Access config present | 200 `ready` | 503 JSON error |

The reason for a 503 is logged (`not ready`, field `detail`), never returned.
Each check is bounded to 3 s. The service starts with the database down and
reports 503 until it is back.

`GET /metrics` (Prometheus text, always 200):

| Series | Type | Labels |
|---|---|---|
| `news_bulletin_build_info` | gauge (1) | `version`, `commit` |
| `news_bulletin_http_requests_total` | counter | `method`, `route`, `status` |
| `news_bulletin_http_request_errors_total` (5xx) | counter | `method`, `route` |
| `news_bulletin_http_request_duration_seconds` | histogram | `method`, `route` |
| `news_bulletin_jobs` | gauge | `status` (queued, running, succeeded, failed, cancelled) |
| `news_bulletin_source_last_success_timestamp_seconds` | gauge | `source` (absent until a first success) |
| `news_bulletin_source_consecutive_failures` | gauge | `source` |
| `news_bulletin_job_metrics_up` | gauge | 1 if the job series could be read |

`route` is the matched route pattern, or `unmatched` for anything else (so a
scanner cannot create series). The job series are read at scrape time from the
`job` table and the `source_job_health` view (migration `..04`); the Python
worker only writes `job` rows. A source is an entry in `watch.sources`;
`consecutive_failures` is the number of failed jobs since that source's last
succeeded job. If the database cannot be read the job series are omitted and
`news_bulletin_job_metrics_up` is 0. The commit comes from `git` at build time,
or `NEWS_BULLETIN_COMMIT`.

Tests: `service/src/tests.rs` (probes, RED series, gauge change, DB outage) and
`service/tests/schema_test.sql` (the view, run against Postgres in CI).
