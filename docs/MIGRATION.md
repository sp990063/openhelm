# Legacy Migration Runbook (`openhelm-migrate`)

**Languages:** English | [繁體中文（香港）](./zh-HK/MIGRATION.md) | [简体中文](./zh-CN/MIGRATION.md)

> New to OpenHelm? The illustrated [User Guide](./user-guide/USER_GUIDE.md) covers the UI; this runbook covers the migration CLI.

`openhelm-migrate` is a standalone, clean-room Rust CLI that connects directly to a legacy PostgreSQL database and `files/` attachment directory and migrates in-scope data into OpenHelm PostgreSQL 17+ and `OPENHELM_FILES_DIR` with zero Rails runtime dependency.

---

## 1. Migration Guarantees

- **100% Work Package `#id` Preservation**: Preserves legacy `work_packages.id` values and calibrates PostgreSQL `id` sequences (`setval`) across all 46 migrated tables.
- **`bcrypt` Password Compatibility**: Preserves legacy `$2a$/$2b$` `bcrypt` hashes (`user_credentials.algorithm = 'bcrypt'`) so users log in with their existing passwords immediately. New/updated passwords in OpenHelm use `Argon2id`.
- **Hierarchical `ltree` & `JSONB` Conversion**: Reconstructs topological `projects.path` and `work_packages.hierarchy_path` `ltree` paths and aggregates `custom_values` into `JSONB` `custom_data`.
- **Full Core, Agile, Wiki & Time/Costs Fidelity**: Migrates Organizations/Users/Auth Providers/External Identities, Groups, Roles & Permissions, Projects & Memberships, Types/Statuses/Priorities/Workflows/Enumerations/Categories/Versions, Work Packages, all 8 Relation types (including canonical reversal of `blocked`/`duplicated`/`required`), Journals (including `restricted` Internal Comments converted from HTML/Textile to GFM Markdown and `tstzrange` validity periods), Watchers, Saved Queries, Working Days / Non-Working Days, Agile Boards & Grid Widgets, Sprints & Backlogs, Wiki Pages + Revisions + Redirects, and Time Entries / Cost Types / Cost Entries / Hourly Rates.
- **SHA-256 Attachment Verification**: Streams attachments in 64 KiB chunks, syncs to disk, re-reads to verify byte length and SHA-256 digest, and atomically renames into OpenHelm storage.
- **Explicit Out-of-Scope Skip Reporting**: Explicitly excludes and logs row counts for out-of-scope modules (`Meetings`, `News`, `Forums`, `Documents`, `Budgets`, `External Cloud Storages`, `Repositories/SCM`, `BIM`, `GitHub/GitLab PR`, `Jira Import`).

---

## 2. Prerequisites

1. **Consistent Source Snapshot**: Put the legacy instance into maintenance/read-only mode, or restore a consistent `pg_dump` snapshot + `rsync` copy of `files/` onto a staging host.
2. **Clean Target Database**: Create an empty target PostgreSQL 17+ database (e.g., `CREATE DATABASE openhelm;`). `openhelm-migrate` automatically runs OpenHelm's embedded SQLx migrations against `--target-pg` before live ingestion and aborts cleanly if conflicting `work_packages.id` values already exist.
3. **Target Attachment Directory**: Ensure `--target-files` points to a writable directory (same path you will pass as `OPENHELM_FILES_DIR` to `openhelm-server`).
4. **Build `openhelm-migrate`**:
   ```bash
   cargo build --release --bin openhelm-migrate
   ```

---

## 3. CLI Reference

```text
openhelm-migrate [OPTIONS] --source-pg <SOURCE_PG> --source-files <SOURCE_FILES> --target-pg <TARGET_PG> --target-files <TARGET_FILES>
```

| Flag | Environment Variable | Default | Description |
|---|---|---|---|
| `--source-pg <SOURCE_PG>` | `OPENHELM_MIGRATE_SOURCE_PG` | *(required)* | Source legacy PostgreSQL connection URL. |
| `--source-files <SOURCE_FILES>` | `OPENHELM_MIGRATE_SOURCE_FILES` | *(required)* | Source legacy `files/` attachment directory. |
| `--target-pg <TARGET_PG>` | `OPENHELM_MIGRATE_TARGET_PG` | *(required)* | Target OpenHelm PostgreSQL 17+ connection URL. |
| `--target-files <TARGET_FILES>` | `OPENHELM_MIGRATE_TARGET_FILES` | *(required)* | Target OpenHelm attachment directory (`OPENHELM_FILES_DIR`). |
| `--org-id <ORG_ID>` | — | `1` | Target OpenHelm organization ID. |
| `--dry-run` | — | `false` | Read-only preflight inspection: probes source schema, attachment files, and skipped tables without writing anything. |
| `--allow-size-mismatch` | — | `false` | Allow live migration to proceed when attachment file byte sizes differ from legacy `attachments.filesize` metadata (default aborts on mismatch). |
| `--report-json <REPORT_JSON>` | — | *(optional)* | Writes a structured JSON `MigrationReport` to the specified file path. |

---

## 4. Step 1: Preflight Check (`--dry-run`)

Always run `--dry-run` first. It opens a `SET TRANSACTION READ ONLY` transaction on `--source-pg`, inspects `information_schema` for schema drift, audits every attachment file on `--source-files`, counts all in-scope and out-of-scope tables, and writes zero rows or files.

```bash
./target/release/openhelm-migrate \
  --source-pg "postgres://legacy_ro:<CHANGE_ME_SOURCE_PW>@legacy-pg:5432/legacy_pm" \
  --source-files "/mnt/legacy-pm/files" \
  --target-pg "postgres://openhelm:<CHANGE_ME_TARGET_PW>@openhelm-pg:5432/openhelm" \
  --target-files "/var/lib/openhelm/files" \
  --org-id 1 \
  --dry-run \
  --report-json ./migration-dry-run.json
```

Inspect `migration-dry-run.json`:
- **`status`**: `"dry_run_ok"` when all attachment files are present with matching byte sizes, or `"dry_run_warnings"` if any attachment file is missing on disk (`missing_on_disk > 0`) or has a byte-size mismatch against legacy `attachments.filesize` (`size_mismatches > 0`).
- **`schema_drift`**: Reports detected legacy schema variants (`workflow_layout`, `status_layout`, `auth_link_layout`, `custom_field_layout`, `custom_action_layout`).
- **`tables`**: Per-table `source_count`, `migrated_count` (projected), and `skipped_count`.
- **`out_of_scope_skipped_tables`** & **`polymorphic_skipped`**: Exact counts of excluded out-of-scope tables, modules, permissions, and dashboard widgets.
- **`attachments_audit`**: `checked`, `missing_on_disk`, `size_mismatches`, and `missing_files` (ID, filename, candidate paths checked).
- **`warnings`**: Notes non-migratable records such as legacy Rails `tokens` (HMAC-peppered API/RSS tokens cannot be decrypted and must be re-issued as `oh_pat_` tokens in OpenHelm).

---

## 5. Step 2: Attachment Pre-Check & Missing-File Remediation

For each legacy `attachments` row, `openhelm-migrate` checks `--source-files` in the following order:
1. `<source_files>/attachment/file/<id>/<file>`
2. `<source_files>/attachment/file/<id>/<disk_filename>`
3. `<source_files>/<disk_filename>`
4. `<source_files>/attachment/file/<id>/<filename>`

> **Important Safeguard:** During a live run, if `attachments_audit.missing_on_disk > 0`—or if `attachments_audit.size_mismatches > 0` without `--allow-size-mismatch`—**`openhelm-migrate` aborts, rolls back the entire target database transaction, and deletes any temporary/copied files** rather than silently dropping or ignoring corrupt attachments.

If `--dry-run` reports `missing_on_disk > 0` or `size_mismatches > 0`:
1. Inspect `attachments_audit.missing_files` and `warnings` in `migration-dry-run.json`.
2. Restore missing/untruncated files from your legacy storage backup into `--source-files`, **or** remove truly orphaned `attachments` rows in a staging copy of the legacy database before cutover. (If a legacy `attachments.filesize` mismatch is known-benign and you intentionally want to keep the on-disk file, pass `--allow-size-mismatch` on the live run.)
3. Re-run `--dry-run` until `"status": "dry_run_ok"` (`missing_on_disk == 0` and `size_mismatches == 0`), or confirm the mismatches are expected before using `--allow-size-mismatch`.

---

## 6. Step 3: Live Migration Execution

```bash
./target/release/openhelm-migrate \
  --source-pg "postgres://legacy_ro:<CHANGE_ME_SOURCE_PW>@legacy-pg:5432/legacy_pm" \
  --source-files "/mnt/legacy-pm/files" \
  --target-pg "postgres://openhelm:<CHANGE_ME_TARGET_PW>@openhelm-pg:5432/openhelm" \
  --target-files "/var/lib/openhelm/files" \
  --org-id 1 \
  --report-json ./migration-live.json
```

### Live Pipeline Internals
1. Runs `openhelm_db::run_migrations` on `--target-pg` so the target schema is at the latest version.
2. Reads `--source-pg` under `SET TRANSACTION READ ONLY`.
3. Ingests rows into `--target-pg` inside a **single transaction** using PostgreSQL `UNNEST` batches (`BATCH_SIZE = 2000`), preserving target `admin` credentials via `ON CONFLICT (org_id, user_id) DO NOTHING`.
4. Streams each attachment in 64 KiB chunks to `<target_files>/<org_id>/<wp|wiki>/<container_id>/.tmp_<att_id>_<safe_name>`, calls `sync_data()`, re-reads the written file to verify byte length and SHA-256 digest, aborts if `size_mismatches > 0` (unless `--allow-size-mismatch` is set), and atomically renames to `<att_id>_<safe_name>`.
5. Calibrates `id` sequences across all 46 migrated tables (`setval`) before committing.
6. On any failure, rolls back the database transaction and removes all newly written files in `--target-files`.

---

## 7. Explicitly Skipped Out-of-Scope Modules & Tables

OpenHelm intentionally excludes the following legacy modules. Rows in these tables (as well as corresponding `enabled_modules`, `role_permissions`, `journals` / `attachments` polymorphic links, and `grid_widgets`) are never migrated and are itemized in `out_of_scope_skipped_tables` / `polymorphic_skipped`:

| Excluded Module | Legacy Tables Skipped |
|---|---|
| **Meetings** | `meetings`, `recurring_meetings`, `scheduled_meetings`, `recurring_meeting_interim_responses`, `recurring_meeting_historic_schedules`, `meeting_sections`, `meeting_agenda_items`, `meeting_contents`, `meeting_outcomes`, `meeting_participants`, `meeting_journals`, `meeting_agenda_item_journals`, `meeting_content_journals`, `meeting_participant_journals`, `meeting_section_journals`, `meeting_outcome_journals` |
| **News** | `news`, `news_journals`, `comments` *(News comments)* |
| **Forums** | `forums`, `messages`, `message_journals`, `message_work_packages` |
| **Documents** | `documents`, `document_journals` *(Use OpenHelm Wiki instead)* |
| **Budgets** | `budgets`, `cost_objects`, `budget_journals`, `labor_budget_items`, `material_budget_items` *(Note: Time & Costs `time_entries`, `cost_entries`, `cost_types`, `hourly_rates` ARE migrated)* |
| **External Cloud Storages** | `storages`, `project_storages`, `file_links`, `last_project_folders`, `storages_file_links_journals` |
| **SVN / Bare Git Repositories** | `repositories`, `changesets`, `changesets_work_packages`, `changeset_journals`, `changes` |
| **BIM** | `ifc_models`, `bcf_issues`, `bcf_viewpoints`, `bcf_comments` |
| **GitHub / GitLab PR Integration** | `github_pull_requests`, `github_pull_requests_work_packages`, `github_check_runs`, `github_users`, `deploy_targets`, `deploy_status_checks`, `gitlab_issues`, `gitlab_issues_work_packages`, `gitlab_merge_requests`, `gitlab_merge_requests_work_packages`, `gitlab_pipelines`, `gitlab_users` |
| **Jira Import** | `jira_boards`, `jira_sprints`, `jira_imports`, `jira_statuses`, `jira_issues` |

---

## 8. Step 4: Post-Migration Verification & Cutover Checklist

1. **Inspect `migration-live.json`**:
   - `"status": "live_ok"`
   - `attachments_audit.missing_on_disk == 0` and `attachments_audit.size_mismatches == 0` (or mismatches explicitly reviewed and accepted via `--allow-size-mismatch`)
   - Every in-scope table satisfies `migrated_count + skipped_count == source_count`
   - `sequences_calibrated` lists all 46 calibrated tables
2. **Start `openhelm-server`** pointing at `--target-pg` (`DATABASE_URL`) and `--target-files` (`OPENHELM_FILES_DIR`).
3. **Smoke-test the live deployment**:
   - `GET /healthz` returns `200 OK {"status":"ok","db":"ok"}`.
   - Log in with a migrated user's existing legacy password (`bcrypt`).
   - Open a migrated `#id` work package and verify its subject, custom fields, relations, journals/internal comments, and attachment download (SHA-256 intact).
   - Verify Gantt, Boards, Sprints/Backlogs, Wiki revisions, and Time & Costs reports.
   - Create a new work package to confirm `work_packages_id_seq` advances cleanly past `MAX(id)`.
4. **Configure OpenHelm-Only Governance Features**:
   - Populate `org_memberships` (`supervisor_user_id`, department tags) via `/admin/org-memberships` or CSV import.
   - Configure `approval_delegations`, `workflow_approval_gates` (Status Gate rules), and `custom_actions`.
   - Instruct users who relied on legacy Rails API/RSS tokens to generate new `oh_pat_` Personal Access Tokens under `/my/account`.
