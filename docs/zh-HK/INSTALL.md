# OpenHelm 生產環境安裝與營運指南

> 英文原文：[INSTALL.md](../INSTALL.md) ・ 簡體中文版：[docs/zh-CN/INSTALL.md](../zh-CN/INSTALL.md)

**語言：** [English](../INSTALL.md) | [繁體中文（香港）](./INSTALL.md) | [简体中文](../zh-CN/INSTALL.md)

OpenHelm 是一個 100% clean-room、以 AGPLv3 授權的專案管理平台，由 **Rust**（`openhelm-server`）、**PostgreSQL 17+** 與 **Angular 22.3** 驅動。

提供兩種自包含的生產環境發行方式：

1. **單一自包含執行檔（`openhelm-server`）** — 將正式版 Angular SPA（`rust-embed`）、所有 SQLx PostgreSQL 遷移，以及甘特圖 PDF 匯出所用的 `NotoSansHK-Regular.ttf` CJK 字型，全部內嵌於單一執行檔中。
2. **精簡多階段 Docker 映像（`< 80 MB`）** — `node:24-alpine` -> `rust:1-alpine` -> `alpine:latest` 執行環境，完全不依賴 OpenSSL 或 `libpq` 執行期函式庫。

---

## 1. 前置需求

| 元件 | 需求 | 備註 |
|---|---|---|
| **PostgreSQL** | **17+** | 需要 `ltree`、`pg_trgm` 與 `btree_gist` 擴充功能（若資料庫角色具備擴充功能權限，首次遷移會自動建立；否則請以 superuser 預先建立）。 |
| **附件儲存** | 可持久寫入的目錄 | 透過 `OPENHELM_FILES_DIR` 設定（預設 `./files`）。請與 PostgreSQL 一併備份。 |
| **反向代理與 TLS** | Nginx、Caddy 或 Traefik | 終止 HTTPS 並轉發 WebSocket 升級請求（`/api/v1/ws/notifications`）。生產環境的 OIDC/SAML callback 必須使用。 |
| **建置工具鏈** *（若由原始碼建置）* | Rust（`>= 1.92`）、Node（`>= 22.22.3` / `24+` / `26+`）、`npm` | 使用預先建置的執行檔或 Docker 映像時不需要。 |

若你的託管 PostgreSQL 角色並非 superuser，可手動預先啟用擴充功能：

```sql
CREATE EXTENSION IF NOT EXISTS ltree;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS btree_gist;
```

---

## 2. 方案 A：單一自包含執行檔部署

### 2.1 由原始碼建置

```bash
# 1. 建置 Angular 正式版 bundle（於 release 編譯時內嵌至 openhelm-server）
cd frontend
npm ci
npx ng build --configuration production
cd ..

# 2. 建置 stripped 的 release 執行檔
cargo build --release --bin openhelm-server
```

產出的執行檔位於 `target/release/openhelm-server`，執行期**不需要** `frontend/` 目錄或 `migrations/` 目錄。

### 2.2 設定與執行

建立 `/etc/openhelm/openhelm.env`（請替換所有 `<CHANGE_ME_...>` 佔位符）：

```ini
DATABASE_URL=postgres://openhelm:<CHANGE_ME_DB_PASSWORD>@127.0.0.1:5432/openhelm
OPENHELM_LISTEN_ADDR=127.0.0.1:8080
OPENHELM_BASE_URL=https://pm.example.com
OPENHELM_JWT_SECRET=<CHANGE_ME_32_BYTE_MIN_RANDOM_SECRET>
OPENHELM_JWT_ISSUER=openhelm
OPENHELM_JWT_TTL_SECS=86400
OPENHELM_ADMIN_PASSWORD=<CHANGE_ME_INITIAL_ADMIN_PASSWORD>
OPENHELM_FILES_DIR=/var/lib/openhelm/files
OPENHELM_MAX_ATTACHMENT_BYTES=52428800
RUST_LOG=info,openhelm_server=info
```

啟動時，`openhelm-server` 會自動：
1. 連接至 `DATABASE_URL` 並執行內嵌的 SQLx 遷移（`migrations/`）。
2. 若 `admin` 尚無任何憑證，於組織 `id = 1` 中初始化預設 `admin` 使用者（使用 `OPENHELM_ADMIN_PASSWORD`）。
3. 提供內嵌的 Angular SPA、REST API（`/api/v1/*`）、SCIM 2.0（`/scim/v2/*`）、Swagger UI（`/swagger-ui`）、OpenAPI 規格（`/api-docs/openapi.json`）與 `/healthz`。

### 2.3 `systemd` unit 範例（`/etc/systemd/system/openhelm.service`）

```ini
[Unit]
Description=OpenHelm Project Management Server
After=network-online.target postgresql.service
Wants=network-online.target

[Service]
Type=simple
User=openhelm
Group=openhelm
WorkingDirectory=/var/lib/openhelm
EnvironmentFile=/etc/openhelm/openhelm.env
ExecStart=/usr/local/bin/openhelm-server
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ReadWritePaths=/var/lib/openhelm/files

[Install]
WantedBy=multi-user.target
```

---

## 3. 方案 B：精簡 Docker 映像（`< 80 MB`）

### 3.1 建置發行映像

```bash
docker build -t openhelm:release .
docker images openhelm:release --format '{{.Repository}}:{{.Tag}} {{.Size}}'
```

多階段 `Dockerfile` 會在 `node:24-alpine` 建置 Angular bundle、在 `rust:1-alpine` 編譯並 strip `openhelm-server`，並只將 static/musl 執行檔複製到 `alpine:latest`，以非特權使用者 `openhelm`（`uid=10001`）執行。

### 3.2 生產環境 `docker-compose.prod.yml`

```yaml
services:
  postgres:
    image: postgres:17-alpine
    restart: unless-stopped
    environment:
      POSTGRES_DB: openhelm
      POSTGRES_USER: openhelm
      POSTGRES_PASSWORD: <CHANGE_ME_DB_PASSWORD>
    volumes:
      - pgdata:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U openhelm -d openhelm"]
      interval: 5s
      timeout: 5s
      retries: 10

  openhelm:
    image: openhelm:release
    restart: unless-stopped
    depends_on:
      postgres:
        condition: service_healthy
    ports:
      - "127.0.0.1:8080:8080"
    environment:
      DATABASE_URL: postgres://openhelm:<CHANGE_ME_DB_PASSWORD>@postgres:5432/openhelm
      OPENHELM_LISTEN_ADDR: 0.0.0.0:8080
      OPENHELM_BASE_URL: https://pm.example.com
      OPENHELM_JWT_SECRET: <CHANGE_ME_32_BYTE_MIN_RANDOM_SECRET>
      OPENHELM_JWT_TTL_SECS: "86400"
      OPENHELM_ADMIN_PASSWORD: <CHANGE_ME_INITIAL_ADMIN_PASSWORD>
      OPENHELM_FILES_DIR: /data/files
      RUST_LOG: info,openhelm_server=info
    volumes:
      - openhelm_files:/data/files
    healthcheck:
      test: ["CMD-SHELL", "wget -qO- http://127.0.0.1:8080/healthz >/dev/null || exit 1"]
      interval: 15s
      timeout: 5s
      retries: 3
      start_period: 10s

volumes:
  pgdata:
  openhelm_files:
```

---

## 4. 環境變數參考

| 變數 | 預設值 | 說明 |
|---|---|---|
| `DATABASE_URL` | `postgres://openhelm:***@localhost:5432/openhelm` | PostgreSQL 17+ 連線 URI（**生產環境必須覆寫**）。 |
| `OPENHELM_LISTEN_ADDR` | `0.0.0.0:8080` | 要綁定的 TCP socket 位址。 |
| `OPENHELM_BASE_URL` | `http://localhost:8080` | 對外的公開 origin（用於 OIDC/SAML redirect/ACS URL 與 SCIM `meta.location`）。 |
| `OPENHELM_JWT_SECRET` | 開發環境後備值 | JWT 工作階段的 HMAC 簽章密鑰（**生產環境請設定隨機且 >= 32 bytes 的密鑰**）。 |
| `OPENHELM_JWT_ISSUER` | `openhelm` | JWT `iss` claim 的值。 |
| `OPENHELM_JWT_TTL_SECS` | `86400` | JWT 工作階段有效期（秒），即 24 小時。 |
| `OPENHELM_ADMIN_PASSWORD` | `OpenHelmAdmin123!` | 僅當 `user_credentials` 中沒有 `admin` 的記錄時，才會套用此初始 `admin` 密碼。 |
| `OPENHELM_FILES_DIR` | `./files` | 附件儲存目錄（工作項目與 Wiki 頁面）。 |
| `OPENHELM_MAX_ATTACHMENT_BYTES` | `52428800`（50 MiB） | 上傳處理器強制執行的附件檔案大小上限（上傳路由的 HTTP body 上限為 100 MiB）。 |
| `OPENHELM_FRONTEND_DIR` | *（未設定 -> 使用內嵌）* | 選用：以檔案系統目錄覆寫 Angular 資源，取代 `rust-embed` bundle。 |
| `OPENHELM_PDF_FONT_PATH` | *（未設定 -> 使用內嵌）* | 選用：覆寫甘特圖 PDF CJK 算繪所用的 `.ttf` 字型（預設使用內嵌的 `NotoSansHK-Regular.ttf`）。 |
| `RUST_LOG` | `info,openhelm_server=debug` | Tracing 過濾指令。 |

---

## 5. 反向代理與 TLS 設定

### Caddy（`Caddyfile`）

```caddyfile
pm.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Caddy 會自動協商 TLS、轉發 `X-Forwarded-Proto` / `X-Forwarded-For`，並代理 `/api/v1/ws/notifications` 上的 WebSocket 連線。

### Nginx

```nginx
server {
    listen 443 ssl http2;
    server_name pm.example.com;

    ssl_certificate     /etc/letsencrypt/live/pm.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/pm.example.com/privkey.pem;

    client_max_body_size 100m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host              $host;
        proxy_set_header X-Real-IP         $remote_addr;
        proxy_set_header X-Forwarded-For   $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header Upgrade           $http_upgrade;
        proxy_set_header Connection        $connection_upgrade;
    }
}
```

---

## 6. 企業級認證與解耦的本地治理

> **關鍵治理不變量：** OIDC、LDAP/AD、SAML 2.0 與 SCIM 2.0 **只**管理身份驗證與使用者的 `active`/`locked` 狀態。本地的 `groups`、`group_members`、部門／職稱／員工編號標籤、`org_memberships`（`supervisor_user_id`）、`project_memberships`、RBAC 角色與 `users.admin` 一律只在 OpenHelm 內部管理（`/admin/groups`、`/admin/org-memberships`、CSV 匯入），**絕不**會被外部 IdP/LDAP/SCIM 同步覆寫或清除。

### 6.1 本地認證、TOTP 2FA 與個人存取權杖（PAT）
- 新增與更新的密碼一律以 **Argon2id** 雜湊。遷移過來的舊版 `$2a$/$2b$` `bcrypt` 雜湊可於登入時透明驗證。
- 使用者可在 `/my/account` 註冊 TOTP 2FA，並管理具作用域的 `oh_pat_` 個人存取權杖。

### 6.2 OIDC / OAuth 2.0
1. 開啟 **Admin -> Auth Providers**（`/admin/auth-providers`），建立一個 `oidc` 提供者，填入 `slug`、`issuer_url`、`client_id`、`client_secret`，以及選用的 `scopes`（預設為 `["openid", "profile", "email"]`）。
2. 在你的 IdP 註冊 Angular UI 的 callback URL：
   `${OPENHELM_BASE_URL}/auth/oidc/callback`
   *（選用：若直接透過 API 呼叫 `GET /api/v1/auth/oidc/<slug>/login` 而未傳入 `redirect_uri`，後端會預設使用 `${OPENHELM_BASE_URL}/api/v1/auth/oidc/<slug>/callback`；如採用直接由 API 發起的流程，請同時註冊該 URI。）*

### 6.3 LDAP / Active Directory
1. 在 `/admin/auth-providers` 建立一個 `ldap` 提供者。
2. 設定 `host`、`port`（例如 `ldaps` 用 `636`，`starttls`/`plain` 用 `389`）、`tls_mode`（`ldaps`、`starttls` 或 `plain`）、`verify_peer`（建議 `true`）、選用的 `tls_certificate_pem`、`bind_dn` / `account_password`、`base_dn`、`user_filter`（預設 `(uid={login})`）、屬性對應（`attr_login`、`attr_firstname`、`attr_lastname`、`attr_mail`）以及 `onthefly_register`。

### 6.4 SAML 2.0 SP
1. 在 `/admin/auth-providers` 建立一個 `saml` 提供者，填入 `idp_sso_service_url`、`idp_cert`（X.509 PEM）、`want_assertions_signed: true`（強制）、選用的 `sp_entity_id` / `idp_entity_id` / `idp_slo_service_url` / `allowed_clock_drift_secs`（預設 `60`），以及屬性對應（`attr_login`、`attr_mail`、`attr_firstname`、`attr_lastname`、`attr_uid`）。
2. 將以下 SP 端點提供給你的 SAML IdP：
   - **SP Metadata URL**：`${OPENHELM_BASE_URL}/api/v1/auth/saml/<slug>/metadata`
   - **ACS（Assertion Consumer Service）URL**：`${OPENHELM_BASE_URL}/api/v1/auth/saml/<slug>/acs`

### 6.5 SCIM 2.0 佈建
1. 在 Admin UI 或透過 `POST /api/v1/admin/scim-clients` 建立 SCIM client token（`oh_scim_...`）。明文 bearer token 只會在建立／輪換時顯示一次。
2. 設定你的 IdP SCIM 連接器：
   - **Base URL**：`${OPENHELM_BASE_URL}/scim/v2`
   - **端點**：`/Users`、`/Users/{id}`、`/ServiceProviderConfig`、`/ResourceTypes`、`/Schemas`
   - **認證**：`Authorization: Bearer ***

---

## 7. 健康檢查、OpenAPI 與升級

- **健康檢查**：`GET /healthz` 回傳 `200 OK {"status":"ok","db":"ok"}`（若無法連線 PostgreSQL 則回傳 `503 Service Unavailable`）。
- **API 參考**：互動式 Swagger UI 由 `/swagger-ui` 提供，OpenAPI 3.1 JSON 規格則位於 `/api-docs/openapi.json`。
- **升級**：
  1. 備份 PostgreSQL（`pg_dump -Fc openhelm > openhelm_backup.dump`）與 `OPENHELM_FILES_DIR`。
  2. 停止 `openhelm-server` / 容器。
  3. 替換 `openhelm-server` 執行檔，或拉取新的 `openhelm:release` 映像。
  4. 啟動新版本（內嵌的 SQLx 遷移會在開機時自動執行），並確認 `GET /healthz` 回傳 `200 OK`。
