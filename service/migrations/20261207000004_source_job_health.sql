-- Per-source job health, read by the service's /metrics (NEWS-18). The worker
-- only writes `job` rows; this view turns them into the gauges. Sources are the
-- entries of watch.sources; only finished jobs (succeeded/failed) count.
-- consecutive_failures = failed jobs after the latest success (all of them if none).
CREATE OR REPLACE VIEW source_job_health AS
WITH runs AS (
    SELECT u.src AS source, j.id, j.status, j.finished_at
    FROM job j
    JOIN watch w ON w.id = j.watch_id
    CROSS JOIN LATERAL unnest(w.sources) AS u(src)
    WHERE j.status IN ('succeeded', 'failed')
), last_ok AS (
    SELECT source, max(id) AS id, max(finished_at) AS at
    FROM runs WHERE status = 'succeeded' GROUP BY source
)
SELECT r.source,
       l.at AS last_success_at,
       count(*) FILTER (WHERE r.status = 'failed' AND r.id > COALESCE(l.id, 0)) AS consecutive_failures
FROM runs r
LEFT JOIN last_ok l ON l.source = r.source
GROUP BY r.source, l.id, l.at;
