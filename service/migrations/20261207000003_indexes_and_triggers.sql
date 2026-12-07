-- Lookup, full-text and fuzzy (pg_trgm) indexes, plus the two rules the
-- database keeps itself: story.hidden and empty-event clean-up.

CREATE INDEX IF NOT EXISTS story_search_idx        ON story USING gin (search);
CREATE INDEX IF NOT EXISTS story_title_trgm_idx    ON story USING gin (title gin_trgm_ops);
CREATE INDEX IF NOT EXISTS story_title_en_trgm_idx ON story USING gin (title_en gin_trgm_ops);
CREATE INDEX IF NOT EXISTS story_published_idx     ON story (published_at DESC);
CREATE INDEX IF NOT EXISTS story_event_idx         ON story (event_id);
CREATE INDEX IF NOT EXISTS story_source_idx        ON story (source_id);
CREATE INDEX IF NOT EXISTS story_visible_idx       ON story (published_at DESC) WHERE NOT hidden;
CREATE INDEX IF NOT EXISTS job_watch_idx           ON job (watch_id, created_at DESC);
CREATE INDEX IF NOT EXISTS media_story_idx         ON media (story_id, position);
CREATE INDEX IF NOT EXISTS tag_name_trgm_idx       ON tag          USING gin (name gin_trgm_ops);
CREATE INDEX IF NOT EXISTS tag_alias_trgm_idx      ON tag_alias    USING gin (alias gin_trgm_ops);
CREATE INDEX IF NOT EXISTS tag_alias_tag_idx       ON tag_alias (tag_id);
CREATE INDEX IF NOT EXISTS entity_name_trgm_idx    ON entity       USING gin (name gin_trgm_ops);
CREATE INDEX IF NOT EXISTS match_term_trgm_idx     ON match_term   USING gin (term gin_trgm_ops);
CREATE INDEX IF NOT EXISTS suggested_tag_trgm_idx  ON suggested_tag USING gin (phrase gin_trgm_ops);

-- story.hidden = any of its tags is hidden. Recomputed when links or the tag flag change.
CREATE OR REPLACE FUNCTION nb_refresh_story_hidden(p_story bigint) RETURNS void
LANGUAGE sql AS $$
    UPDATE story s SET hidden = EXISTS (
        SELECT 1 FROM story_tag st JOIN tag t ON t.id = st.tag_id
        WHERE st.story_id = s.id AND t.hidden)
    WHERE s.id = p_story;
$$;

CREATE OR REPLACE FUNCTION nb_story_tag_changed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP IN ('INSERT','UPDATE') THEN PERFORM nb_refresh_story_hidden(NEW.story_id); END IF;
    IF TG_OP IN ('DELETE','UPDATE') THEN PERFORM nb_refresh_story_hidden(OLD.story_id); END IF;
    RETURN NULL;
END $$;

DROP TRIGGER IF EXISTS story_tag_hidden ON story_tag;
CREATE TRIGGER story_tag_hidden AFTER INSERT OR UPDATE OR DELETE ON story_tag
    FOR EACH ROW EXECUTE FUNCTION nb_story_tag_changed();

CREATE OR REPLACE FUNCTION nb_tag_hidden_changed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM nb_refresh_story_hidden(story_id) FROM story_tag WHERE tag_id = NEW.id;
    RETURN NULL;
END $$;

DROP TRIGGER IF EXISTS tag_hidden_flag ON tag;
CREATE TRIGGER tag_hidden_flag AFTER UPDATE OF hidden ON tag
    FOR EACH ROW WHEN (OLD.hidden IS DISTINCT FROM NEW.hidden)
    EXECUTE FUNCTION nb_tag_hidden_changed();

-- An event left with no stories goes with them (on story delete or move).
CREATE OR REPLACE FUNCTION nb_drop_empty_event() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.event_id IS NOT NULL
       AND (TG_OP = 'DELETE' OR NEW.event_id IS DISTINCT FROM OLD.event_id) THEN
        DELETE FROM event e WHERE e.id = OLD.event_id
            AND NOT EXISTS (SELECT 1 FROM story s WHERE s.event_id = e.id);
    END IF;
    RETURN NULL;
END $$;

DROP TRIGGER IF EXISTS story_drop_empty_event ON story;
CREATE TRIGGER story_drop_empty_event AFTER DELETE OR UPDATE OF event_id ON story
    FOR EACH ROW EXECUTE FUNCTION nb_drop_empty_event();
