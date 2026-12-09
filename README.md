# OpenHelm

A 100% clean-room, AGPLv3-licensed enterprise project management platform built from scratch in **Rust** (Axum + SQLx + SeaQuery + PostgreSQL 17+) and **Angular 21+**.

## Core Capabilities (M1.1 Foundation)

- **Dual-Mode Multi-Tenancy (`org_id`)**: Every core PostgreSQL 17+ table carries `org_id` isolation, with default organization (`id = 1`, `slug = 'default'`) for single-node self-hosted deployments.
- **Hierarchical & Spatial/JSONB Storage**: `ltree` project/work-package trees, `JSONB` dynamic custom fields, `pg_trgm` trigram search, and `tstzrange` + GiST exclusion constraints on audit journals.
- **Enterprise Auth v1**:
  - Local auth verifying both legacy `$2a$/$2b$` `bcrypt` hashes and `Argon2id` hashes (all new passwords hashed with `Argon2id`).
  - JWT sessions with `revoked_tokens` logout revocation.
  - 2FA TOTP (`totp-rs`) setup, verification, and replay-protected challenge.
  - Personal Access Tokens (`oh_pat_` prefix, SHA-256 hashed at rest).
  - OIDC / OAuth 2.0 Authorization Code + PKCE (`S256`) + JWKS signature verification.
  - LDAP / AD bind + RFC 4515 escaped filter search over `rustls`.
- **Decoupled Local Org Governance**: External OIDC/LDAP providers authenticate identity and account status ONLY — they never overwrite or clear local `groups`, `group_members`, `org_memberships` (department, job title, supervisor), or RBAC roles.
- **Status Gate Approval Engine (Schema & Core Domain)**: Multi-step workflow approval gates (`workflow_approval_gates` / `workflow_approval_steps`), project supervisor overrides, time-bounded `approval_delegations`, and immutable journal audit trails.

## Workspace Layout

| Crate | Purpose |
|---|---|
| `crates/openhelm-core` | Clean-room domain models, ID newtypes, `CoreError`, RBAC evaluator, Status Gate state machine |
| `crates/openhelm-db` | PostgreSQL 17+ pool, SQLx migrations, SeaQuery builders, tenant-scoped (`org_id`) repositories |
| `crates/openhelm-auth` | Argon2id/Bcrypt, JWT, TOTP, PAT, OIDC PKCE/JWKS, LDAP `rustls`, governance guardrails |
| `crates/openhelm-server` | Axum 0.8 + Utoipa 5.5 OpenAPI HTTP server (`/healthz`, `/api/v1/auth/*`, `/api/v1/admin/*`, `/swagger-ui`) |
| `crates/openhelm-migrate` | Legacy OpenProject PG + `files/` migrator CLI (M1.1 CLI stub; full pipeline in M1.3) |

## Quickstart

```bash
cp .env.example .env
docker compose up -d
./fixtures/mock-ldap/seed_lldap.sh
sqlx migrate run
cargo run -p openhelm-server
```

Default admin credentials on initial bootstrap:
- Login: `admin`
- Password: value of `OPENHELM_ADMIN_PASSWORD` (defaults to `OpenHelmAdmin123!`)

OpenAPI docs: `http://localhost:8080/swagger-ui`  
Health check: `http://localhost:8080/healthz`

## License

GNU Affero General Public License v3.0 (`AGPL-3.0-only`). See [LICENSE](./LICENSE).
