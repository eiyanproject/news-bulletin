# news-bulletin

Monorepo: a Rust API, a Python scraper worker, a Vite web app and the Postgres schema.

| Dir | What | Toolchain pin | Lockfile |
|---|---|---|---|
| `server/` | Rust: axum, tokio, sqlx, serde, tracing | `rust-toolchain.toml` → **Rust 1.88.0** | `server/Cargo.lock` |
| `scraper/` | Python package (uv) | `.python-version` → **Python 3.12** | `scraper/uv.lock` (with hashes) |
| `web/` | Vite + TypeScript | `.nvmrc` → **Node 22.23.5** | `web/package-lock.json` |
| `db/migrations/` | Postgres migrations (sqlx format) | | |

Toolchains are pinned in the files above (copies sit in each subdirectory so tools find them). Bump a pin and its lockfile in one change, and update this table.
All installs in CI are from the lockfiles (`--locked`, `npm ci`).

## Skeleton behaviour
The server serves only `GET /healthz` and `GET /metrics`. **Every other route is denied** (empty 404); new routes must be added deliberately.

## Develop
```
cd server  && cargo test
cd scraper && uv sync --locked && uv run pytest
cd web     && npm ci && npm run build
```

## Secrets
Never commit secrets. Copy `.env.example` to `.env` (git-ignored) and fill it in.

## CI and dependency audit
`.github/workflows/ci.yml` runs: `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo audit`; `ruff`, `pytest`, `pip-audit` (on the hash-pinned export); `npm ci`, `tsc` + `vite build`, `npm audit`. It also runs weekly, so new advisories fail the build. Audit findings are fixed by severity per the SEC-04 requirement.
