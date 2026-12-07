# API conventions

## Access: deny by default

One middleware (`service/src/auth.rs`) guards every route, including unknown
ones. A request is allowed only if:

1. its path is on the public list below; or
2. it came from a **trusted network** (`TRUSTED_NETWORKS`, CIDRs for LAN and
   Tailscale) and carries no Cloudflare marker header; or
3. it came via Cloudflare (has `Cf-Access-Jwt-Assertion`, `Cf-Connecting-Ip` or
   `Cf-Ray`) and the Access token verifies for this app's audience.

Requests via Cloudflare, or whose `Host` is `PUBLIC_HOSTNAME`, never pass on
source address, because the proxy in front of the public hostname sits inside
the trusted range. Without a token they get `401`; with a token that is
expired, for another audience or issuer, forged or malformed they get `403`;
with `CF_ACCESS_*` unset every such request gets `403` and `/readyz` answers
503. See `docs/exposure.md` for the full model.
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
refused). The others are exact. `/readyz` answers 503 until the service is ready, and while Cloudflare Access is not configured.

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
