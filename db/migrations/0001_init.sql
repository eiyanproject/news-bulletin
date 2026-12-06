-- Skeleton migration: proves the migration path. Real schema arrives with the data model item.
CREATE TABLE schema_info (
    id         SMALLINT PRIMARY KEY CHECK (id = 1),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
INSERT INTO schema_info (id) VALUES (1);
