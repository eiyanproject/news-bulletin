# News Bulletin

A personal news magazine. The owner types a keyword; a Python worker pulls
stories about it from news outlets and Reddit, tags each one automatically,
and a Rust service serves a mobile-first web app that lays them out
magazine-style, with Obsidian-like links between stories, topics, people,
places and organisations.

"News Bulletin" is a working name (not yet decided).

**Status: Phase 0 (repo, skeleton and guardrails).** The plan lives in the
owner's vault; once the repo is established, this README is the source of
truth.

## Repository layout and tooling

Monorepo: a Rust API, a Python scraper worker, a Vite web app and the Postgres schema.

| Dir | What | Toolchain pin | Lockfile |
|---|---|---|---|
| `server/` | Rust: axum, tokio, sqlx, serde, tracing | `rust-toolchain.toml` → **Rust 1.88.0** | `server/Cargo.lock` |
| `scraper/` | Python package (uv) | `.python-version` → **Python 3.12** | `scraper/uv.lock` (with hashes) |
| `web/` | Vite + TypeScript | `.nvmrc` → **Node 22.23.5** | `web/package-lock.json` |
| `db/migrations/` | Postgres migrations (sqlx format) | | |

Toolchains are pinned in the files above (copies sit in each subdirectory so tools find them). Bump a pin and its lockfile in one change, and update this table.
All installs in CI are from the lockfiles (`--locked`, `npm ci`).

### Skeleton behaviour
The server serves only `GET /healthz` and `GET /metrics`. **Every other route is denied** (empty 404); new routes must be added deliberately.

### Develop
```
cd server  && cargo test
cd scraper && uv sync --locked && uv run pytest
cd web     && npm ci && npm run build
```

### Secrets
Never commit secrets. Copy `.env.example` to `.env` (git-ignored) and fill it in.

### CI and dependency audit
`.github/workflows/ci.yml` runs: `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo audit`; `ruff`, `pytest`, `pip-audit` (on the hash-pinned export); `npm ci`, `tsc` + `vite build`, `npm audit`. It also runs weekly, so new advisories fail the build. Audit findings are fixed by severity per the SEC-04 requirement.

## Purpose

Follow the topics the owner cares about in one place, without a feed. Each
story is a short card (headline, source, time, summary, picture, tags) with
a link to the original article. Two angles on one event, such as a news report
and the Reddit thread about it, sit side by side, linked.

## Users

- **One user: the owner.** There are no accounts, no login, no roles and no
  sharing.
- Access is by network: LAN and Tailscale, plus a public hostname behind
  Cloudflare Access. The service checks the Access token itself on the public
  hostname.
- Phone first. The desktop layout is a wider version of the phone layout.

## Pieces

| Piece | Tech | Job |
|---|---|---|
| Service | Rust | API, search, serves the built web app |
| Worker | Python | keyword runs: fetch, clean, de-duplicate, translate, tag, store |
| Web app | Vite + TypeScript | bookshelf, magazine pages, link sidebar, graph |
| Database | PostgreSQL | stories, tags, entities, links, jobs |

The service and the worker never call each other. They share the database,
with a jobs table as the hand-off.

## Non-goals

- **No full-text re-publishing.** Only headline, summary and link are stored.
  Pictures and video are linked, never re-hosted.
- **No Quora.** Its terms forbid scraping.
- **No native mobile app.** The web app is designed for the phone, and can be
  added to the home screen.
- **No schedule.** A watch runs only when the owner presses Run. There is no
  cron or background re-run.
- No accounts, comments, sharing or social features.
- Not a general crawler. It fetches only what a keyword asks for.
- No LLM. Tagging is keyword matching plus very light local NLP.
- Not real security for hidden categories (see below).

## Where it stops

Everything in the system ends at: a keyword goes in, tagged story summaries
with links to the originals come out, and the owner reads, tidies and deletes
them. The system does not read the articles for the owner, publish anywhere,
notify anyone, or act on any story. Sources are news outlets (search plus a
preferred list) and Reddit.

## Sensitive data

Stories are public news summaries and links, so they are not sensitive. The
only sensitive items are:

- **The hidden-category PIN**, stored hashed (Argon2) and rate-limited.
- **The Reddit API credentials and the Cloudflare Access team/audience
  values.** They live in the server's `.env` file, never in git. The repo
  carries only `.env.example` with placeholder names.

Hidden categories are **kept out of sight, not real security.** The PIN stops
a glance over the shoulder. It is not protection against someone who has
access to the server or the database. Nothing hidden may appear on the normal
side of the API (no links, counts, search hits or graph nodes), but the data
is not encrypted.

Never put a real secret in a commit, an issue, a log line or a test fixture.

## Done when (per phase)

Each line is a check someone can run.

**Phase 0: repo, skeleton and guardrails**
- CI builds the Rust service, the Python worker and the Vite app, and applies
  the Postgres schema, all from a clean checkout.
- `GET /healthz` returns 200, and `GET /metrics` returns metrics text.
- A request to an unknown route is denied (404 or 401, never a page).
- `git ls-files` contains no `.env` file and no credential; `.env.example`
  exists.
- This README has the purpose, users, non-goals, sensitive data and known gaps
  sections.

**Phase 1: one keyword, one source, end to end**
- Running the worker from the command line with one keyword stores tagged
  stories (summary and link only, no full text) for it.
- The front page and story endpoints return those stories, and the web app
  shows a magazine page of them at phone width.
- A non-English story shows an English title and summary, with the original
  one click away.
- Every story with a picture or video shows it from the stored link.

**Phase 2: watches and Reddit**
- A watch created in the web app runs only when Run is pressed, and the run
  shows as a job with its result.
- A Reddit search honours subreddit, sort and time window options, and a
  thread is linked to the story it points at.
- The same event from two outlets appears once on the front page.

**Phase 3: the Obsidian part**
- A story's page lists everything linked to it, and a tag or entity page
  lists its stories.
- The graph view loads a time-windowed, weak-links-hidden graph.
- Tag merge, rename and alias work, and the dictionary is editable.
- A test seeds a hidden story and checks that no normal-side endpoint (list,
  count, search, links, graph, tag and entity pages, direct id lookup)
  returns it or its name, and that a direct lookup returns 404 without the
  unlock token.
- The PIN is stored hashed, and repeated wrong attempts are rate-limited.

**Phase 4: polish and deploy**
- Search finds a story by headline, and the app installs to the home screen.
- Deleting one story, batch delete, and the auto-delete job (off by default)
  each remove only what they should.
- `/healthz`, `/readyz` and `/metrics` respond, and logs are written.
- The create and update scripts build a working LXC, and the Cloudflare
  Access hostname rejects a request without a valid token.

## Known gaps

From the plan's risks. These are accepted for now, not solved.

- **Copyright.** Articles belong to their outlets. Keeping only a summary,
  headline and link lowers the risk but does not remove it. Making the
  service public would change the legal picture.
- **Site terms.** Some sites forbid scraping. Feeds and official APIs are
  preferred. Reddit API terms must be re-read before building the Reddit
  source.
- **Sites change.** HTML scrapers can break silently. Each job records its
  failures so a broken source shows in the web app.
- **Blocking and rate limits.** The worker goes slowly, caches and backs off,
  but a source can still block it.
- **Tag sprawl.** Near-synonym tags make the graph useless unless aliases and
  merging exist from the start.
- **Graph size.** Thousands of stories times tags is heavy in a browser, so
  the graph is always filtered by time window with weak links hidden.
- **Duplicates.** Syndicated wire stories fill the front page unless
  de-duplicated into events.
- **Hidden categories are not secure** (see Sensitive data).
- **No backups, restore test, alerts or update procedure yet.** To be planned
  before Phase 4.
