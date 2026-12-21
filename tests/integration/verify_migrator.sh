#!/usr/bin/env bash
set -euo pipefail

export PATH="/usr/local/bin:$HOME/.cargo/bin:$HOME/.docker/bin:/Applications/Docker.app/Contents/Resources/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$ROOT_DIR"

PG_ADMIN_CONTAINER="${PG_ADMIN_CONTAINER:-openhelm-postgres}"
LEGACY_PG_CONTAINER="${LEGACY_PG_CONTAINER:-openhelm-legacy-pg}"
TARGET_HOST="${OPENHELM_PG_HOST:-localhost}"
TARGET_PORT="${OPENHELM_PG_PORT:-5432}"
TARGET_USER="${OPENHELM_PG_USER:-openhelm}"
TARGET_PASS="${OPENHELM_PG_PASS:-openhelm_dev_pw}"
LEGACY_PG_URL="${LEGACY_PG_URL:-postgres://openproject:openproject_dev_pw@localhost:5433/openproject_legacy}"

EPHEMERAL_DB="openhelm_cli_verify_$$"
TARGET_PG_URL="postgres://${TARGET_USER}:${TARGET_PASS}@${TARGET_HOST}:${TARGET_PORT}/${EPHEMERAL_DB}"
TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/openhelm-verify-migrator.XXXXXX")"
TARGET_FILES="${TMP_DIR}/files"
DRY_REPORT="${TMP_DIR}/dry_run.json"
DRY_MISSING_REPORT="${TMP_DIR}/dry_run_missing.json"
LIVE_REPORT="${TMP_DIR}/live.json"
SERVER_LOG="${TMP_DIR}/server.log"
SERVER_PORT="${OPENHELM_VERIFY_PORT:-18099}"
SERVER_PID=""

run_target_psql() {
  local db="$1"
  local sql="$2"
  if command -v psql >/dev/null 2>&1; then
    psql "postgres://${TARGET_USER}:${TARGET_PASS}@${TARGET_HOST}:${TARGET_PORT}/${db}" -v ON_ERROR_STOP=1 -Atqc "$sql"
  else
    docker exec -i "$PG_ADMIN_CONTAINER" psql -U "$TARGET_USER" -d "$db" -v ON_ERROR_STOP=1 -Atqc "$sql"
  fi
}

cleanup() {
  local exit_code=$?
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  run_target_psql "postgres" "DROP DATABASE IF EXISTS \"${EPHEMERAL_DB}\" WITH (FORCE);" >/dev/null 2>&1 || true
  "$ROOT_DIR/fixtures/legacy_openproject/load.sh" >/dev/null 2>&1 || true
  rm -rf "$TMP_DIR"
  exit "$exit_code"
}
trap cleanup EXIT

echo "[1/6] Checking Docker PG17 services..."
docker exec "$PG_ADMIN_CONTAINER" pg_isready -U "$TARGET_USER" -d openhelm >/dev/null
docker exec "$LEGACY_PG_CONTAINER" pg_isready -U openproject -d openproject_legacy >/dev/null

echo "[2/6] Building openhelm-migrate and openhelm-server..."
cargo build --bin openhelm-migrate --bin openhelm-server

MIGRATE_BIN="$ROOT_DIR/target/debug/openhelm-migrate"
SERVER_BIN="$ROOT_DIR/target/debug/openhelm-server"

echo "[3/6] Creating ephemeral PG17 target database '${EPHEMERAL_DB}'..."
run_target_psql "postgres" "CREATE DATABASE \"${EPHEMERAL_DB}\";" >/dev/null
sqlx migrate run --source "$ROOT_DIR/migrations" --database-url "$TARGET_PG_URL" >/dev/null

echo "[4/6] Verifying --dry-run with missing-file fixture..."
"$ROOT_DIR/fixtures/legacy_openproject/load.sh" --with-missing-file >/dev/null
"$MIGRATE_BIN" \
  --source-pg "$LEGACY_PG_URL" \
  --source-files "$ROOT_DIR/fixtures/legacy_openproject/files" \
  --target-pg "$TARGET_PG_URL" \
  --target-files "$TARGET_FILES" \
  --org-id 1 \
  --dry-run \
  --report-json "$DRY_MISSING_REPORT" >/dev/null

WP_COUNT_AFTER_DRY="$(run_target_psql "$EPHEMERAL_DB" "SELECT COUNT(*) FROM work_packages;")"
if [ "$WP_COUNT_AFTER_DRY" != "0" ]; then
  echo "FAIL: --dry-run wrote ${WP_COUNT_AFTER_DRY} rows to work_packages!" >&2
  exit 1
fi

node -e '
const fs = require("fs");
const r = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
if (r.mode !== "dry_run") throw new Error("expected mode=dry_run");
if (r.status !== "dry_run_warnings") throw new Error("expected dry_run_warnings, got " + r.status);
if (r.attachments_audit.missing_on_disk !== 1) throw new Error("expected 1 missing file");
if (r.attachments_audit.missing_files[0].id !== 99) throw new Error("expected missing attachment id=99");
const oos = Object.fromEntries(r.out_of_scope_skipped_tables.map(x => [x.table, x.row_count]));
if (oos.meetings !== 2 || oos.news !== 2 || oos.documents !== 2 || oos.budgets !== 1) {
  throw new Error("unexpected OOS counts: " + JSON.stringify(oos));
}
' "$DRY_MISSING_REPORT"

echo "[5/6] Reloading clean fixture and running live openhelm-migrate..."
"$ROOT_DIR/fixtures/legacy_openproject/load.sh" >/dev/null
"$MIGRATE_BIN" \
  --source-pg "$LEGACY_PG_URL" \
  --source-files "$ROOT_DIR/fixtures/legacy_openproject/files" \
  --target-pg "$TARGET_PG_URL" \
  --target-files "$TARGET_FILES" \
  --org-id 1 \
  --dry-run \
  --report-json "$DRY_REPORT" >/dev/null

"$MIGRATE_BIN" \
  --source-pg "$LEGACY_PG_URL" \
  --source-files "$ROOT_DIR/fixtures/legacy_openproject/files" \
  --target-pg "$TARGET_PG_URL" \
  --target-files "$TARGET_FILES" \
  --org-id 1 \
  --report-json "$LIVE_REPORT" >/dev/null

echo "[6/6] Starting openhelm-server on 127.0.0.1:${SERVER_PORT} and verifying HTTP + SHA-256 parity..."
DATABASE_URL="$TARGET_PG_URL" \
OPENHELM_LISTEN_ADDR="127.0.0.1:${SERVER_PORT}" \
OPENHELM_BASE_URL="http://127.0.0.1:${SERVER_PORT}" \
OPENHELM_FILES_DIR="$TARGET_FILES" \
OPENHELM_JWT_SECRET="verify_migrator_ephemeral_jwt_secret_at_least_32_bytes" \
  "$SERVER_BIN" >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!

for _ in $(seq 1 40); do
  if curl -sf "http://127.0.0.1:${SERVER_PORT}/healthz" >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done
curl -sf "http://127.0.0.1:${SERVER_PORT}/healthz" | grep -q '"status":"ok"'

BASE_URL="http://127.0.0.1:${SERVER_PORT}" \
SOURCE_FILES="$ROOT_DIR/fixtures/legacy_openproject/files" \
DRY_REPORT="$DRY_REPORT" \
LIVE_REPORT="$LIVE_REPORT" \
node -e '
const fs = require("fs");
const crypto = require("crypto");
const path = require("path");

async function main() {
  const base = process.env.BASE_URL;
  const srcFiles = process.env.SOURCE_FILES;
  const dryReport = JSON.parse(fs.readFileSync(process.env.DRY_REPORT, "utf8"));
  const report = JSON.parse(fs.readFileSync(process.env.LIVE_REPORT, "utf8"));
  if (dryReport.mode !== "dry_run" || dryReport.tables?.boards?.migrated_count !== 2 || dryReport.tables?.sprints?.migrated_count !== 3) {
    throw new Error("unexpected dry-run v2 counts: " + JSON.stringify(dryReport.tables));
  }
  if (report.status !== "live_ok") throw new Error("expected live_ok, got " + report.status);
  if (report.tables?.working_days?.migrated_count !== 1 || report.tables?.non_working_days?.migrated_count !== 2 || report.tables?.boards?.migrated_count !== 2 || report.tables?.board_cards?.migrated_count !== 5) {
    throw new Error("unexpected live v2 counts: " + JSON.stringify(report.tables));
  }

  // 1. Login with migrated legacy bcrypt user
  const loginRes = await fetch(`${base}/api/v1/auth/login`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ login: "legacy_alice", password: "LegacyPass123!" }),
  });
  if (loginRes.status !== 200) throw new Error("legacy_alice login failed: " + loginRes.status);
  const loginJson = await loginRes.json();
  const tok = loginJson.access_token;

  // 2. Verify #1234 preserved
  const wpRes = await fetch(`${base}/api/v1/work-packages/1234`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (wpRes.status !== 200) throw new Error("GET #1234 failed: " + wpRes.status);
  const wp1234 = await wpRes.json();
  if (wp1234.id !== 1234 || wp1234.hierarchy_path !== "101.102.1234") {
    throw new Error("unexpected #1234 payload: " + JSON.stringify(wp1234));
  }

  // 3. Create new WP -> must receive #1251 (MAX(id)+1)
  const createRes = await fetch(`${base}/api/v1/work-packages`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${tok}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({
      project_id: wp1234.project_id,
      type_id: wp1234.type_id,
      subject: "Shell verify sequence #1251",
    }),
  });
  if (createRes.status !== 201) {
    throw new Error("POST WP failed: " + createRes.status + " " + await createRes.text());
  }
  const created = await createRes.json();
  if (created.id !== 1251) throw new Error("expected id=1251, got " + created.id);

  // 4. Verify attachment SHA-256 download parity on #1234
  const attsRes = await fetch(`${base}/api/v1/work-packages/1234/attachments`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  const atts = await attsRes.json();
  if (atts.length !== 1) throw new Error("expected 1 attachment on #1234");
  const dlRes = await fetch(`${base}/api/v1/attachments/${atts[0].id}/download`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (dlRes.status !== 200) throw new Error("download failed: " + dlRes.status);
  const dlBuf = Buffer.from(await dlRes.arrayBuffer());
  const srcBuf = fs.readFileSync(path.join(srcFiles, "attachment/file/2/release-checklist.md"));
  const dlSha = crypto.createHash("sha256").update(dlBuf).digest("hex");
  const srcSha = crypto.createHash("sha256").update(srcBuf).digest("hex");
  if (dlSha !== srcSha || !dlBuf.equals(srcBuf)) {
    throw new Error(`SHA-256 mismatch: ${dlSha} != ${srcSha}`);
  }

  // 5. Verify M3.2 migrated Working Days, Multi-Active Sprints, Burndown, and Kanban Boards
  const wdRes = await fetch(`${base}/api/v1/working-days?from=2026-01-01&to=2026-12-31`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (wdRes.status !== 200) throw new Error("GET working-days failed: " + wdRes.status);
  const wdJson = await wdRes.json();
  if (JSON.stringify(wdJson.working_days) !== "[1,2,3,4,6]" || wdJson.non_working_days.length !== 2) {
    throw new Error("unexpected migrated working calendar: " + JSON.stringify(wdJson));
  }

  const sprintsRes = await fetch(`${base}/api/v1/projects/${wp1234.project_id}/sprints`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (sprintsRes.status !== 200) throw new Error("GET sprints failed: " + sprintsRes.status);
  const sprints = await sprintsRes.json();
  if (sprints.length !== 3 || sprints.filter((s) => s.status === "active").length !== 2) {
    throw new Error("expected 3 sprints with 2 active, got " + JSON.stringify(sprints));
  }
  const alphaSprint = sprints.find((s) => s.name === "Legacy Sprint Alpha");
  if (!alphaSprint) throw new Error("missing Legacy Sprint Alpha");
  const bdRes = await fetch(`${base}/api/v1/sprints/${alphaSprint.id}/burndown`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (bdRes.status !== 200) throw new Error("GET burndown failed: " + bdRes.status);
  const bd = await bdRes.json();
  if (!Array.isArray(bd.remaining) || bd.remaining.length === 0 || !Array.isArray(bd.guideline) || bd.guideline.length === 0) {
    throw new Error("unexpected burndown payload: " + JSON.stringify(bd));
  }

  const boardsRes = await fetch(`${base}/api/v1/projects/${wp1234.project_id}/boards`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (boardsRes.status !== 200) throw new Error("GET boards failed: " + boardsRes.status);
  const boards = await boardsRes.json();
  if (boards.length !== 2) throw new Error("expected 2 migrated boards, got " + JSON.stringify(boards));
  const statusBoard = boards.find((b) => b.board_mode === "status");
  if (!statusBoard) throw new Error("missing migrated status board");
  const bDetailRes = await fetch(`${base}/api/v1/boards/${statusBoard.id}`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (bDetailRes.status !== 200) throw new Error("GET board detail failed: " + bDetailRes.status);
  const bDetail = await bDetailRes.json();
  const cardCount = (bDetail.columns || []).reduce((acc, c) => acc + (c.cards || []).length, 0);
  if (cardCount !== 4) throw new Error("expected 4 cards on status board (3 migrated + #1251), got " + cardCount);

  // 6. Verify M4.2 v3 Wiki, Time & Costs, Dashboards & v3 sequences
  if ((report.deferred_v2_v3_tables || []).length !== 0) {
    throw new Error("expected zero deferred_v2_v3_tables, got " + JSON.stringify(report.deferred_v2_v3_tables));
  }
  if (report.tables?.wikis?.migrated_count !== 1 || report.tables?.wiki_pages?.migrated_count !== 2 || report.tables?.time_entries?.migrated_count !== 2 || report.tables?.cost_entries?.migrated_count !== 2 || report.tables?.grids?.migrated_count !== 2) {
    throw new Error("unexpected live v3 counts: " + JSON.stringify(report.tables));
  }

  const wikiPagesRes = await fetch(`${base}/api/v1/projects/${wp1234.project_id}/wiki/pages`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (wikiPagesRes.status !== 200) throw new Error("GET wiki pages failed: " + wikiPagesRes.status);
  const wikiPages = await wikiPagesRes.json();
  if (wikiPages.length !== 2) throw new Error("expected 2 wiki pages, got " + wikiPages.length);
  const archPage = wikiPages.find((p) => p.slug === "architecture-guide");
  if (!archPage) throw new Error("missing architecture-guide wiki page");

  const redirRes = await fetch(`${base}/api/v1/projects/${wp1234.project_id}/wiki/pages/old-arch`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (redirRes.status !== 200) throw new Error("GET wiki redirect failed: " + redirRes.status);
  const redirJson = await redirRes.json();
  if (redirJson.slug !== "architecture-guide" || redirJson.redirected_from !== "old-arch") throw new Error("redirect mismatch: " + JSON.stringify(redirJson));

  const wikiAttsRes = await fetch(`${base}/api/v1/wiki-pages/${archPage.id}/attachments`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  const wikiAtts = await wikiAttsRes.json();
  if (wikiAtts.length !== 1) throw new Error("expected 1 wiki attachment");
  const wDlRes = await fetch(`${base}/api/v1/attachments/${wikiAtts[0].id}/download`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (wDlRes.status !== 200) throw new Error("wiki attachment download failed: " + wDlRes.status);
  const wDlBuf = Buffer.from(await wDlRes.arrayBuffer());
  const wSrcBuf = fs.readFileSync(path.join(srcFiles, "attachment/file/6/wiki-diagram.txt"));
  const wDlSha = crypto.createHash("sha256").update(wDlBuf).digest("hex");
  const wSrcSha = crypto.createHash("sha256").update(wSrcBuf).digest("hex");
  if (wDlSha !== wSrcSha || !wDlBuf.equals(wSrcBuf)) {
    throw new Error(`Wiki SHA-256 mismatch: ${wDlSha} != ${wSrcSha}`);
  }

  const tcRepRes = await fetch(`${base}/api/v1/reports/time-costs?project_id=${wp1234.project_id}`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (tcRepRes.status !== 200) throw new Error("GET time-costs report failed: " + tcRepRes.status);
  const tcRep = await tcRepRes.json();
  if (tcRep.entries.length !== 4 || tcRep.totals.total_cost !== 894) {
    throw new Error("unexpected time-costs report: " + JSON.stringify(tcRep));
  }

  const mpRes = await fetch(`${base}/api/v1/dashboards/my-page`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (mpRes.status !== 200) throw new Error("GET my-page failed: " + mpRes.status);
  const mp = await mpRes.json();
  if (mp.widgets.length !== 2) throw new Error("expected 2 my-page widgets, got " + JSON.stringify(mp));

  const ovRes = await fetch(`${base}/api/v1/projects/${wp1234.project_id}/overview`, {
    headers: { authorization: `Bearer ${tok}` },
  });
  if (ovRes.status !== 200) throw new Error("GET overview failed: " + ovRes.status);
  const ov = await ovRes.json();
  if (ov.widgets.length !== 2) throw new Error("expected 2 overview widgets, got " + JSON.stringify(ov));

  const createWikiRes = await fetch(`${base}/api/v1/projects/${wp1234.project_id}/wiki/pages`, {
    method: "POST",
    headers: { authorization: `Bearer ${tok}`, "content-type": "application/json" },
    body: JSON.stringify({ title: "Verify Migrator v3 Page", text: "Post-migration wiki check" }),
  });
  if (createWikiRes.status !== 201) {
    throw new Error("POST wiki page failed: " + createWikiRes.status + " " + await createWikiRes.text());
  }

  console.log("Migrator CLI v3 + Live HTTP + SHA-256 parity verified (next WP id=#" + created.id + ", wp_sha256=" + dlSha + ", wiki_sha256=" + wDlSha + ", boards=" + boards.length + ", sprints=" + sprints.length + ", tc_total=" + tcRep.totals.total_cost + ").");
}
main().catch((e) => { console.error(e); process.exit(1); });
'
