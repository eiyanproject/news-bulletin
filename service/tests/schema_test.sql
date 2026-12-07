-- Schema checks. Run against a migrated, empty database:  psql -v ON_ERROR_STOP=1 -f this
-- Everything runs in one transaction that is rolled back.
BEGIN;

CREATE FUNCTION pg_temp.must_fail(stmt text, label text) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    BEGIN
        EXECUTE stmt;
    EXCEPTION WHEN integrity_constraint_violation THEN
        RETURN;
    END;
    RAISE EXCEPTION 'expected rejection but accepted: %', label;
END $$;

CREATE FUNCTION pg_temp.assert(ok boolean, label text) RETURNS void LANGUAGE plpgsql AS $$
BEGIN IF NOT ok THEN RAISE EXCEPTION 'assertion failed: %', label; END IF; END $$;

INSERT INTO source (kind, name) VALUES ('news','Test Wire');
INSERT INTO event (title) VALUES ('E1');
INSERT INTO story (url, title, source_id, event_id)
    SELECT 'https://example.com/a', 'A', s.id, e.id FROM source s, event e;

-- duplicate normalised URL
SELECT pg_temp.must_fail($$INSERT INTO story (url,title) VALUES ('https://example.com/a','dup')$$, 'duplicate url');
-- non-normalised URL (fragment / no scheme)
SELECT pg_temp.must_fail($$INSERT INTO story (url,title) VALUES ('https://example.com/b#x','frag')$$, 'fragment url');
SELECT pg_temp.must_fail($$INSERT INTO story (url,title) VALUES ('example.com/c','t')$$, 'no scheme');
-- orphan link rows
SELECT pg_temp.must_fail($$INSERT INTO story_tag (story_id,tag_id,origin) VALUES (-1,-1,'rule')$$, 'orphan story_tag');
SELECT pg_temp.must_fail($$INSERT INTO story_entity (story_id,entity_id,origin) VALUES (-1,-1,'rule')$$, 'orphan story_entity');
SELECT pg_temp.must_fail($$INSERT INTO story_watch (story_id,watch_id) VALUES (-1,-1)$$, 'orphan story_watch');
SELECT pg_temp.must_fail($$INSERT INTO media (story_id,kind,url) VALUES (-1,'image','https://x/y.jpg')$$, 'orphan media');
SELECT pg_temp.must_fail($$INSERT INTO job (watch_id) VALUES (-1)$$, 'orphan job');
SELECT pg_temp.must_fail($$INSERT INTO tag_alias (alias,tag_id) VALUES ('x',-1)$$, 'orphan alias');
SELECT pg_temp.must_fail($$INSERT INTO relation (kind,from_story_id,to_story_id) VALUES ('story_related',-1,-2)$$, 'orphan relation');
SELECT pg_temp.must_fail($$INSERT INTO match_term (term) VALUES ('t')$$, 'match_term without owner');
SELECT pg_temp.must_fail($$INSERT INTO setting (id) VALUES (false)$$, 'second setting row');

-- fill link rows for story A
INSERT INTO watch (query) VALUES ('chips');
INSERT INTO job (watch_id) SELECT id FROM watch;
INSERT INTO tag (name, kind) VALUES ('semiconductor','topic');
INSERT INTO tag (name, kind, hidden) VALUES ('private','category', true);
INSERT INTO entity (name, type, canonical) VALUES ('TSMC','org','TSMC');
INSERT INTO story (url, title) VALUES ('https://example.com/other', 'B');
INSERT INTO story_tag (story_id, tag_id, origin) SELECT s.id, t.id, 'rule' FROM story s, tag t WHERE s.title='A' AND t.name='semiconductor';
INSERT INTO story_entity (story_id, entity_id, origin) SELECT s.id, e.id, 'ner' FROM story s, entity e WHERE s.title='A';
INSERT INTO story_watch SELECT s.id, w.id FROM story s, watch w WHERE s.title='A';
INSERT INTO media (story_id, kind, url) SELECT id, 'image', 'https://x/y.jpg' FROM story WHERE title='A';
INSERT INTO relation (kind, from_story_id, to_story_id)
    SELECT 'story_related', a.id, b.id FROM story a, story b WHERE a.title='A' AND b.title='B';
INSERT INTO suggested_tag (phrase) VALUES ('new phrase');
INSERT INTO suggested_tag_story SELECT st.id, s.id FROM suggested_tag st, story s WHERE s.title='A';

-- hidden column follows hidden categories
SELECT pg_temp.assert(NOT (SELECT hidden FROM story WHERE title='A'), 'A visible');
INSERT INTO story_tag (story_id, tag_id, origin) SELECT s.id, t.id, 'manual' FROM story s, tag t WHERE s.title='A' AND t.name='private';
SELECT pg_temp.assert((SELECT hidden FROM story WHERE title='A'), 'A hidden after hidden tag');
DELETE FROM story_tag USING tag t WHERE t.id = tag_id AND t.name='private';
SELECT pg_temp.assert(NOT (SELECT hidden FROM story WHERE title='A'), 'A visible again');

-- deleting a story cascades its link rows, and drops the now-empty event
DELETE FROM story WHERE title='A';
SELECT pg_temp.assert((SELECT count(*) FROM story_tag)=0, 'story_tag cascaded');
SELECT pg_temp.assert((SELECT count(*) FROM story_entity)=0, 'story_entity cascaded');
SELECT pg_temp.assert((SELECT count(*) FROM story_watch)=0, 'story_watch cascaded');
SELECT pg_temp.assert((SELECT count(*) FROM media)=0, 'media cascaded');
SELECT pg_temp.assert((SELECT count(*) FROM relation)=0, 'relation cascaded');
SELECT pg_temp.assert((SELECT count(*) FROM suggested_tag_story)=0, 'suggested_tag_story cascaded');
SELECT pg_temp.assert((SELECT count(*) FROM event)=0, 'empty event removed');
-- parents survive
SELECT pg_temp.assert((SELECT count(*) FROM tag)=2 AND (SELECT count(*) FROM entity)=1, 'tags/entities kept');

-- source_job_health: consecutive failures reset by a success, per source
INSERT INTO watch (query, sources) VALUES ('hw', ARRAY['alpha','beta']);
INSERT INTO job (watch_id, status, finished_at) SELECT id, 'failed', now() FROM watch WHERE query='hw';
INSERT INTO job (watch_id, status, finished_at) SELECT id, 'failed', now() FROM watch WHERE query='hw';
SELECT pg_temp.assert((SELECT consecutive_failures FROM source_job_health WHERE source='alpha')=2, 'alpha 2 failures');
SELECT pg_temp.assert((SELECT last_success_at FROM source_job_health WHERE source='alpha') IS NULL, 'alpha never succeeded');
INSERT INTO job (watch_id, status, finished_at) SELECT id, 'succeeded', now() FROM watch WHERE query='hw';
SELECT pg_temp.assert((SELECT consecutive_failures FROM source_job_health WHERE source='beta')=0, 'success resets');
SELECT pg_temp.assert((SELECT last_success_at FROM source_job_health WHERE source='beta') IS NOT NULL, 'last success set');
INSERT INTO job (watch_id, status, finished_at) SELECT id, 'failed', now() FROM watch WHERE query='hw';
SELECT pg_temp.assert((SELECT consecutive_failures FROM source_job_health WHERE source='alpha')=1, 'failure after success counts 1');

ROLLBACK;
SELECT 'schema tests passed' AS result;
