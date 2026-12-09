#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LEGACY_PG_URL="${LEGACY_PG_URL:-postgres://openproject:openproject_dev_pw@localhost:5433/openproject_legacy}"
LEGACY_CONTAINER="${LEGACY_CONTAINER:-openhelm-legacy-pg}"
WITH_MISSING_FILE=false

for arg in "$@"; do
  case "$arg" in
    --with-missing-file)
      WITH_MISSING_FILE=true
      ;;
    --reset)
      # Default behavior already resets schema public cleanly
      ;;
    *)
      echo "Unknown option: $arg" >&2
      echo "Usage: $0 [--with-missing-file] [--reset]" >&2
      exit 1
      ;;
  esac
done

run_sql() {
  local sql_file="$1"
  if command -v psql >/dev/null 2>&1; then
    psql "$LEGACY_PG_URL" -v ON_ERROR_STOP=1 -f "$sql_file" >/dev/null
  else
    docker exec -i "$LEGACY_CONTAINER" psql -U openproject -d openproject_legacy -v ON_ERROR_STOP=1 >/dev/null < "$sql_file"
  fi
}

run_sql_cmd() {
  local sql="$1"
  if command -v psql >/dev/null 2>&1; then
    psql "$LEGACY_PG_URL" -v ON_ERROR_STOP=1 -c "$sql"
  else
    docker exec -i "$LEGACY_CONTAINER" psql -U openproject -d openproject_legacy -v ON_ERROR_STOP=1 -c "$sql"
  fi
}

echo "Resetting legacy-pg schema..."
run_sql_cmd "DROP SCHEMA IF EXISTS public CASCADE; CREATE SCHEMA public;" >/dev/null

echo "Applying legacy schema.sql..."
run_sql "$SCRIPT_DIR/schema.sql"

echo "Applying legacy seed.sql..."
run_sql "$SCRIPT_DIR/seed.sql"

if [ "$WITH_MISSING_FILE" = true ]; then
  echo "Applying seed_missing_file.sql (adds attachment id=99 with missing disk file)..."
  run_sql "$SCRIPT_DIR/seed_missing_file.sql"
fi

echo "Legacy fixture loaded successfully:"
run_sql_cmd "SELECT (SELECT COUNT(*) FROM users) AS users, (SELECT COUNT(*) FROM projects) AS projects, (SELECT COUNT(*) FROM work_packages) AS work_packages, (SELECT MAX(id) FROM work_packages) AS max_wp_id, (SELECT COUNT(*) FROM relations) AS relations, (SELECT COUNT(*) FROM journals) AS journals, (SELECT COUNT(*) FROM attachments) AS attachments, (SELECT COUNT(*) FROM meetings) AS oos_meetings;"
