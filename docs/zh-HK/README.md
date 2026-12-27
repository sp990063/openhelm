# OpenHelm

**企業專案管理，一個 binary，數據完全屬於你。**

自架專案管理系統：甘特圖、敏捷看板、團隊規劃、內置多級審批引擎——
**冇 per-seat 收費，冇付費功能牆**。SSO/LDAP/SAML/SCIM、基線、審批全部喺免費 AGPL 版入面，唔使升級 Enterprise 先有得用。

![甘特圖](../user-guide/images/zh-HK/14-gantt.jpg)

- **5 分鐘試用**：`docker compose up -d`，見下方快速開始同 [5 分鐘 demo](../promo/DEMO.md)
- **唔按人頭收費**：一次部署，全員任用。100 人同 10 人成本一樣。
- **數據駐留**：裝喺自己伺服器或私有雲，數據唔離開你嘅網絡。
- **審批留痕**：Status Gate 多級審批，委派、拒絕必填理由、不可篡改日誌。
- **繁體中文原生**：zh-HK + English 雙語介面，甘特圖 PDF 中文完美輸出。

---

> 英文原文：[README.md](../../README.md) ・ 簡體中文版：[docs/zh-CN/README.md](../zh-CN/README.md)

**語言：** [English](../../README.md) | [繁體中文（香港）](./README.md) | [简体中文](../zh-CN/README.md)

一個 100% clean-room、以 AGPLv3 授權的企業級專案管理平台，從零開始以 **Rust**（Axum 0.8 + SQLx 0.8 + SeaQuery + PostgreSQL 17+）與 **Angular 22.3**（Zoneless Signals + Optimus UI（MIT） + Tailwind v4 + Angular CDK + Transloco `zh-HK`/`en`）建構。

## 核心功能

- **雙模式多租戶（`org_id`）與 PostgreSQL 17+ 儲存**：每張核心資料表都帶有 `org_id` 隔離（單節點自架時使用預設組織 `id = 1`、`slug = 'default'`）、`ltree` 層級專案與工作項目樹、`JSONB` 動態自訂欄位、`pg_trgm` 三元組搜尋，以及稽核日誌上的 `tstzrange` + GiST 排他約束。
- **企業級認證與解耦的本地組織治理**：
  - 本地認證可驗證舊有的 `$2a$/$2b$` `bcrypt` 雜湊與 `Argon2id` 雜湊（所有新增／更新的密碼一律以 `Argon2id` 雜湊），並提供 JWT 工作階段與 `revoked_tokens`、TOTP 2FA（`totp-rs`），以及具作用域的個人存取權杖（`oh_pat_`）。
  - OIDC / OAuth 2.0（Authorization Code + PKCE `S256` + JWKS）、LDAP / AD（`rustls`）、SAML 2.0 SP（`xml-sec` + `roxmltree`）與 SCIM 2.0（`/scim/v2/Users`，使用 `oh_scim_` bearer token）。
  - **嚴格治理不變量**：外部 OIDC/LDAP/SAML/SCIM 提供者只負責身份驗證與使用者的 `active`/`locked` 狀態 — 絕不會覆寫或清除本地的 `groups`、`group_members`、`org_memberships`（部門標籤、職稱、`supervisor_user_id`）或 RBAC `project_memberships`。
- **專案、工作項目與原創 Status Gate 審批引擎**：
  - 專案（`ltree` 子專案、每專案模組開關、RBAC）、工作項目（`#id`）、8 種關聯類型（`blocks`/`precedes`/`follows`/`relates`/`duplicates`/`includes`/`requires`/`partof`）、自訂欄位（`JSONB`）、自訂動作、批次編輯、內部留言（`restricted`）、完整 Journals、關注者與即時 WebSocket 通知、已儲存查詢，以及分割畫面的 CDK 虛擬捲動樹狀表格。
  - 多步驟 **Status Gate** 工作流程審批引擎（`workflow_approval_gates` / `workflow_approval_steps`）、專案主管覆寫、具時效的 `approval_delegations`、強制填寫拒絕理由 -> `reject_to_status_id`，以及不可變更的 journal 稽核軌跡。
- **視覺化排程、敏捷、知識與報表**：
  - 互動式 **甘特圖**（拖曳排程、相依箭頭、自動／手動排程、免費且以歷史 journal 為基礎的 **Baselines**）、**敏捷看板（Kanban）**（全部 6 種欄位模式）、**待辦清單與多重進行中 Sprint + 燃盡圖**、**日曆與團隊規劃**（工作日與假期）、**Wiki**（樹狀頁面、GFM Markdown、`#1234` 巨集、修訂／差異比對、附件）、**工時與成本**（計時器、成本類型、具生效日期的時薪、報表）、可自訂的 **專案總覽與我的頁面** 儀表板，以及 **CSV / XLSX / CJK 甘特圖 PDF** 匯出。
- **自包含的發行封裝**：
  - 單一內嵌式 `openhelm-server` 執行檔（`rust-embed` Angular SPA + 內嵌 SQLx 遷移 + 內嵌 `NotoSansHK-Regular.ttf` PDF 字型），以及 `< 80 MB` 的多階段 `alpine:latest` Docker 映像。

## 工作區結構

| 路徑 | 用途 |
|---|---|
| `crates/openhelm-core` | Clean-room 領域模型、ID newtype、`CoreError`、RBAC 評估器、Status Gate 狀態機、排程／燃盡規則、自訂動作 |
| `crates/openhelm-db` | PostgreSQL 17+ 連線池、內嵌 SQLx 遷移、SeaQuery 建構器、租戶隔離（`org_id`）的 repository 與 `WorkPackageQueryEngine` |
| `crates/openhelm-auth` | Argon2id/Bcrypt、JWT、TOTP、PAT（`oh_pat_`）、OIDC PKCE/JWKS、LDAP `rustls`、SAML 2.0 SP（`xml-sec` + `roxmltree`）、SCIM 2.0（`oh_scim_` token、filter/patch 解析器）、治理護欄 |
| `crates/openhelm-server` | Axum 0.8 + Utoipa 5.5 OpenAPI HTTP/WS 伺服器（`/healthz`、`/api/v1/*`、`/scim/v2/*`、`/swagger-ui`、`/api-docs/openapi.json`）、CSV/XLSX/甘特圖 PDF 匯出、內嵌 Angular SPA（`rust-embed`） |
| `crates/openhelm-migrate` | 直接連接舊版 PostgreSQL 與 `files/` 的遷移 CLI（`--dry-run`、`UNNEST` 批次處理、SHA-256 附件驗證、sequence 校正、`bcrypt` 保留、明確的範圍外略過報告） |
| `frontend/` | Angular 22.3 Zoneless Signals + Optimus UI（MIT） + Tailwind v4 + Angular CDK + Transloco（`zh-HK` / `en`）SPA |

## 快速開始（開發環境堆疊）

```bash
cp .env.example .env
# 啟動前先編輯 .env，填入本機密碼／JWT secret
docker compose up -d          # 啟動 postgres、legacy-pg、mock-oidc、mock-ldap、mock-saml
./fixtures/mock-ldap/seed_lldap.sh

# 建置 Angular SPA（會內嵌至發行執行檔；開發時亦由 frontend/dist/openhelm/browser 提供）
cd frontend && npm ci && npx ng build --configuration production && cd ..

# 執行伺服器（先 export .env；啟動時會自動執行內嵌 SQLx 遷移與管理員初始化）
set -a; source .env; set +a
cargo run -p openhelm-server
```

首次啟動時的預設管理員憑證：
- 登入名稱：`admin`
- 密碼：`OPENHELM_ADMIN_PASSWORD` 的值。未設定時，系統會隨機生成一次性密碼並只在首次啟動日誌印一次——沒有預設密碼。

端點：
- Web UI：`http://localhost:8080/`
- OpenAPI Swagger UI：`http://localhost:8080/swagger-ui`
- OpenAPI JSON 規格：`http://localhost:8080/api-docs/openapi.json`
- 健康檢查：`http://localhost:8080/healthz`

## 文件

- [生產環境安裝與營運指南（`docs/INSTALL.md`）](../INSTALL.md) — 單一執行檔與 `< 80 MB` Docker 部署、反向代理／TLS、OIDC/LDAP/SAML/SCIM 設定、升級
- [使用手冊（`docs/zh-HK/USER_GUIDE.md`）](./USER_GUIDE.md) — 逐屏圖解：登入、工作包、狀態關卡審批、Gantt、看板、待辦清單、Wiki、工時與成本、管理
- [單張（`docs/leaflet/`）](../leaflet/) — 可列印 A4 單張（PDF + PNG），English 與 繁體中文（香港）兩版
- [舊版遷移執行手冊（`docs/MIGRATION.md`）](../MIGRATION.md) — `openhelm-migrate` 操作指南（`--dry-run`、SHA-256 驗證、sequence 校正、略過的範圍外資料表）
- 10 萬個工作項目基準測試工具（`tests/benchmark/`：`run_benchmark.sh`、`seed_100k.sql`、`bench.mjs`）— 具備 PostgreSQL 17+ 查詢最佳化的合成 10 萬 WP 延遲／吞吐量測試工具
- 中文文件：[繁體中文（香港）](./README.md) · [简体中文](../zh-CN/README.md) — 完整的 `README` / `INSTALL` / `MIGRATION` 翻譯

## 授權

GNU Affero General Public License v3.0（`AGPL-3.0-only`）。詳見 [LICENSE](../../LICENSE)。
