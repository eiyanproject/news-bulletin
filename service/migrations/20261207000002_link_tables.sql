-- Link tables: every column is a foreign key; deleting a parent removes its links.

CREATE TABLE IF NOT EXISTS story_tag (
    story_id    bigint NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    tag_id      bigint NOT NULL REFERENCES tag(id)   ON DELETE CASCADE,
    origin      text   NOT NULL CHECK (origin IN ('rule','ner','model','manual')),
    confidence  real   NOT NULL DEFAULT 1 CHECK (confidence >= 0 AND confidence <= 1),
    PRIMARY KEY (story_id, tag_id)
);
CREATE INDEX IF NOT EXISTS story_tag_tag_idx ON story_tag (tag_id);

CREATE TABLE IF NOT EXISTS story_entity (
    story_id    bigint NOT NULL REFERENCES story(id)  ON DELETE CASCADE,
    entity_id   bigint NOT NULL REFERENCES entity(id) ON DELETE CASCADE,
    origin      text   NOT NULL CHECK (origin IN ('rule','ner','model','manual')),
    confidence  real   NOT NULL DEFAULT 1 CHECK (confidence >= 0 AND confidence <= 1),
    PRIMARY KEY (story_id, entity_id)
);
CREATE INDEX IF NOT EXISTS story_entity_entity_idx ON story_entity (entity_id);

CREATE TABLE IF NOT EXISTS story_watch (
    story_id  bigint NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    watch_id  bigint NOT NULL REFERENCES watch(id) ON DELETE CASCADE,
    PRIMARY KEY (story_id, watch_id)
);
CREATE INDEX IF NOT EXISTS story_watch_watch_idx ON story_watch (watch_id);

-- The "story_ids" of a suggested tag, as real rows so they cannot dangle.
CREATE TABLE IF NOT EXISTS suggested_tag_story (
    suggested_tag_id  bigint NOT NULL REFERENCES suggested_tag(id) ON DELETE CASCADE,
    story_id          bigint NOT NULL REFERENCES story(id)         ON DELETE CASCADE,
    PRIMARY KEY (suggested_tag_id, story_id)
);
CREATE INDEX IF NOT EXISTS suggested_tag_story_story_idx ON suggested_tag_story (story_id);

-- Computed links (a rebuildable cache). A relation joins two nodes of the same
-- type, so each end is a real foreign key: exactly one pair of columns is set,
-- chosen by kind.
CREATE TABLE IF NOT EXISTS relation (
    id             bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind           text   NOT NULL
                   CHECK (kind IN ('story_related','story_discusses','entity_cooccur','tag_cooccur')),
    from_story_id  bigint REFERENCES story(id)  ON DELETE CASCADE,
    to_story_id    bigint REFERENCES story(id)  ON DELETE CASCADE,
    from_entity_id bigint REFERENCES entity(id) ON DELETE CASCADE,
    to_entity_id   bigint REFERENCES entity(id) ON DELETE CASCADE,
    from_tag_id    bigint REFERENCES tag(id)    ON DELETE CASCADE,
    to_tag_id      bigint REFERENCES tag(id)    ON DELETE CASCADE,
    strength       real   NOT NULL DEFAULT 1 CHECK (strength >= 0),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (
        (kind IN ('story_related','story_discusses')
            AND from_story_id IS NOT NULL AND to_story_id IS NOT NULL
            AND from_story_id <> to_story_id
            AND num_nonnulls(from_entity_id,to_entity_id,from_tag_id,to_tag_id) = 0)
     OR (kind = 'entity_cooccur'
            AND from_entity_id IS NOT NULL AND to_entity_id IS NOT NULL
            AND from_entity_id <> to_entity_id
            AND num_nonnulls(from_story_id,to_story_id,from_tag_id,to_tag_id) = 0)
     OR (kind = 'tag_cooccur'
            AND from_tag_id IS NOT NULL AND to_tag_id IS NOT NULL
            AND from_tag_id <> to_tag_id
            AND num_nonnulls(from_story_id,to_story_id,from_entity_id,to_entity_id) = 0)
    )
);
CREATE UNIQUE INDEX IF NOT EXISTS relation_story_key
    ON relation (kind, from_story_id, to_story_id) WHERE from_story_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS relation_entity_key
    ON relation (from_entity_id, to_entity_id) WHERE from_entity_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS relation_tag_key
    ON relation (from_tag_id, to_tag_id) WHERE from_tag_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS relation_to_story_idx  ON relation (to_story_id)  WHERE to_story_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS relation_to_entity_idx ON relation (to_entity_id) WHERE to_entity_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS relation_to_tag_idx    ON relation (to_tag_id)    WHERE to_tag_id IS NOT NULL;
