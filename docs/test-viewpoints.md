# Test viewpoints

The owner's checklist (`Test viewpoints`, SCOPE-07) applied to News Bulletin.
Each viewpoint is **tested** (with the test or check that covers it), **N/A**
(why) or **not yet** (with the phase that adds the feature). This repo is at
Phase 0, so many are "not yet" because the feature does not exist. When a phase
lands a feature, it changes the row in the same change.

`scripts/check-test-viewpoints.sh` runs in CI and fails if a viewpoint is
missing, a row has no status, or a named test or script does not exist.

Automated checks run in CI: `service` (`cargo test`), `schema` (migrations
twice + `service/tests/schema_test.sql`), `secret-scan`, `viewpoints`.

## System viewpoints

| Viewpoint | Status | How / why |
|---|---|---|
| Hidden leak | tested (schema) / not yet (API) | Schema: `service/tests/schema_test.sql` checks `story.hidden` follows hidden tags and clears again. API: the single visibility filter, and no hidden links, counts, search hits or graph nodes on the normal side, are tested with the hidden-books item (Phase 3); manual check until then: none, nothing is served yet. |
| Translation fallback | not yet | The worker (Phase 1) is where translation lives. Test then: translator down or returns empty, so the original headline shows with its language marked. |
| Dedup | not yet | Worker (Phase 1). Schema-level uniqueness on story URLs is covered by `schema_test.sql`. Test then: same story from two outlets and a re-run give one card. |
| Mobile width | not yet | Web app (Phase 1). Manual check at 360 px and 390 px width, no sideways scroll, tap targets at least 44 px; automated viewport test when the Vite app exists. |
| Access fail-closed | tested | `tests::unregistered_route_is_not_reachable_without_valid_caller`, `tests::cloudflare_requests_ignore_source_address`, `tests::verifier_failure_denies`, `tests::public_paths_need_no_caller`, `tests::public_list_in_code_equals_docs`. Unknown caller, Cloudflare marker without a valid token, verifier error and panic are all denied. |
| Empty states | not yet | Web app (Phase 1): empty shelf, watch with no stories, no search hits each show a message and a next step. Manual check until automated. |

## Input

| # | Viewpoint | Status | How / why |
|---|---|---|---|
| V-01 | Normal input | tested | `tests::trusted_network_passes_and_unknown_route_is_404_json`, `tests::public_paths_need_no_caller`. Feature flows: not yet (Phase 1). |
| V-02 | Empty and boundary input | not yet | No inputs exist yet. Schema constraints are covered by `schema_test.sql`. Web empty states: see above. |
| V-03 | Bad input | tested | `tests::wrong_method_gets_json_405` and the JSON error shape (`docs/api.md`). Encoding checks for scraped text: not yet (Phase 1). |
| V-04 | Duplicate input | not yet | See Dedup. Double-click on Run must not start two jobs: Phase 2. |
| V-05 | Large input | not yet | Body-size limit (413) is documented; test it when the first POST route exists. |

## Environment

| # | Viewpoint | Status | How / why |
|---|---|---|---|
| V-06 | Restart | not yet | Needs the deployed LXC (Phase 4); manual `pct reboot` and `/readyz` check then. |
| V-07 | Dependency down | not yet | No database connection yet. `/readyz` returns 503 until ready (`docs/api.md`); test the database-down case when it connects. |
| V-08 | Network loss | not yet | Worker fetches (Phase 1): a dropped fetch fails the run, not the service. |
| V-09 | Disk full | N/A | Logs go to stdout (journald, capped); Postgres volume monitoring is a Phase 4 ops item. |
| V-10 | Slow dependency | not yet | Timeouts on outlet and translation calls (Phase 1). |

## Change

| # | Viewpoint | Status | How / why |
|---|---|---|---|
| V-11 | Upgrade | tested | `.github/workflows/schema.yml` runs `scripts/test-schema.sh`: migrations apply, and apply again as a no-op. |
| V-12 | Rollback | tested (record) / not yet (drill) | `CHANGELOG.md` and `docs/release.md`; `tests::metrics_carry_build_info_matching_changelog` fails if the running version has no changelog entry. A real rollback drill is part of Phase 4. |
| V-13 | Restore | not yet | Backups and restore test are Phase 4. |
| V-14 | Config change | tested | Missing variables exit 78 with names only (`docs/configuration.md`); `scripts/check-env-example.sh` fails CI if `.env.example` drifts from the code. |

## Use

| # | Viewpoint | Status | How / why |
|---|---|---|---|
| V-15 | Concurrent use | N/A | One user. Two tabs reading is plain reads; revisit with the Run button (Phase 2). |
| V-16 | Long-running work | not yet | Job table and worker across restart: Phase 2. |
| V-17 | Clients | not yet | Phone and desktop browsers (FUNC-04) when the web app exists; see Mobile width. |
| V-18 | Access | tested | Same tests as Access fail-closed. No login exists, so session expiry is N/A. |
