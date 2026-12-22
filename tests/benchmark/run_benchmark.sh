#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$ROOT_DIR"

PG_ADMIN_CONTAINER="${PG_ADMIN_CONTAINER:-openhelm-postgres}"
PG_HOST="${OPENHELM_PG_HOST:-localhost}"
PG_PORT="${OPENHELM_PG_PORT:-5432}"
PG_USER="${OPENHELM_PG_USER:-openhelm}"
PG_PASS="${OPENHELM_PG_PASS:-openhelm_dev_pw}"
DEV_DB="${OPENHELM_DEV_DB:-openhelm}"

EPHEMERAL_DB="openhelm_bench_100k_$$"
BENCH_DB_URL="postgres://${PG_USER}:${PG_PASS}@${PG_HOST}:${PG_PORT}/${EPHEMERAL_DB}"
BENCH_PORT="${OPENHELM_BENCH_PORT:-18100}"
BENCH_BASE_URL="http://127.0.0.1:${BENCH_PORT}"
BENCH_ADMIN_PW="BenchOnlyAdminPass_$(date +%s)_$$"
BENCH_JWT_SECRET="bench-ephemeral-jwt-secret-key-at-least-32-bytes-$$"

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/openhelm-bench-100k.XXXXXX")"
FILES_DIR="${TMP_DIR}/files"
mkdir -p "$FILES_DIR"
SERVER_LOG="${TMP_DIR}/server.log"
REPORT_JSON="${BENCH_REPORT_JSON:-${TMP_DIR}/bench_report.json}"
EXPLAIN_OUT="${BENCH_EXPLAIN_OUT:-${TMP_DIR}/explain_analyze.txt}"
SERVER_PID=""

run_psql() {
  local db="$1"
  local sql="$2"
  if command -v psql >/dev/null 2>&1; then
    psql "postgres://${PG_USER}:${PG_PASS}@${PG_HOST}:${PG_PORT}/${db}" -v ON_ERROR_STOP=1 -Atqc "$sql"
  else
    docker exec -i "$PG_ADMIN_CONTAINER" psql -U "$PG_USER" -d "$db" -v ON_ERROR_STOP=1 -Atqc "$sql"
  fi
}

run_psql_file() {
  local db="$1"
  local file="$2"
  if command -v psql >/dev/null 2>&1; then
    psql "postgres://${PG_USER}:${PG_PASS}@${PG_HOST}:${PG_PORT}/${db}" -v ON_ERROR_STOP=1 -f "$file"
  else
    docker exec -i "$PG_ADMIN_CONTAINER" psql -U "$PG_USER" -d "$db" -v ON_ERROR_STOP=1 < "$file"
  fi
}

capture_dev_snapshot() {
  run_psql "$DEV_DB" "
    SELECT
      (SELECT COUNT(*) FROM organizations) || ',' ||
      (SELECT COUNT(*) FROM users) || ',' ||
      (SELECT COUNT(*) FROM projects) || ',' ||
      (SELECT COUNT(*) FROM work_packages) || ',' ||
      (SELECT COUNT(*) FROM work_package_relations) || ',' ||
      (SELECT COUNT(*) FROM journals) || ',' ||
      (SELECT last_value FROM work_packages_id_seq);
  "
}

cleanup() {
  local exit_code=$?
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  run_psql "postgres" "DROP DATABASE IF EXISTS \"${EPHEMERAL_DB}\" WITH (FORCE);" >/dev/null 2>&1 || true

  if [ -n "${DEV_SNAP_BEFORE:-}" ]; then
    local dev_snap_after
    dev_snap_after="$(capture_dev_snapshot || echo "ERROR")"
    if [ "$DEV_SNAP_BEFORE" != "$dev_snap_after" ]; then
      echo "FAIL: Dev DB '${DEV_DB}' mutated during benchmark! before=${DEV_SNAP_BEFORE} after=${dev_snap_after}" >&2
      exit_code=1
    else
      echo "Dev DB '${DEV_DB}' cleanliness verified: snapshot=${dev_snap_after} (100% unchanged)."
    fi
  fi

  rm -rf "$TMP_DIR"
  exit "$exit_code"
}
trap cleanup EXIT

echo "[1/7] Checking Docker PostgreSQL 17 service & capturing dev DB snapshot..."
docker exec "$PG_ADMIN_CONTAINER" pg_isready -U "$PG_USER" -d "$DEV_DB" >/dev/null
DEV_SNAP_BEFORE="$(capture_dev_snapshot)"
echo "Dev DB pre-run snapshot (orgs,users,projects,wps,rels,journals,wp_seq): ${DEV_SNAP_BEFORE}"

echo "[2/7] Building release binary (cargo build --release --bin openhelm-server)..."
cargo build --release --bin openhelm-server
SERVER_BIN="$ROOT_DIR/target/release/openhelm-server"

echo "[3/7] Creating ephemeral DB '${EPHEMERAL_DB}' and running SQLx migrations..."
run_psql "postgres" "CREATE DATABASE \"${EPHEMERAL_DB}\";" >/dev/null
sqlx migrate run --source "$ROOT_DIR/migrations" --database-url "$BENCH_DB_URL" >/dev/null

echo "[4/7] Seeding 100,000 Work Packages, 25,000 relations, 120,000 journals..."
SEED_T0=$(node -e 'console.log(Date.now())')
run_psql_file "$EPHEMERAL_DB" "$SCRIPT_DIR/seed_100k.sql" >/dev/null
SEED_T1=$(node -e 'console.log(Date.now())')
SEED_SECS=$(node -e "console.log(((Number(process.argv[2]) - Number(process.argv[1])) / 1000).toFixed(2))" "$SEED_T0" "$SEED_T1")
echo "Seeded 100k dataset + VACUUM (ANALYZE) in ${SEED_SECS}s."

ROW_CHECK="$(run_psql "$EPHEMERAL_DB" "SELECT (SELECT COUNT(*) FROM work_packages) || ',' || (SELECT COUNT(*) FROM work_package_relations) || ',' || (SELECT COUNT(*) FROM journals);")"
echo "Ephemeral DB counts (work_packages,relations,journals): ${ROW_CHECK}"

echo "[5/7] Capturing EXPLAIN (ANALYZE, BUFFERS) plan summaries..."
{
  echo "--- PLAN B1: Tree Table initial load (11 projects, hierarchy_path order, limit 51) ---"
  run_psql "$EPHEMERAL_DB" "
    EXPLAIN (ANALYZE, BUFFERS)
    SELECT wp.id, wp.subject
    FROM work_packages wp
    INNER JOIN projects p ON p.org_id = wp.org_id AND p.id = wp.project_id
    INNER JOIN wp_types t ON t.org_id = wp.org_id AND t.id = wp.type_id
    INNER JOIN wp_statuses s ON s.org_id = wp.org_id AND s.id = wp.status_id
    WHERE wp.org_id = 1 AND wp.project_id = ANY(ARRAY[100,101,102,103,104,105,106,107,108,109,110]::bigint[])
    ORDER BY string_to_array(wp.hierarchy_path::text, '.')::bigint[] ASC, wp.id ASC
    LIMIT 51;
  "
  echo "--- PLAN B2: Tree Table keyset cursor (single project_id=101, 40k rows, limit 51) ---"
  run_psql "$EPHEMERAL_DB" "
    EXPLAIN (ANALYZE, BUFFERS)
    SELECT wp.id, wp.subject
    FROM work_packages wp
    WHERE wp.org_id = 1 AND wp.project_id = 101
      AND (string_to_array(wp.hierarchy_path::text, '.')::bigint[], wp.id) > (string_to_array('10.2010', '.')::bigint[], 2010)
    ORDER BY string_to_array(wp.hierarchy_path::text, '.')::bigint[] ASC, wp.id ASC
    LIMIT 51;
  "
  echo "--- PLAN B3a: Saved Query JSONB + status + multi-sort (deferred ID phase) ---"
  run_psql "$EPHEMERAL_DB" "
    EXPLAIN (ANALYZE, BUFFERS)
    SELECT wp.id
    FROM work_packages wp
    INNER JOIN wp_statuses s ON s.org_id = wp.org_id AND s.id = wp.status_id
    WHERE wp.org_id = 1 AND wp.project_id = ANY(ARRAY[100,101,102,103,104,105,106,107,108,109,110]::bigint[])
      AND s.is_closed = FALSE
      AND wp.custom_data @> '{\"cf_component\":\"Gateway\"}'::jsonb
      AND (wp.custom_data ->> 'cf_story_size')::double precision >= 10
    ORDER BY wp.priority_id DESC, wp.due_date ASC, wp.id ASC
    LIMIT 51;
  "
  echo "--- PLAN B4: pg_trgm search ---"
  run_psql "$EPHEMERAL_DB" "
    EXPLAIN (ANALYZE, BUFFERS)
    SELECT wp.id, wp.subject
    FROM work_packages wp
    WHERE wp.org_id = 1 AND wp.project_id = ANY(ARRAY[100,101,102,103,104,105,106,107,108,109,110]::bigint[])
      AND (wp.subject ILIKE '%Gateway%' OR wp.description ILIKE '%Gateway%')
    ORDER BY wp.id DESC
    LIMIT 51;
  "
  echo "--- PLAN B5a: Gantt load + dates_interval (project_id=101, limit 501) ---"
  run_psql "$EPHEMERAL_DB" "
    EXPLAIN (ANALYZE, BUFFERS)
    SELECT wp.id, wp.start_date, wp.due_date
    FROM work_packages wp
    WHERE wp.org_id = 1 AND wp.project_id = 101
      AND (
        (wp.start_date IS NOT NULL AND wp.due_date IS NOT NULL AND daterange(wp.start_date, wp.due_date, '[]') && daterange('2026-06-01', '2026-12-31', '[]'))
        OR (wp.start_date IS NOT NULL AND wp.due_date IS NULL AND wp.start_date BETWEEN '2026-06-01' AND '2026-12-31')
        OR (wp.start_date IS NULL AND wp.due_date IS NOT NULL AND wp.due_date BETWEEN '2026-06-01' AND '2026-12-31')
      )
    ORDER BY string_to_array(wp.hierarchy_path::text, '.')::bigint[] ASC, wp.id ASC
    LIMIT 501;
  "
} > "$EXPLAIN_OUT"
echo "Captured EXPLAIN (ANALYZE, BUFFERS) plans to ${EXPLAIN_OUT}."
if [ -n "${BENCH_KEEP_EXPLAIN:-}" ]; then
  cat "$EXPLAIN_OUT"
fi

echo "[6/7] Starting openhelm-server (--release) on ${BENCH_BASE_URL}..."
DATABASE_URL="$BENCH_DB_URL" \
OPENHELM_LISTEN_ADDR="127.0.0.1:${BENCH_PORT}" \
OPENHELM_BASE_URL="$BENCH_BASE_URL" \
OPENHELM_JWT_SECRET="$BENCH_JWT_SECRET" \
OPENHELM_ADMIN_PASSWORD="$BENCH_ADMIN_PW" \
OPENHELM_FILES_DIR="$FILES_DIR" \
RUST_LOG="warn" \
  "$SERVER_BIN" >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!

for _ in $(seq 1 40); do
  if curl -sf "${BENCH_BASE_URL}/healthz" >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done
curl -sf "${BENCH_BASE_URL}/healthz" | grep -q '"db":"ok"'

echo "[7/7] Running bench.mjs (B1-B6)..."
BENCH_BASE_URL="$BENCH_BASE_URL" \
BENCH_ADMIN_LOGIN="admin" \
BENCH_ADMIN_PASSWORD="$BENCH_ADMIN_PW" \
BENCH_REPORT_JSON="$REPORT_JSON" \
  node "$SCRIPT_DIR/bench.mjs"

if [ -n "${BENCH_KEEP_REPORT:-}" ]; then
  cat "$REPORT_JSON"
fi
