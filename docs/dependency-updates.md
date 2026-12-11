# Dependency updates (SEC-04)

Dependabot (`.github/dependabot.yml`) opens a PR every Monday for each
ecosystem in use: cargo (`/service`) and GitHub Actions. Security advisories
open PRs immediately, outside the weekly run.

The worker (uv) and web app (npm) do not exist yet. When one is added, enable
its commented block in `dependabot.yml` in the same change.
`scripts/check-dependabot.sh` runs in CI and fails if a `Cargo.toml`,
`pyproject.toml` or `package.json` has no matching entry.

## Fix times

| Severity | Merge the update within |
|---|---|
| Critical, or on the CISA KEV list | 7 days |
| High | 14 days |
| Medium | 30 days |
| Low | next routine update |

The owner reviews and merges the PRs; CI must pass first. If no fixed version
exists, record the finding and a mitigation under Known gaps in the README.

## Seeing open findings

GitHub: Security tab, Dependabot alerts (sorted by severity and age). Enable
Dependabot alerts and security updates in the repository settings: this is a
setting, not a file, so it cannot be checked from the repo.

## Not covered yet

OS packages and the LXC image (no update procedure yet, see README Known gaps).
