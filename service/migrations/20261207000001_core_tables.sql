-- Core tables. See docs/data-model.md. All DDL is guarded so a re-run is a no-op.
CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE IF NOT EXISTS watch (
    id                   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    query                text        NOT NULL CHECK (length(btrim(query)) > 0),
    sources              text[]      NOT NULL DEFAULT '{}',
    reddit_subreddits    text[]      NOT NULL DEFAULT '{}',
    reddit_sort          text        NOT NULL DEFAULT 'relevance'
                         CHECK (reddit_sort IN ('relevance','hot','top','new','comments')),
    reddit_time_window   text        NOT NULL DEFAULT 'week'
                         CHECK (reddit_time_window IN ('hour','day','week','month','year','all')),
    created_at           timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS job (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    watch_id     bigint      NOT NULL REFERENCES watch(id) ON DELETE CASCADE,
    status       text        NOT NULL DEFAULT 'queued'
                 CHECK (status IN ('queued','running','succeeded','failed','cancelled')),
    started_at   timestamptz,
    finished_at  timestamptz,
    found        integer     NOT NULL DEFAULT 0 CHECK (found >= 0),
    new          integer     NOT NULL DEFAULT 0 CHECK (new >= 0),
    failed       integer     NOT NULL DEFAULT 0 CHECK (failed >= 0),
    error        text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (finished_at IS NULL OR started_at IS NULL OR finished_at >= started_at)
);

CREATE TABLE IF NOT EXISTS source (
    id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind    text NOT NULL CHECK (kind IN ('news','reddit','rss','other')),
    name    text NOT NULL CHECK (length(btrim(name)) > 0),
    domain  text,
    UNIQUE (kind, name)
);

CREATE TABLE IF NOT EXISTS event (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    title       text        NOT NULL,
    first_seen  timestamptz NOT NULL DEFAULT now(),
    last_seen   timestamptz NOT NULL DEFAULT now(),
    CHECK (last_seen >= first_seen)
);

CREATE TABLE IF NOT EXISTS story (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- The caller stores the NORMALISED url; the unique index rejects duplicates.
    url           text        NOT NULL
                  CHECK (url ~ '^https?://[^[:space:]#]+$'),
    language      text,
    title         text        NOT NULL CHECK (length(btrim(title)) > 0),
    summary       text,
    title_en      text,
    summary_en    text,
    image_url     text,
    author        text,
    published_at  timestamptz,
    fetched_at    timestamptz NOT NULL DEFAULT now(),
    source_id     bigint      REFERENCES source(id) ON DELETE RESTRICT,
    event_id      bigint      REFERENCES event(id)  ON DELETE SET NULL,
    score         integer,
    comments      integer,
    -- Kept in step with the story's tags by trigger (any hidden tag => hidden).
    hidden        boolean     NOT NULL DEFAULT false,
    search        tsvector GENERATED ALWAYS AS (
        to_tsvector('simple',
            coalesce(title,'') || ' ' || coalesce(summary,'') || ' ' ||
            coalesce(title_en,'') || ' ' || coalesce(summary_en,''))
    ) STORED
);
CREATE UNIQUE INDEX IF NOT EXISTS story_url_key ON story (url);

CREATE TABLE IF NOT EXISTS tag (
    id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name    text    NOT NULL CHECK (length(btrim(name)) > 0),
    kind    text    NOT NULL CHECK (kind IN ('category','topic')),
    hidden  boolean NOT NULL DEFAULT false,
    CHECK (kind = 'category' OR NOT hidden)  -- only categories can be hidden
);
CREATE UNIQUE INDEX IF NOT EXISTS tag_name_key ON tag (lower(name));

CREATE TABLE IF NOT EXISTS tag_alias (
    id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    alias   text   NOT NULL CHECK (length(btrim(alias)) > 0),
    tag_id  bigint NOT NULL REFERENCES tag(id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS tag_alias_key ON tag_alias (lower(alias));

CREATE TABLE IF NOT EXISTS entity (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name       text NOT NULL CHECK (length(btrim(name)) > 0),
    type       text NOT NULL CHECK (type IN ('person','org','place')),
    canonical  text NOT NULL CHECK (length(btrim(canonical)) > 0)
);
CREATE UNIQUE INDEX IF NOT EXISTS entity_canonical_key ON entity (type, lower(canonical));

CREATE TABLE IF NOT EXISTS media (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    story_id   bigint  NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    kind       text    NOT NULL CHECK (kind IN ('image','video','embed')),
    url        text    NOT NULL,
    thumb_url  text,
    width      integer CHECK (width > 0),
    height     integer CHECK (height > 0),
    provider   text,
    position   integer NOT NULL DEFAULT 0 CHECK (position >= 0),
    UNIQUE (story_id, url)
);

CREATE TABLE IF NOT EXISTS match_term (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tag_id     bigint REFERENCES tag(id)    ON DELETE CASCADE,
    entity_id  bigint REFERENCES entity(id) ON DELETE CASCADE,
    language   text   NOT NULL DEFAULT 'en',
    term       text   NOT NULL CHECK (length(btrim(term)) > 0),
    -- exactly one owner: a tag (incl. category) or an entity
    CHECK ((tag_id IS NULL) <> (entity_id IS NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS match_term_tag_key
    ON match_term (tag_id, language, lower(term)) WHERE tag_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS match_term_entity_key
    ON match_term (entity_id, language, lower(term)) WHERE entity_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS suggested_tag (
    id      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    phrase  text NOT NULL CHECK (length(btrim(phrase)) > 0),
    status  text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','accepted','rejected'))
);
CREATE UNIQUE INDEX IF NOT EXISTS suggested_tag_phrase_key ON suggested_tag (lower(phrase));

-- Single-row settings table: the CHECK pins the only allowed row to id = true.
CREATE TABLE IF NOT EXISTS setting (
    id                      boolean PRIMARY KEY DEFAULT true CHECK (id),
    auto_delete_enabled     boolean NOT NULL DEFAULT false,
    auto_delete_after_days  integer NOT NULL DEFAULT 365 CHECK (auto_delete_after_days > 0),
    hidden_pin_hash         text    -- Argon2 hash only; never the PIN
);
INSERT INTO setting (id) VALUES (true) ON CONFLICT DO NOTHING;
