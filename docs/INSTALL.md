# OpenHelm Production Installation & Operations Guide

**Languages:** English | [繁體中文（香港）](./zh-HK/INSTALL.md) | [简体中文](./zh-CN/INSTALL.md)

> New to OpenHelm? Start with the illustrated [User Guide](./user-guide/USER_GUIDE.md) — every screen, with screenshots.

OpenHelm is a 100% clean-room, AGPLv3 project management platform powered by **Rust** (`openhelm-server`), **PostgreSQL 17+**, and **Angular 22.3**.

Two self-contained production distribution options are provided:

1. **Single Self-Contained Binary (`openhelm-server`)** — embeds the production Angular SPA (`rust-embed`), all SQLx PostgreSQL migrations, and the `NotoSansHK-Regular.ttf` CJK font for Gantt PDF exports in a single executable.
2. **Minimal Multi-Stage Docker Image (`< 80 MB`)** — `node:24-alpine` -> `rust:1-alpine` -> `alpine:latest` runtime with zero OpenSSL or `libpq` runtime dependencies.

---

## 1. Prerequisites

| Component | Requirement | Notes |
|---|---|---|
| **PostgreSQL** | **17+** | Requires `ltree`, `pg_trgm`, and `btree_gist` extensions (created automatically by the initial migration if the DB role has extension privileges; otherwise pre-create as superuser). |
| **Attachment Storage** | Persistent writable directory | Configured via `OPENHELM_FILES_DIR` (default `./files`). Back up together with PostgreSQL. |
| **Reverse Proxy & TLS** | Nginx, Caddy, or Traefik | Terminates HTTPS and forwards WebSocket upgrades (`/api/v1/ws/notifications`). Required for production OIDC/SAML callbacks. |
| **Build Toolchain** *(if building from source)* | Rust (`>= 1.92`), Node (`>= 22.22.3` / `24+` / `26+`), `npm` | Not required when running the prebuilt binary or Docker image. |

Pre-enabling extensions manually (if your managed PostgreSQL role is non-superuser):

```sql
CREATE EXTENSION IF NOT EXISTS ltree;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS btree_gist;
```

---

## 2. Option A: Single Self-Contained Binary Deployment

### 2.1 Build from Source

```bash
# 1. Build Angular production bundle (embedded into openhelm-server at release compile time)
cd frontend
npm ci
npx ng build --configuration production
cd ..

# 2. Build stripped release binary
cargo build --release --bin openhelm-server
```

The resulting executable at `target/release/openhelm-server` requires **no** `frontend/` directory or `migrations/` directory at runtime.

### 2.2 Configure & Run

Create `/etc/openhelm/openhelm.env` (replace all `<CHANGE_ME_...>` placeholders):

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

On startup, `openhelm-server` automatically:
1. Connects to `DATABASE_URL` and executes embedded SQLx migrations (`migrations/`).
2. Bootstraps the default `admin` user in Organization `id = 1` if `admin` has no existing credential (using `OPENHELM_ADMIN_PASSWORD`).
3. Serves the embedded Angular SPA, REST API (`/api/v1/*`), SCIM 2.0 (`/scim/v2/*`), Swagger UI (`/swagger-ui`), OpenAPI spec (`/api-docs/openapi.json`), and `/healthz`.

### 2.3 Sample `systemd` Unit (`/etc/systemd/system/openhelm.service`)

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

## 3. Option B: Minimal Docker Image (`< 80 MB`)

### 3.1 Build the Release Image

```bash
docker build -t openhelm:release .
docker images openhelm:release --format '{{.Repository}}:{{.Tag}} {{.Size}}'
```

The multi-stage `Dockerfile` builds the Angular bundle in `node:24-alpine`, compiles and strips `openhelm-server` in `rust:1-alpine`, and copies only the static/musl binary into `alpine:latest` running as unprivileged user `openhelm` (`uid=10001`).

### 3.2 Production `docker-compose.prod.yml`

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

## 4. Environment Variable Reference

| Variable | Default | Description |
|---|---|---|
| `DATABASE_URL` | `postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm` | PostgreSQL 17+ connection URI (**must override in production**). |
| `OPENHELM_LISTEN_ADDR` | `0.0.0.0:8080` | TCP socket address to bind. |
| `OPENHELM_BASE_URL` | `http://localhost:8080` | Public external origin (used for OIDC/SAML redirect/ACS URLs and SCIM `meta.location`). |
| `OPENHELM_JWT_SECRET` | Dev fallback | HMAC signing secret for JWT sessions (**set random >= 32-byte secret in production**). |
| `OPENHELM_JWT_ISSUER` | `openhelm` | JWT `iss` claim value. |
| `OPENHELM_JWT_TTL_SECS` | `86400` | JWT session lifetime in seconds (24 hours). |
| `OPENHELM_ADMIN_PASSWORD` | `OpenHelmAdmin123!` | Initial `admin` password applied only when `user_credentials` has no record for `admin`. |
| `OPENHELM_FILES_DIR` | `./files` | Directory for attachment storage (Work Packages and Wiki pages). |
| `OPENHELM_MAX_ATTACHMENT_BYTES` | `52428800` (50 MiB) | Maximum attachment file size enforced by upload handlers (HTTP body limit on upload routes is 100 MiB). |
| `OPENHELM_FRONTEND_DIR` | *(unset -> embedded)* | Optional filesystem directory override for Angular assets instead of the `rust-embed` bundle. |
| `OPENHELM_PDF_FONT_PATH` | *(unset -> embedded)* | Optional `.ttf` font override for Gantt PDF CJK rendering (defaults to embedded `NotoSansHK-Regular.ttf`). |
| `RUST_LOG` | `info,openhelm_server=debug` | Tracing filter directive. |

---

## 5. Reverse Proxy & TLS Configuration

### Caddy (`Caddyfile`)

```caddyfile
pm.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Caddy automatically negotiates TLS, forwards `X-Forwarded-Proto` / `X-Forwarded-For`, and proxies WebSocket connections on `/api/v1/ws/notifications`.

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

## 6. Enterprise Authentication & Decoupled Local Governance

> **Critical Governance Invariant:** OIDC, LDAP/AD, SAML 2.0, and SCIM 2.0 manage **identity verification and user `active`/`locked` status ONLY**. Local `groups`, `group_members`, department/job-title/employee-code tags, `org_memberships` (`supervisor_user_id`), `project_memberships`, RBAC roles, and `users.admin` are exclusively managed inside OpenHelm (`/admin/groups`, `/admin/org-memberships`, CSV import) and are **never** overwritten or cleared by external IdP/LDAP/SCIM synchronization.

### 6.1 Local Auth, TOTP 2FA & Personal Access Tokens (PAT)
- New and updated passwords are hashed with **Argon2id**. Migrated legacy `$2a$/$2b$` `bcrypt` hashes verify transparently on login.
- Users can enroll TOTP 2FA and manage scoped `oh_pat_` Personal Access Tokens under `/my/account`.

### 6.2 OIDC / OAuth 2.0
1. Open **Admin -> Auth Providers** (`/admin/auth-providers`) and create an `oidc` provider with `slug`, `issuer_url`, `client_id`, `client_secret`, and optional `scopes` (defaults to `["openid", "profile", "email"]`).
2. Register the Angular UI callback URL in your IdP:
   `${OPENHELM_BASE_URL}/auth/oidc/callback`
   *(Optional: if calling `GET /api/v1/auth/oidc/<slug>/login` directly via API without passing `redirect_uri`, the backend defaults to `${OPENHELM_BASE_URL}/api/v1/auth/oidc/<slug>/callback`; register that URI as well if using direct API-initiated flows.)*

### 6.3 LDAP / Active Directory
1. Create an `ldap` provider under `/admin/auth-providers`.
2. Configure `host`, `port` (e.g., `636` for `ldaps`, `389` for `starttls`/`plain`), `tls_mode` (`ldaps`, `starttls`, or `plain`), `verify_peer` (`true` recommended), optional `tls_certificate_pem`, `bind_dn` / `account_password`, `base_dn`, `user_filter` (default `(uid={login})`), attribute mappings (`attr_login`, `attr_firstname`, `attr_lastname`, `attr_mail`), and `onthefly_register`.

### 6.4 SAML 2.0 SP
1. Create a `saml` provider under `/admin/auth-providers` with `idp_sso_service_url`, `idp_cert` (X.509 PEM), `want_assertions_signed: true` (enforced), optional `sp_entity_id` / `idp_entity_id` / `idp_slo_service_url` / `allowed_clock_drift_secs` (default `60`), and attribute mappings (`attr_login`, `attr_mail`, `attr_firstname`, `attr_lastname`, `attr_uid`).
2. Provide these SP endpoints to your SAML IdP:
   - **SP Metadata URL**: `${OPENHELM_BASE_URL}/api/v1/auth/saml/<slug>/metadata`
   - **ACS (Assertion Consumer Service) URL**: `${OPENHELM_BASE_URL}/api/v1/auth/saml/<slug>/acs`

### 6.5 SCIM 2.0 Provisioning
1. Create a SCIM client token (`oh_scim_...`) in Admin UI or via `POST /api/v1/admin/scim-clients`. The plaintext bearer token is displayed once at creation/rotation.
2. Configure your IdP SCIM connector:
   - **Base URL**: `${OPENHELM_BASE_URL}/scim/v2`
   - **Endpoints**: `/Users`, `/Users/{id}`, `/ServiceProviderConfig`, `/ResourceTypes`, `/Schemas`
   - **Auth**: `Authorization: Bearer oh_scim_<...>`

---

## 7. Healthchecks, OpenAPI & Upgrades

- **Healthcheck**: `GET /healthz` returns `200 OK {"status":"ok","db":"ok"}` (or `503 Service Unavailable` if PostgreSQL is unreachable).
- **API Reference**: Interactive Swagger UI is served at `/swagger-ui` and the OpenAPI 3.1 JSON specification at `/api-docs/openapi.json`.
- **Upgrading**:
  1. Back up PostgreSQL (`pg_dump -Fc openhelm > openhelm_backup.dump`) and `OPENHELM_FILES_DIR`.
  2. Stop `openhelm-server` / container.
  3. Replace the `openhelm-server` binary or pull the new `openhelm:release` image.
  4. Start the new version (embedded SQLx migrations execute automatically on boot) and confirm `GET /healthz` returns `200 OK`.
