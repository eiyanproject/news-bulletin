# Data model

PostgreSQL. Migrations are `service/migrations/*.sql` (sqlx). Apply with
`sqlx migrate run` from `service/`; running it again does nothing. Checks:
`scripts/test-schema.sh` (CI job `schema`) migrates twice, then runs
`service/tests/schema_test.sql`.

Classes: **master** = owner-curated, **transaction** = written by the worker,
**reference** = dictionary, **cache** = rebuildable, **log** = history.

| Table | Class | Meaning | Written by |
|---|---|---|---|
| `watch` | master | a keyword the owner follows, with source and Reddit options | owner (service) |
| `job` | log | one run of a watch: status, counts, error | service creates, worker updates |
| `source` | reference | an outlet or subreddit | worker |
| `story` | transaction | one article or thread; summary and link only, no full text | worker; owner deletes |
| `event` | transaction | stories about one happening | worker; removed by trigger when empty |
| `tag` | master | topic or category; categories may be `hidden` | owner, seed |
| `tag_alias` | reference | alias to tag (merges) | owner |
| `entity` | transaction | person / org / place | worker |
| `match_term` | reference | dictionary term for exactly one tag or entity, per language | owner |
| `suggested_tag` (+ `suggested_tag_story`) | transaction | NLP phrase awaiting the owner, and the stories it came from | worker; owner resolves |
| `setting` | master | single row: auto-delete switch and age, `hidden_pin_hash` (Argon2) | owner |
| `media` | transaction | picture/video/embed link for a story, never re-hosted | worker |
| `story_tag`, `story_entity` | transaction | tagging, with `origin` (rule/ner/model/manual) and `confidence` | worker; owner (manual) |
| `story_watch` | transaction | which watch found the story | worker |
| `relation` | cache | computed links with `strength`: story-related, story-discusses (thread to article), entity co-occurrence, tag co-occurrence | worker, incrementally per story |

## Integrity rules (enforced by the database)

- `story.url` has a unique index and a check (http(s), no whitespace, no
  fragment). The caller normalises the URL (lowercase host, strip fragment and
  tracking parameters) before insert; the database rejects duplicates.
- Every link table (`story_tag`, `story_entity`, `story_watch`,
  `suggested_tag_story`, `media`, `tag_alias`, `match_term`, `job`, `relation`)
  has foreign keys on all its ends, so an orphan row is rejected.
- **Cascade:** deleting a story deletes its `story_tag`, `story_entity`,
  `story_watch`, `media`, `suggested_tag_story` and `relation` rows. Deleting a
  watch deletes its jobs and `story_watch` rows (not the stories). Deleting a
  tag or entity deletes its links, aliases, terms and relations.
  `story.source_id` is `RESTRICT`; `story.event_id` is `SET NULL`.
- A trigger deletes an `event` when its last story is deleted or moved away.
- `story.hidden` is kept by trigger: true when any of the story's tags is a
  hidden category. Only categories can be hidden (check on `tag`). Normal-side
  queries must filter `NOT hidden` (partial index `story_visible_idx`).
- `relation` ends are real foreign keys, one typed pair per kind (check
  constraint); no self-links; unique per pair.
- `setting` holds one row only (`id` is a boolean pinned to true).
- Names are unique case-insensitively (`tag`, `tag_alias`, `entity` per type).
- `origin = manual` rows are never overwritten by a worker re-run: the worker
  must upsert with `ON CONFLICT ... DO NOTHING` or `WHERE origin <> 'manual'`.

## Search

`story.search` is a stored `tsvector` (`simple` config, title, summary and
English versions) with a GIN index. `pg_trgm` GIN indexes cover story titles,
tag, alias, entity and term names, and suggested phrases, for fuzzy and
Japanese matching.

## Crash consistency (REL-07)

All writes are ordinary PostgreSQL transactions (WAL). The worker must store a
story and its links in one transaction. Backups must be `pg_dump`, not a copy
of the live data directory.

## Not covered here

Retention policy beyond the `setting` columns (the auto-delete job itself) and
story/URL normalisation code are later items.
