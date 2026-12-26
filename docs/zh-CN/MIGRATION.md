# 旧版迁移执行手册（`openhelm-migrate`）

> 英文原文：[MIGRATION.md](../MIGRATION.md) ・ 繁體中文版：[docs/zh-HK/MIGRATION.md](../zh-HK/MIGRATION.md)

**语言：** [English](../MIGRATION.md) | [繁體中文（香港）](../zh-HK/MIGRATION.md) | [简体中文](./MIGRATION.md)

`openhelm-migrate` 是一个独立、clean-room 的 Rust CLI，直接连接旧版 PostgreSQL 数据库与 `files/` 附件目录，将范围内的资料迁移至 OpenHelm PostgreSQL 17+ 与 `OPENHELM_FILES_DIR`，完全不依赖 Rails 执行环境。

---

## 1. 迁移保证

- **100% 保留工作项目 `#id`**：保留旧版 `work_packages.id` 的值，并校正全部 46 张已迁移资料表的 PostgreSQL `id` sequence（`setval`）。
- **`bcrypt` 密码兼容性**：保留旧版 `$2a$/$2b$` `bcrypt` 杂凑（`user_credentials.algorithm = 'bcrypt'`），让用户可立即以现有密码登录。OpenHelm 内新增／更新的密码则使用 `Argon2id`。
- **层级 `ltree` 与 `JSONB` 转换**：重建拓扑式的 `projects.path` 与 `work_packages.hierarchy_path` `ltree` 路径，并将 `custom_values` 汇整为 `JSONB` 的 `custom_data`。
- **核心、敏捷、Wiki 与工时／成本的完整保真度**：迁移组织／用户／认证提供者／外部身份、组、角色与权限、项目与成员、类型／状态／优先次序／工作流程／列举／分类／版本、工作项目、全部 8 种关联类型（包括 `blocked`/`duplicated`/`required` 的标准化反转）、Journals（包括由 HTML/Textile 转换为 GFM Markdown 的 `restricted` 内部留言，以及 `tstzrange` 有效期）、关注者、已存储查询、工作日／非工作日、敏捷看板与 Grid Widgets、Sprints 与待办清单、Wiki 页面 + 修订 + 转址，以及工时记录／成本类型／成本记录／时薪。
- **SHA-256 附件验证**：以 64 KiB 分块串流附件、同步写入磁碟、重新读取以验证位元组长度与 SHA-256 摘要，再以原子重新命名方式写入 OpenHelm 存储空间。
- **明确的范围外略过报告**：明确排除范围外模组并记录其资料列数（`Meetings`、`News`、`Forums`、`Documents`、`Budgets`、`External Cloud Storages`、`Repositories/SCM`、`BIM`、`GitHub/GitLab PR`、`Jira Import`）。

---

## 2. 前置需求

1. **一致的来源快照**：将旧版站台切换为维护／唯读模式，或还原一致的 `pg_dump` 快照，并以 `rsync` 将 `files/` 复制到暂存主机。
2. **干净的目标数据库**：创建一个空的目标 PostgreSQL 17+ 数据库（例如 `CREATE DATABASE openhelm;`）。`openhelm-migrate` 会在实际导入前，自动对 `--target-pg` 执行 OpenHelm 内嵌的 SQLx 迁移；若已存在冲突的 `work_packages.id` 值，会干净地中止。
3. **目标附件目录**：确保 `--target-files` 指向可写入的目录（即你稍后要传给 `openhelm-server` 作为 `OPENHELM_FILES_DIR` 的同一路径）。
4. **构建 `openhelm-migrate`**：
   ```bash
   cargo build --release --bin openhelm-migrate
   ```

---

## 3. CLI 参考

```text
openhelm-migrate [OPTIONS] --source-pg <SOURCE_PG> --source-files <SOURCE_FILES> --target-pg <TARGET_PG> --target-files <TARGET_FILES>
```

| 标志 | 环境变量 | 默认值 | 说明 |
|---|---|---|---|
| `--source-pg <SOURCE_PG>` | `OPENHELM_MIGRATE_SOURCE_PG` | *（必填）* | 来源旧版 PostgreSQL 连接 URL。 |
| `--source-files <SOURCE_FILES>` | `OPENHELM_MIGRATE_SOURCE_FILES` | *（必填）* | 来源旧版 `files/` 附件目录。 |
| `--target-pg <TARGET_PG>` | `OPENHELM_MIGRATE_TARGET_PG` | *（必填）* | 目标 OpenHelm PostgreSQL 17+ 连接 URL。 |
| `--target-files <TARGET_FILES>` | `OPENHELM_MIGRATE_TARGET_FILES` | *（必填）* | 目标 OpenHelm 附件目录（`OPENHELM_FILES_DIR`）。 |
| `--org-id <ORG_ID>` | — | `1` | 目标 OpenHelm 组织 ID。 |
| `--dry-run` | — | `false` | 唯读的预检：探测来源 schema、附件文件与略过的资料表，不写入任何内容。 |
| `--allow-size-mismatch` | — | `false` | 当附件文件的位元组大小与旧版 `attachments.filesize` 中继资料不符时，仍允许继续执行正式迁移（默认遇到不符即中止）。 |
| `--report-json <REPORT_JSON>` | — | *（选用）* | 将结构化的 JSON `MigrationReport` 写入指定的文件路径。 |

---

## 4. 步骤 1：预检（`--dry-run`）

请务必先执行 `--dry-run`。它会在 `--source-pg` 上开启 `SET TRANSACTION READ ONLY` 交易、检查 `information_schema` 是否有 schema 漂移、审计 `--source-files` 上的每个附件文件、统计所有范围内与范围外的资料表，且不会写入任何资料列或文件。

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

检查 `migration-dry-run.json`：
- **`status`**：当所有附件文件都存在且位元组大小相符时为 `"dry_run_ok"`；若有附件文件在磁碟上遗失（`missing_on_disk > 0`）或与旧版 `attachments.filesize` 存在位元组大小不符（`size_mismatches > 0`），则为 `"dry_run_warnings"`。
- **`schema_drift`**：回报侦测到的旧版 schema 变体（`workflow_layout`、`status_layout`、`auth_link_layout`、`custom_field_layout`、`custom_action_layout`）。
- **`tables`**：各资料表的 `source_count`、`migrated_count`（预估值）与 `skipped_count`。
- **`out_of_scope_skipped_tables`** 与 **`polymorphic_skipped`**：被排除的范围外资料表、模组、权限与仪表板 widget 的确切数量。
- **`attachments_audit`**：`checked`、`missing_on_disk`、`size_mismatches` 与 `missing_files`（ID、文件名、已检查的候选路径）。
- **`warnings`**：记录无法迁移的项目，例如旧版 Rails `tokens`（HMAC-peppered 的 API/RSS token 无法解密，必须在 OpenHelm 重新签发为 `oh_pat_` token）。

---

## 5. 步骤 2：附件预检与遗失文件补救

对于每一列旧版 `attachments`，`openhelm-migrate` 会依下列顺序检查 `--source-files`：
1. `<source_files>/attachment/file/<id>/<file>`
2. `<source_files>/attachment/file/<id>/<disk_filename>`
3. `<source_files>/<disk_filename>`
4. `<source_files>/attachment/file/<id>/<filename>`

> **重要保护机制：** 正式执行期间，若 `attachments_audit.missing_on_disk > 0` — 或在未加 `--allow-size-mismatch` 的情况下 `attachments_audit.size_mismatches > 0` — **`openhelm-migrate` 会中止、回复整个目标数据库交易，并删除所有暂存／已复制的文件**，而不是静默地丢弃或忽略损毁的附件。

若 `--dry-run` 回报 `missing_on_disk > 0` 或 `size_mismatches > 0`：
1. 检查 `migration-dry-run.json` 中的 `attachments_audit.missing_files` 与 `warnings`。
2. 从你的旧版存储备份把遗失／未完整截断的文件还原到 `--source-files`，**或**在切换前，于旧版数据库的暂存副本中移除确实已成孤儿的 `attachments` 资料列。（若旧版 `attachments.filesize` 的不符已知属无害情况，而你有意保留磁碟上的文件，请在正式执行时加上 `--allow-size-mismatch`。）
3. 重新执行 `--dry-run` 直至 `"status": "dry_run_ok"`（`missing_on_disk == 0` 且 `size_mismatches == 0`），或在使用 `--allow-size-mismatch` 前先确认那些不符属预期之内。

---

## 6. 步骤 3：执行正式迁移

```bash
./target/release/openhelm-migrate \
  --source-pg "postgres://legacy_ro:<CHANGE_ME_SOURCE_PW>@legacy-pg:5432/legacy_pm" \
  --source-files "/mnt/legacy-pm/files" \
  --target-pg "postgres://openhelm:<CHANGE_ME_TARGET_PW>@openhelm-pg:5432/openhelm" \
  --target-files "/var/lib/openhelm/files" \
  --org-id 1 \
  --report-json ./migration-live.json
```

### 正式流程内部运作
1. 在 `--target-pg` 上执行 `openhelm_db::run_migrations`，使目标 schema 处于最新版本。
2. 以 `SET TRANSACTION READ ONLY` 读取 `--source-pg`。
3. 在**单一交易**内，使用 PostgreSQL `UNNEST` 批次（`BATCH_SIZE = 2000`）将资料列写入 `--target-pg`，并以 `ON CONFLICT (org_id, user_id) DO NOTHING` 保留目标既有的 `admin` 凭证。
4. 以 64 KiB 分块将每个附件串流至 `<target_files>/<org_id>/<wp|wiki>/<container_id>/.tmp_<att_id>_<safe_name>`，调用 `sync_data()`，重新读取已写入的文件以验证位元组长度与 SHA-256 摘要，若 `size_mismatches > 0` 则中止（除非已设置 `--allow-size-mismatch`），最后以原子重新命名改为 `<att_id>_<safe_name>`。
5. 在提交前校正全部 46 张已迁移资料表的 `id` sequence（`setval`）。
6. 发生任何失败时，回复数据库交易并移除 `--target-files` 内所有新写入的文件。

---

## 7. 明确略过的范围外模组与资料表

OpenHelm 有意排除下列旧版模组。这些资料表中的资料列（以及对应的 `enabled_modules`、`role_permissions`、`journals` / `attachments` 多型链接与 `grid_widgets`）一律不会迁移，并会逐项列于 `out_of_scope_skipped_tables` / `polymorphic_skipped`：

| 排除的模组 | 略过的旧版资料表 |
|---|---|
| **Meetings** | `meetings`, `recurring_meetings`, `scheduled_meetings`, `recurring_meeting_interim_responses`, `recurring_meeting_historic_schedules`, `meeting_sections`, `meeting_agenda_items`, `meeting_contents`, `meeting_outcomes`, `meeting_participants`, `meeting_journals`, `meeting_agenda_item_journals`, `meeting_content_journals`, `meeting_participant_journals`, `meeting_section_journals`, `meeting_outcome_journals` |
| **News** | `news`, `news_journals`, `comments` *（News 留言）* |
| **Forums** | `forums`, `messages`, `message_journals`, `message_work_packages` |
| **Documents** | `documents`, `document_journals` *（请改用 OpenHelm Wiki）* |
| **Budgets** | `budgets`, `cost_objects`, `budget_journals`, `labor_budget_items`, `material_budget_items` *（注意：工时与成本的 `time_entries`、`cost_entries`、`cost_types`、`hourly_rates` 会迁移）* |
| **External Cloud Storages** | `storages`, `project_storages`, `file_links`, `last_project_folders`, `storages_file_links_journals` |
| **SVN / Bare Git Repositories** | `repositories`, `changesets`, `changesets_work_packages`, `changeset_journals`, `changes` |
| **BIM** | `ifc_models`, `bcf_issues`, `bcf_viewpoints`, `bcf_comments` |
| **GitHub / GitLab PR Integration** | `github_pull_requests`, `github_pull_requests_work_packages`, `github_check_runs`, `github_users`, `deploy_targets`, `deploy_status_checks`, `gitlab_issues`, `gitlab_issues_work_packages`, `gitlab_merge_requests`, `gitlab_merge_requests_work_packages`, `gitlab_pipelines`, `gitlab_users` |
| **Jira Import** | `jira_boards`, `jira_sprints`, `jira_imports`, `jira_statuses`, `jira_issues` |

---

## 8. 步骤 4：迁移后验证与切换检查清单

1. **检查 `migration-live.json`**：
   - `"status": "live_ok"`
   - `attachments_audit.missing_on_disk == 0` 且 `attachments_audit.size_mismatches == 0`（或已通过 `--allow-size-mismatch` 明确审阅并接受不符）
   - 每张范围内资料表都满足 `migrated_count + skipped_count == source_count`
   - `sequences_calibrated` 列出全部 46 张已校正的资料表
2. **启动 `openhelm-server`**，指向 `--target-pg`（`DATABASE_URL`）与 `--target-files`（`OPENHELM_FILES_DIR`）。
3. **对正式环境进行烟雾测试**：
   - `GET /healthz` 回传 `200 OK {"status":"ok","db":"ok"}`。
   - 以已迁移用户的现有旧版密码（`bcrypt`）登录。
   - 开启已迁移的 `#id` 工作项目，确认其主旨、自订栏位、关联、journals／内部留言与附件下载（SHA-256 完整）。
   - 验证甘特图、看板、Sprints／待办清单、Wiki 修订与工时及成本报表。
   - 创建一个新的工作项目，确认 `work_packages_id_seq` 能干净地递增并超越 `MAX(id)`。
4. **设置 OpenHelm 专属的治理功能**：
   - 通过 `/admin/org-memberships` 或 CSV 导入填写 `org_memberships`（`supervisor_user_id`、部门标签）。
   - 设置 `approval_delegations`、`workflow_approval_gates`（Status Gate 规则）与 `custom_actions`。
   - 通知以往依赖旧版 Rails API/RSS token 的用户，于 `/my/account` 产生新的 `oh_pat_` 个人访问权杖。
