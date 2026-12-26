# OpenHelm 用戶指南

> 企業專案管理與多級審批工作流平台 — 自架部署、數據自主、AGPL-3.0 開源（前端依賴全 MIT）。

## 1. 部署與首次登入

OpenHelm 係單一 binary（內嵌前端、migration 同中文字型），只需要 PostgreSQL：

```bash
docker compose up -d          # PostgreSQL + OpenHelm
# 或直接執行 binary：
DATABASE_URL=postgres://openhelm:***@localhost/openhelm \
OPENHELM_JWT_SECRET=$(openssl rand -hex 32) \
./openhelm-server
```

- 冇設定 `OPENHELM_JWT_SECRET` / `DATABASE_URL` 時 server 會拒絕啟動（唔會用開發預設值）。
- **冇預設 admin 密碼**：首次啟動若未設定 `OPENHELM_ADMIN_PASSWORD`，會隨機生成一次性密碼並喺 log 印一次，請即時保存。
- 開瀏覽器去 `http://localhost:8080`，用 `admin` 登入，右上角可切換繁體中文 / English。

![登入](zh-login.png)

## 2. 我的主頁與專案

登入後「我的主頁」彙總指派俾你嘅工作同通知。「專案」頁建立專案（名稱 + identifier），專案可分層、設公開/私有、啟用模組（工作包、敏捷看板、Wiki、工時等）。

![專案](zh-projects.png)

## 3. 工作包

工作包係任務/里程碑/缺陷等嘅統稱，支援階層樹、8 種關係（前置、阻擋、重複…）、自訂欄位、關注者、留言日誌、批量編輯同已儲存查詢。可匯出 CSV / Excel，亦可由 CSV 匯入（每批上限 1,000 行，逐行錯誤報告）。

![工作包](zh-work-packages.png)

## 4. 甘特圖

日/週/月/季檢視、拖放排程、基線對比、匯出 PDF（內嵌中文字型，中文唔會變亂碼）。

![甘特圖](zh-gantt.png)

## 5. 敏捷看板與 Backlog

看板支援多種欄位模式（狀態、指派人、版本等）拖放更新；Backlog 管理多個 Sprint 同燃盡圖。

![敏捷看板](zh-boards.png)

## 6. 行事曆與團隊規劃

行事曆按日期檢視工作包；團隊規劃以人為單位排程，一眼睇到邊個 overloaded。

![行事曆](zh-calendar.png)
![團隊規劃](zh-team-planner.png)

## 7. Status Gate 多級審批

OpenHelm 原創審批引擎：狀態轉換可綁定多步審批閘門，支援委派、拒絕必須填理由、全程不可篡改日誌。審批未完成前，狀態轉換會被鎖定，確保流程合規。

## 8. 系統管理

管理員可管理用戶/群組/角色/工作流程、身份來源（OIDC、LDAP/AD、SAML、SCIM）、自訂欄位同動作。外部 IdP 只負責驗證身份，唔會覆寫本地群組與權限（governance invariant）。

![系統管理](zh-admin-users.png)

進階功能：

- **電郵**：設定 `OPENHELM_SMTP_*` 後啟用忘記密碼（登入頁「忘記密碼？」，單次 token、60 分鐘有效）同新用戶邀請信。
- **Webhooks**：管理員建立 webhook，工作包事件以 HMAC-SHA256 簽名推送，附投遞記錄同測試 ping；預設拒絕指向內網地址（SSRF 防護）。
- **備份/還原**：`openhelm-server backup <file>` / `restore <file>`（封裝 pg_dump/pg_restore，密碼經環境變數傳遞）；附件目錄需一併備份。
- **保安**：CORS 白名單、登入失敗 rate limit、TOTP 雙重認證、scoped personal access tokens。

## English Summary

OpenHelm is a self-hosted enterprise project management platform (Rust + PostgreSQL + Angular, AGPL-3.0, all frontend dependencies MIT). One binary, your data stays yours. Features: projects & work packages with hierarchies and relations, Gantt with baselines and CJK PDF export, Agile boards/backlogs, calendar & team planner, the original Status Gate multi-step approval engine, enterprise identity (OIDC/LDAP/SAML/SCIM/TOTP/PAT) with a governance invariant, SMTP password reset & invitations, signed webhooks, CSV import/export, and backup/restore CLI. No default admin password — a one-time random password is printed on first bootstrap. UI in English and Traditional Chinese (zh-HK).

![Work Packages](optimus-wp.png)
![Gantt](optimus-gantt.png)
