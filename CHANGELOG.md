# Changelog

The delivery record. Every release has an entry here, and the running version
is shown by `/metrics` as `news_bulletin_build_info{version="..."}`. A test
fails if the version in `service/Cargo.toml` has no entry. See
`docs/release.md` for how this is used to roll back.

Newest first. Each entry: what changed, whether it changes the database
(migrations), and the version to roll back to.

## [Unreleased]

## [0.0.0] - 2026-12-08
- Phase 0 skeleton: router with deny-by-default access, JSON errors and logs,
  `/healthz`, `/readyz`, `/metrics`, env-only config, secret scan, Postgres
  schema migrations, test viewpoints and CI checks.
- Migrations: 20261207000001 to 20261207000003 (additive, first schema).
- Roll back to: none (first version).
