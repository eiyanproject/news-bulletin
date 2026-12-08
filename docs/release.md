# Delivery record and rollback

- **Version**: `version` in `service/Cargo.toml`. The running service reports it
  at `/metrics` as `news_bulletin_build_info{version="x.y.z"}`.
- **Changelog**: `CHANGELOG.md`, one entry per version with the migrations it
  adds and the version to roll back to. A test fails if the current version has
  no entry.
- **Tag**: each deployed version is tagged `vX.Y.Z` in git.

## Deploying

1. Move `[Unreleased]` entries under a new `## [x.y.z] - date`, bump `Cargo.toml`.
2. Build, deploy, then check `/metrics` shows the new version.
3. Note the deploy date and result in the changelog entry. If it had to be
   rolled back, add "failed: reason" and the recovery time (change-fail record).

## Rolling back

1. Read the failing version's entry for the "Roll back to" version.
2. Deploy the tagged build of that version; check `/metrics` shows it.
3. Migrations are additive only (add columns/tables, never drop in the same
   release), so the previous version runs against the newer schema. A release
   that cannot follow this rule says so in its entry and needs a database
   backup taken first.
