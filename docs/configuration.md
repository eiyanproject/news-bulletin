# Configuration and secrets

All configuration comes from environment variables. In the LXC they are loaded
from `/etc/news-bulletin/env` (mode 600, owner = service user) via systemd
`EnvironmentFile=`; for local work copy `.env.example` to `.env` (git-ignored).
Nothing real is ever committed: this repo is public. CI runs gitleaks over the
full history and a self-test that a planted fake key fails the scan.

| Variable | Used by | Required | Default | Secret | Lives in |
|---|---|---|---|---|---|
| `DATABASE_URL` | service, worker | service: yes | none | yes (has password) | LXC env file |
| `CF_ACCESS_TEAM_DOMAIN` | service | yes | none | no | LXC env file |
| `CF_ACCESS_AUD` | service | yes | none | semi (audience tag) | LXC env file |
| `REDDIT_CLIENT_ID` | worker | yes | none | yes | LXC env file |
| `REDDIT_CLIENT_SECRET` | worker | yes | none | yes | LXC env file |
| `REDDIT_USER_AGENT` | worker | yes | none | no | LXC env file |
| `BIND_ADDR` | service | no | `127.0.0.1:8080` | no | LXC env file |
| `TRUSTED_NETWORKS` | service | no | unset (nobody trusted by address) | no | LXC env file |
| `PIN_HASH` | service | no | unset (unlock refused) | yes (hash of the PIN, never the PIN) | LXC env file |
| `PIN_MAX_ATTEMPTS` | service | no | `5` | no | LXC env file |
| `PIN_LOCKOUT_SECONDS` | service | no | `900` | no | LXC env file |

Missing or blank required variables make the service exit with status 78 and a
message naming the variables (never their values).

Adding a variable: add it to `service/src/config.rs`, to `.env.example` (name
only), and to this table. `scripts/check-env-example.sh` fails CI if they drift.
CI job `service` (`.github/workflows/service.yml`) runs that script and
`cargo test` (including the config tests in `service/src/config.rs`) on every
push and pull request.

If a secret is ever committed: rotate it first, then clean history.
