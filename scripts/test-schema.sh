#!/usr/bin/env bash
# Apply migrations to the database in DATABASE_URL, apply them again (must be a
# no-op), then run the schema checks. Needs sqlx-cli and psql.
set -euo pipefail
cd "$(dirname "$0")/../service"
: "${DATABASE_URL:?set DATABASE_URL to an EMPTY throwaway database}"
sqlx migrate run
sqlx migrate run   # second run: nothing pending, must succeed
sqlx migrate info
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -q -f tests/schema_test.sql
