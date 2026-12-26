# OpenHelm 生产环境安装与运维指南

> 英文原文：[INSTALL.md](../INSTALL.md) ・ 繁體中文版：[docs/zh-HK/INSTALL.md](../zh-HK/INSTALL.md)

**语言：** [English](../INSTALL.md) | [繁體中文（香港）](../zh-HK/INSTALL.md) | [简体中文](./INSTALL.md)

OpenHelm 是一个 100% clean-room、以 AGPLv3 授权的项目管理平台，由 **Rust**（`openhelm-server`）、**PostgreSQL 17+** 与 **Angular 22.3** 驱动。

提供两种自包含的生产环境发行方式：

1. **单一自包含可执行文件（`openhelm-server`）** — 将正式版 Angular SPA（`rust-embed`）、所有 SQLx PostgreSQL 迁移，以及甘特图 PDF 导出所用的 `NotoSansHK-Regular.ttf` CJK 字体，全部内嵌于单一可执行文件中。
2. **精简多阶段 Docker 镜像（`< 80 MB`）** — `node:24-alpine` -> `rust:1-alpine` -> `alpine:latest` 执行环境，完全不依赖 OpenSSL 或 `libpq` 执行期函式库。

---

## 1. 前置需求

| 组件 | 需求 | 备注 |
|---|---|---|
| **PostgreSQL** | **17+** | 需要 `ltree`、`pg_trgm` 与 `btree_gist` 扩展功能（若数据库角色具备扩展功能权限，首次迁移会自动创建；否则请以 superuser 预先创建）。 |
| **附件存储** | 可持久写入的目录 | 通过 `OPENHELM_FILES_DIR` 设置（默认 `./files`）。请与 PostgreSQL 一并备份。 |
| **反向代理与 TLS** | Nginx、Caddy 或 Traefik | 终止 HTTPS 并转发 WebSocket 升级请求（`/api/v1/ws/notifications`）。生产环境的 OIDC/SAML callback 必须使用。 |
| **构建工具链** *（若由源码构建）* | Rust（`>= 1.92`）、Node（`>= 22.22.3` / `24+` / `26+`）、`npm` | 使用预先构建的可执行文件或 Docker 镜像时不需要。 |

若你的托管 PostgreSQL 角色并非 superuser，可手动预先启用扩展功能：

```sql
CREATE EXTENSION IF NOT EXISTS ltree;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS btree_gist;
```

---

## 2. 方案 A：单一自包含可执行文件部署

### 2.1 由源码构建

```bash
# 1. 构建 Angular 正式版 bundle（于 release 编译时内嵌至 openhelm-server）
cd frontend
npm ci
npx ng build --configuration production
cd ..

# 2. 构建 stripped 的 release 可执行文件
cargo build --release --bin openhelm-server
```

产出的可执行文件位于 `target/release/openhelm-server`，执行期**不需要** `frontend/` 目录或 `migrations/` 目录。

### 2.2 设置与执行

创建 `/etc/openhelm/openhelm.env`（请替换所有 `<CHANGE_ME_...>` 占位符）：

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

启动时，`openhelm-server` 会自动：
1. 连接至 `DATABASE_URL` 并执行内嵌的 SQLx 迁移（`migrations/`）。
2. 若 `admin` 尚无任何凭证，于组织 `id = 1` 中初始化默认 `admin` 用户（使用 `OPENHELM_ADMIN_PASSWORD`）。
3. 提供内嵌的 Angular SPA、REST API（`/api/v1/*`）、SCIM 2.0（`/scim/v2/*`）、Swagger UI（`/swagger-ui`）、OpenAPI 规格（`/api-docs/openapi.json`）与 `/healthz`。

### 2.3 `systemd` unit 范例（`/etc/systemd/system/openhelm.service`）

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

## 3. 方案 B：精简 Docker 镜像（`< 80 MB`）

### 3.1 构建发行镜像

```bash
docker build -t openhelm:release .
docker images openhelm:release --format '{{.Repository}}:{{.Tag}} {{.Size}}'
```

多阶段 `Dockerfile` 会在 `node:24-alpine` 构建 Angular bundle、在 `rust:1-alpine` 编译并 strip `openhelm-server`，并只将 static/musl 可执行文件复制到 `alpine:latest`，以非特权用户 `openhelm`（`uid=10001`）执行。

### 3.2 生产环境 `docker-compose.prod.yml`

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

## 4. 环境变量参考

| 变数 | 默认值 | 说明 |
|---|---|---|
| `DATABASE_URL` | `postgres://openhelm:***@localhost:5432/openhelm` | PostgreSQL 17+ 连接 URI（**生产环境必须覆盖**）。 |
| `OPENHELM_LISTEN_ADDR` | `0.0.0.0:8080` | 要绑定的 TCP socket 位址。 |
| `OPENHELM_BASE_URL` | `http://localhost:8080` | 对外的公开 origin（用于 OIDC/SAML redirect/ACS URL 与 SCIM `meta.location`）。 |
| `OPENHELM_JWT_SECRET` | 开发环境后备值 | JWT 工作阶段的 HMAC 签章密钥（**生产环境请设置随机且 >= 32 bytes 的密钥**）。 |
| `OPENHELM_JWT_ISSUER` | `openhelm` | JWT `iss` claim 的值。 |
| `OPENHELM_JWT_TTL_SECS` | `86400` | JWT 工作阶段有效期（秒），即 24 小时。 |
| `OPENHELM_ADMIN_PASSWORD` | `OpenHelmAdmin123!` | 仅当 `user_credentials` 中没有 `admin` 的记录时，才会套用此初始 `admin` 密码。 |
| `OPENHELM_FILES_DIR` | `./files` | 附件存储目录（工作项目与 Wiki 页面）。 |
| `OPENHELM_MAX_ATTACHMENT_BYTES` | `52428800`（50 MiB） | 上传处理器强制执行的附件文件大小上限（上传路由的 HTTP body 上限为 100 MiB）。 |
| `OPENHELM_FRONTEND_DIR` | *（未设置 -> 使用内嵌）* | 选用：以文件系统目录覆盖 Angular 资源，取代 `rust-embed` bundle。 |
| `OPENHELM_PDF_FONT_PATH` | *（未设置 -> 使用内嵌）* | 选用：覆盖甘特图 PDF CJK 渲染所用的 `.ttf` 字体（默认使用内嵌的 `NotoSansHK-Regular.ttf`）。 |
| `RUST_LOG` | `info,openhelm_server=debug` | Tracing 过滤指令。 |

---

## 5. 反向代理与 TLS 设置

### Caddy（`Caddyfile`）

```caddyfile
pm.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Caddy 会自动协商 TLS、转发 `X-Forwarded-Proto` / `X-Forwarded-For`，并代理 `/api/v1/ws/notifications` 上的 WebSocket 连接。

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

## 6. 企业级认证与解耦的本地治理

> **关键治理不变量：** OIDC、LDAP/AD、SAML 2.0 与 SCIM 2.0 **只**管理身份验证与用户的 `active`/`locked` 状态。本地的 `groups`、`group_members`、部门／职称／员工编号标签、`org_memberships`（`supervisor_user_id`）、`project_memberships`、RBAC 角色与 `users.admin` 一律只在 OpenHelm 内部管理（`/admin/groups`、`/admin/org-memberships`、CSV 导入），**绝不**会被外部 IdP/LDAP/SCIM 同步覆盖或清除。

### 6.1 本地认证、TOTP 2FA 与个人访问权杖（PAT）
- 新增与更新的密码一律以 **Argon2id** 杂凑。迁移过来的旧版 `$2a$/$2b$` `bcrypt` 杂凑可于登录时透明验证。
- 用户可在 `/my/account` 注册 TOTP 2FA，并管理具作用域的 `oh_pat_` 个人访问权杖。

### 6.2 OIDC / OAuth 2.0
1. 开启 **Admin -> Auth Providers**（`/admin/auth-providers`），创建一个 `oidc` 提供者，填入 `slug`、`issuer_url`、`client_id`、`client_secret`，以及选用的 `scopes`（默认为 `["openid", "profile", "email"]`）。
2. 在你的 IdP 注册 Angular UI 的 callback URL：
   `${OPENHELM_BASE_URL}/auth/oidc/callback`
   *（选用：若直接通过 API 调用 `GET /api/v1/auth/oidc/<slug>/login` 而未传入 `redirect_uri`，后端会默认使用 `${OPENHELM_BASE_URL}/api/v1/auth/oidc/<slug>/callback`；如采用直接由 API 发起的流程，请同时注册该 URI。）*

### 6.3 LDAP / Active Directory
1. 在 `/admin/auth-providers` 创建一个 `ldap` 提供者。
2. 设置 `host`、`port`（例如 `ldaps` 用 `636`，`starttls`/`plain` 用 `389`）、`tls_mode`（`ldaps`、`starttls` 或 `plain`）、`verify_peer`（建议 `true`）、选用的 `tls_certificate_pem`、`bind_dn` / `account_password`、`base_dn`、`user_filter`（默认 `(uid={login})`）、属性对应（`attr_login`、`attr_firstname`、`attr_lastname`、`attr_mail`）以及 `onthefly_register`。

### 6.4 SAML 2.0 SP
1. 在 `/admin/auth-providers` 创建一个 `saml` 提供者，填入 `idp_sso_service_url`、`idp_cert`（X.509 PEM）、`want_assertions_signed: true`（强制）、选用的 `sp_entity_id` / `idp_entity_id` / `idp_slo_service_url` / `allowed_clock_drift_secs`（默认 `60`），以及属性对应（`attr_login`、`attr_mail`、`attr_firstname`、`attr_lastname`、`attr_uid`）。
2. 将以下 SP 端点提供给你的 SAML IdP：
   - **SP Metadata URL**：`${OPENHELM_BASE_URL}/api/v1/auth/saml/<slug>/metadata`
   - **ACS（Assertion Consumer Service）URL**：`${OPENHELM_BASE_URL}/api/v1/auth/saml/<slug>/acs`

### 6.5 SCIM 2.0 预置
1. 在 Admin UI 或通过 `POST /api/v1/admin/scim-clients` 创建 SCIM client token（`oh_scim_...`）。明文 bearer token 只会在创建／轮换时显示一次。
2. 设置你的 IdP SCIM 连接器：
   - **Base URL**：`${OPENHELM_BASE_URL}/scim/v2`
   - **端点**：`/Users`、`/Users/{id}`、`/ServiceProviderConfig`、`/ResourceTypes`、`/Schemas`
   - **认证**：`Authorization: Bearer ***

---

## 7. 健康检查、OpenAPI 与升级

- **健康检查**：`GET /healthz` 回传 `200 OK {"status":"ok","db":"ok"}`（若无法连接 PostgreSQL 则回传 `503 Service Unavailable`）。
- **API 参考**：互动式 Swagger UI 由 `/swagger-ui` 提供，OpenAPI 3.1 JSON 规格则位于 `/api-docs/openapi.json`。
- **升级**：
  1. 备份 PostgreSQL（`pg_dump -Fc openhelm > openhelm_backup.dump`）与 `OPENHELM_FILES_DIR`。
  2. 停止 `openhelm-server` / 容器。
  3. 替换 `openhelm-server` 可执行文件，或拉取新的 `openhelm:release` 镜像。
  4. 启动新版本（内嵌的 SQLx 迁移会在开机时自动执行），并确认 `GET /healthz` 回传 `200 OK`。
