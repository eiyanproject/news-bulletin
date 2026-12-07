# Exposure model

Who can reach News Bulletin, by which route, and what each route may touch.
Code: `service/src/auth.rs` (decision), `service/src/access.rs` (token check).
A test (`exposure_doc_matches_bind_config_and_public_paths`) fails if the
marked values below drift from the code.

## Bind addresses

| Listener | Address | Notes |
|---|---|---|
| Rust service | `BIND_ADDR`, default <!-- bind-default:start -->`127.0.0.1:8080`<!-- bind-default:end --> | The default is loopback, so a fresh install is reachable by nobody. The LXC env file sets it to the container's private address (or `0.0.0.0:8080` inside the LXC, with the firewall rule below). Never forward the port to the internet. |
| Postgres | `127.0.0.1:5432` inside the LXC | Not reachable from the network. |
| Python worker | none | Connects out only (news sites, Reddit, database). |

Inbound firewall on the LXC (SEC-10): deny by default; allow tcp 8080 from the
LAN range, the Tailscale range (`100.64.0.0/10`) and nothing else. These must
equal `TRUSTED_NETWORKS`.

## Routes in

| Route | Path | Who is let in | How |
|---|---|---|---|
| LAN | `http://<lxc>:8080` | addresses in `TRUSTED_NETWORKS` | source address |
| Tailscale | `http://<lxc-tailscale-name>:8080` | addresses in `TRUSTED_NETWORKS` | source address |
| Public | `https://` <!-- public-hostname-default:start -->`news.eiyanproject.com`<!-- public-hostname-default:end --> | the owner, through Cloudflare Access | Access token verified by the app |

Public path, hop by hop: browser → Cloudflare (Access login) → tunnel on OCI →
Caddy → Tailscale → LXC port 8080. The tunnel and Caddy forward every path and
the original `Host` and `Cf-*` headers unchanged. Cloudflare adds
`Cf-Access-Jwt-Assertion` after the owner logs in.

## The decision, per request

1. **Public paths** (below) need no caller.
2. **Public hostname** — the `Host` header equals `PUBLIC_HOSTNAME`, *or* any of
   `Cf-Access-Jwt-Assertion`, `Cf-Connecting-Ip`, `Cf-Ray` is present. The
   source address is **ignored** (Caddy's address is inside the trusted range).
   The request passes only with a valid `Cf-Access-Jwt-Assertion`:
   RS256 signature against the team's keys (`https://<CF_ACCESS_TEAM_DOMAIN>/cdn-cgi/access/certs`),
   `iss` = `https://<CF_ACCESS_TEAM_DOMAIN>`, `aud` contains `CF_ACCESS_AUD`,
   `exp` in the future (30 s leeway).
3. **Anything else** passes only from an address in `TRUSTED_NETWORKS`.

`X-Forwarded-For` and `X-Forwarded-Host` are never read.

| Situation | Status |
|---|---|
| Public hostname, no token | 401 |
| Public hostname, token expired / wrong audience / wrong issuer / forged / unknown key / malformed | 403 |
| Public hostname, `CF_ACCESS_TEAM_DOMAIN` or `CF_ACCESS_AUD` unset | 403 for every request |
| Public hostname, signing keys not loaded yet or unreachable | 403 (unknown key) |
| Other source, address not trusted | 401 |
| Anything that cannot be decided | 401 or 403, never allowed |

Denials are logged with the reason name (`Expired`, `WrongAudience`, ...) and
the path; never the token. The client sees only the generic JSON error.

## Fail closed when Access is not set up

`CF_ACCESS_TEAM_DOMAIN` and `CF_ACCESS_AUD` are optional so the LAN/Tailscale
side still works. If either is missing or blank the service starts, logs which
one, denies **all** public-hostname requests (even with a token), and
`/readyz` answers `503` with
`{"error":"Not ready.","code":"not_ready","checks":{"cloudflare_access":"not_configured"}}`.
A malformed `CF_ACCESS_TEAM_DOMAIN` or `PUBLIC_HOSTNAME` stops the service
(exit 78).

The signing keys are fetched at start, hourly, and shortly after a token names
an unknown key (at most once a minute). If a fetch fails the previous keys stay
in use; if none ever loaded, public requests are denied.

## Public paths

Reachable with no caller on every route. Same list as `docs/api.md`.

<!-- exposure-public-paths:start -->
- `/healthz`
- `/readyz`
- `/metrics`
- `/assets/`
<!-- exposure-public-paths:end -->

`/healthz` and `/readyz` carry no data. `/metrics` is counters only (no story
or watch content). Everything else, including unknown paths, needs a caller.

## Known limits

- If Caddy (or the OCI host) is reachable directly from the internet, a request
  with a made-up `Host` and no `Cf-*` headers looks like an untrusted address
  and is refused, but one coming *through* Caddy from its Tailscale address
  with a different `Host` would be treated as a trusted LAN caller. Caddy must
  only serve `PUBLIC_HOSTNAME` and only accept traffic from the tunnel.
- Hidden books are not protected by Access; see `README.md` (sensitive data).
