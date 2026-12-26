# 舊版遷移執行手冊（`openhelm-migrate`）

> 英文原文：[MIGRATION.md](../MIGRATION.md) ・ 簡體中文版：[docs/zh-CN/MIGRATION.md](../zh-CN/MIGRATION.md)

**語言：** [English](../MIGRATION.md) | [繁體中文（香港）](./MIGRATION.md) | [简体中文](../zh-CN/MIGRATION.md)

`openhelm-migrate` 是一個獨立、clean-room 的 Rust CLI，直接連接舊版 PostgreSQL 資料庫與 `files/` 附件目錄，將範圍內的資料遷移至 OpenHelm PostgreSQL 17+ 與 `OPENHELM_FILES_DIR`，完全不依賴 Rails 執行環境。

---

## 1. 遷移保證

- **100% 保留工作項目 `#id`**：保留舊版 `work_packages.id` 的值，並校正全部 46 張已遷移資料表的 PostgreSQL `id` sequence（`setval`）。
- **`bcrypt` 密碼相容性**：保留舊版 `$2a$/$2b$` `bcrypt` 雜湊（`user_credentials.algorithm = 'bcrypt'`），讓使用者可立即以現有密碼登入。OpenHelm 內新增／更新的密碼則使用 `Argon2id`。
- **層級 `ltree` 與 `JSONB` 轉換**：重建拓撲式的 `projects.path` 與 `work_packages.hierarchy_path` `ltree` 路徑，並將 `custom_values` 彙整為 `JSONB` 的 `custom_data`。
- **核心、敏捷、Wiki 與工時／成本的完整保真度**：遷移組織／使用者／認證提供者／外部身份、群組、角色與權限、專案與成員、類型／狀態／優先次序／工作流程／列舉／分類／版本、工作項目、全部 8 種關聯類型（包括 `blocked`/`duplicated`/`required` 的標準化反轉）、Journals（包括由 HTML/Textile 轉換為 GFM Markdown 的 `restricted` 內部留言，以及 `tstzrange` 有效期）、關注者、已儲存查詢、工作日／非工作日、敏捷看板與 Grid Widgets、Sprints 與待辦清單、Wiki 頁面 + 修訂 + 轉址，以及工時記錄／成本類型／成本記錄／時薪。
- **SHA-256 附件驗證**：以 64 KiB 分塊串流附件、同步寫入磁碟、重新讀取以驗證位元組長度與 SHA-256 摘要，再以原子重新命名方式寫入 OpenHelm 儲存空間。
- **明確的範圍外略過報告**：明確排除範圍外模組並記錄其資料列數（`Meetings`、`News`、`Forums`、`Documents`、`Budgets`、`External Cloud Storages`、`Repositories/SCM`、`BIM`、`GitHub/GitLab PR`、`Jira Import`）。

---

## 2. 前置需求

1. **一致的來源快照**：將舊版站台切換為維護／唯讀模式，或還原一致的 `pg_dump` 快照，並以 `rsync` 將 `files/` 複製到暫存主機。
2. **乾淨的目標資料庫**：建立一個空的目標 PostgreSQL 17+ 資料庫（例如 `CREATE DATABASE openhelm;`）。`openhelm-migrate` 會在實際匯入前，自動對 `--target-pg` 執行 OpenHelm 內嵌的 SQLx 遷移；若已存在衝突的 `work_packages.id` 值，會乾淨地中止。
3. **目標附件目錄**：確保 `--target-files` 指向可寫入的目錄（即你稍後要傳給 `openhelm-server` 作為 `OPENHELM_FILES_DIR` 的同一路徑）。
4. **建置 `openhelm-migrate`**：
   ```bash
   cargo build --release --bin openhelm-migrate
   ```

---

## 3. CLI 參考

```text
openhelm-migrate [OPTIONS] --source-pg <SOURCE_PG> --source-files <SOURCE_FILES> --target-pg <TARGET_PG> --target-files <TARGET_FILES>
```

| 旗標 | 環境變數 | 預設值 | 說明 |
|---|---|---|---|
| `--source-pg <SOURCE_PG>` | `OPENHELM_MIGRATE_SOURCE_PG` | *（必填）* | 來源舊版 PostgreSQL 連線 URL。 |
| `--source-files <SOURCE_FILES>` | `OPENHELM_MIGRATE_SOURCE_FILES` | *（必填）* | 來源舊版 `files/` 附件目錄。 |
| `--target-pg <TARGET_PG>` | `OPENHELM_MIGRATE_TARGET_PG` | *（必填）* | 目標 OpenHelm PostgreSQL 17+ 連線 URL。 |
| `--target-files <TARGET_FILES>` | `OPENHELM_MIGRATE_TARGET_FILES` | *（必填）* | 目標 OpenHelm 附件目錄（`OPENHELM_FILES_DIR`）。 |
| `--org-id <ORG_ID>` | — | `1` | 目標 OpenHelm 組織 ID。 |
| `--dry-run` | — | `false` | 唯讀的預檢：探測來源 schema、附件檔案與略過的資料表，不寫入任何內容。 |
| `--allow-size-mismatch` | — | `false` | 當附件檔案的位元組大小與舊版 `attachments.filesize` 中繼資料不符時，仍允許繼續執行正式遷移（預設遇到不符即中止）。 |
| `--report-json <REPORT_JSON>` | — | *（選用）* | 將結構化的 JSON `MigrationReport` 寫入指定的檔案路徑。 |

---

## 4. 步驟 1：預檢（`--dry-run`）

請務必先執行 `--dry-run`。它會在 `--source-pg` 上開啟 `SET TRANSACTION READ ONLY` 交易、檢查 `information_schema` 是否有 schema 漂移、稽核 `--source-files` 上的每個附件檔案、統計所有範圍內與範圍外的資料表，且不會寫入任何資料列或檔案。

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

檢查 `migration-dry-run.json`：
- **`status`**：當所有附件檔案都存在且位元組大小相符時為 `"dry_run_ok"`；若有附件檔案在磁碟上遺失（`missing_on_disk > 0`）或與舊版 `attachments.filesize` 存在位元組大小不符（`size_mismatches > 0`），則為 `"dry_run_warnings"`。
- **`schema_drift`**：回報偵測到的舊版 schema 變體（`workflow_layout`、`status_layout`、`auth_link_layout`、`custom_field_layout`、`custom_action_layout`）。
- **`tables`**：各資料表的 `source_count`、`migrated_count`（預估值）與 `skipped_count`。
- **`out_of_scope_skipped_tables`** 與 **`polymorphic_skipped`**：被排除的範圍外資料表、模組、權限與儀表板 widget 的確切數量。
- **`attachments_audit`**：`checked`、`missing_on_disk`、`size_mismatches` 與 `missing_files`（ID、檔名、已檢查的候選路徑）。
- **`warnings`**：記錄無法遷移的項目，例如舊版 Rails `tokens`（HMAC-peppered 的 API/RSS token 無法解密，必須在 OpenHelm 重新簽發為 `oh_pat_` token）。

---

## 5. 步驟 2：附件預檢與遺失檔案補救

對於每一列舊版 `attachments`，`openhelm-migrate` 會依下列順序檢查 `--source-files`：
1. `<source_files>/attachment/file/<id>/<file>`
2. `<source_files>/attachment/file/<id>/<disk_filename>`
3. `<source_files>/<disk_filename>`
4. `<source_files>/attachment/file/<id>/<filename>`

> **重要保護機制：** 正式執行期間，若 `attachments_audit.missing_on_disk > 0` — 或在未加 `--allow-size-mismatch` 的情況下 `attachments_audit.size_mismatches > 0` — **`openhelm-migrate` 會中止、回復整個目標資料庫交易，並刪除所有暫存／已複製的檔案**，而不是靜默地丟棄或忽略損毀的附件。

若 `--dry-run` 回報 `missing_on_disk > 0` 或 `size_mismatches > 0`：
1. 檢查 `migration-dry-run.json` 中的 `attachments_audit.missing_files` 與 `warnings`。
2. 從你的舊版儲存備份把遺失／未完整截斷的檔案還原到 `--source-files`，**或**在切換前，於舊版資料庫的暫存副本中移除確實已成孤兒的 `attachments` 資料列。（若舊版 `attachments.filesize` 的不符已知屬無害情況，而你有意保留磁碟上的檔案，請在正式執行時加上 `--allow-size-mismatch`。）
3. 重新執行 `--dry-run` 直至 `"status": "dry_run_ok"`（`missing_on_disk == 0` 且 `size_mismatches == 0`），或在使用 `--allow-size-mismatch` 前先確認那些不符屬預期之內。

---

## 6. 步驟 3：執行正式遷移

```bash
./target/release/openhelm-migrate \
  --source-pg "postgres://legacy_ro:<CHANGE_ME_SOURCE_PW>@legacy-pg:5432/legacy_pm" \
  --source-files "/mnt/legacy-pm/files" \
  --target-pg "postgres://openhelm:<CHANGE_ME_TARGET_PW>@openhelm-pg:5432/openhelm" \
  --target-files "/var/lib/openhelm/files" \
  --org-id 1 \
  --report-json ./migration-live.json
```

### 正式流程內部運作
1. 在 `--target-pg` 上執行 `openhelm_db::run_migrations`，使目標 schema 處於最新版本。
2. 以 `SET TRANSACTION READ ONLY` 讀取 `--source-pg`。
3. 在**單一交易**內，使用 PostgreSQL `UNNEST` 批次（`BATCH_SIZE = 2000`）將資料列寫入 `--target-pg`，並以 `ON CONFLICT (org_id, user_id) DO NOTHING` 保留目標既有的 `admin` 憑證。
4. 以 64 KiB 分塊將每個附件串流至 `<target_files>/<org_id>/<wp|wiki>/<container_id>/.tmp_<att_id>_<safe_name>`，呼叫 `sync_data()`，重新讀取已寫入的檔案以驗證位元組長度與 SHA-256 摘要，若 `size_mismatches > 0` 則中止（除非已設定 `--allow-size-mismatch`），最後以原子重新命名改為 `<att_id>_<safe_name>`。
5. 在提交前校正全部 46 張已遷移資料表的 `id` sequence（`setval`）。
6. 發生任何失敗時，回復資料庫交易並移除 `--target-files` 內所有新寫入的檔案。

---

## 7. 明確略過的範圍外模組與資料表

OpenHelm 有意排除下列舊版模組。這些資料表中的資料列（以及對應的 `enabled_modules`、`role_permissions`、`journals` / `attachments` 多型連結與 `grid_widgets`）一律不會遷移，並會逐項列於 `out_of_scope_skipped_tables` / `polymorphic_skipped`：

| 排除的模組 | 略過的舊版資料表 |
|---|---|
| **Meetings** | `meetings`, `recurring_meetings`, `scheduled_meetings`, `recurring_meeting_interim_responses`, `recurring_meeting_historic_schedules`, `meeting_sections`, `meeting_agenda_items`, `meeting_contents`, `meeting_outcomes`, `meeting_participants`, `meeting_journals`, `meeting_agenda_item_journals`, `meeting_content_journals`, `meeting_participant_journals`, `meeting_section_journals`, `meeting_outcome_journals` |
| **News** | `news`, `news_journals`, `comments` *（News 留言）* |
| **Forums** | `forums`, `messages`, `message_journals`, `message_work_packages` |
| **Documents** | `documents`, `document_journals` *（請改用 OpenHelm Wiki）* |
| **Budgets** | `budgets`, `cost_objects`, `budget_journals`, `labor_budget_items`, `material_budget_items` *（注意：工時與成本的 `time_entries`、`cost_entries`、`cost_types`、`hourly_rates` 會遷移）* |
| **External Cloud Storages** | `storages`, `project_storages`, `file_links`, `last_project_folders`, `storages_file_links_journals` |
| **SVN / Bare Git Repositories** | `repositories`, `changesets`, `changesets_work_packages`, `changeset_journals`, `changes` |
| **BIM** | `ifc_models`, `bcf_issues`, `bcf_viewpoints`, `bcf_comments` |
| **GitHub / GitLab PR Integration** | `github_pull_requests`, `github_pull_requests_work_packages`, `github_check_runs`, `github_users`, `deploy_targets`, `deploy_status_checks`, `gitlab_issues`, `gitlab_issues_work_packages`, `gitlab_merge_requests`, `gitlab_merge_requests_work_packages`, `gitlab_pipelines`, `gitlab_users` |
| **Jira Import** | `jira_boards`, `jira_sprints`, `jira_imports`, `jira_statuses`, `jira_issues` |

---

## 8. 步驟 4：遷移後驗證與切換檢查清單

1. **檢查 `migration-live.json`**：
   - `"status": "live_ok"`
   - `attachments_audit.missing_on_disk == 0` 且 `attachments_audit.size_mismatches == 0`（或已透過 `--allow-size-mismatch` 明確審閱並接受不符）
   - 每張範圍內資料表都滿足 `migrated_count + skipped_count == source_count`
   - `sequences_calibrated` 列出全部 46 張已校正的資料表
2. **啟動 `openhelm-server`**，指向 `--target-pg`（`DATABASE_URL`）與 `--target-files`（`OPENHELM_FILES_DIR`）。
3. **對正式環境進行煙霧測試**：
   - `GET /healthz` 回傳 `200 OK {"status":"ok","db":"ok"}`。
   - 以已遷移使用者的現有舊版密碼（`bcrypt`）登入。
   - 開啟已遷移的 `#id` 工作項目，確認其主旨、自訂欄位、關聯、journals／內部留言與附件下載（SHA-256 完整）。
   - 驗證甘特圖、看板、Sprints／待辦清單、Wiki 修訂與工時及成本報表。
   - 建立一個新的工作項目，確認 `work_packages_id_seq` 能乾淨地遞增並超越 `MAX(id)`。
4. **設定 OpenHelm 專屬的治理功能**：
   - 透過 `/admin/org-memberships` 或 CSV 匯入填寫 `org_memberships`（`supervisor_user_id`、部門標籤）。
   - 設定 `approval_delegations`、`workflow_approval_gates`（Status Gate 規則）與 `custom_actions`。
   - 通知以往依賴舊版 Rails API/RSS token 的使用者，於 `/my/account` 產生新的 `oh_pat_` 個人存取權杖。
