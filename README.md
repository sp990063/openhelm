# OpenHelm

**Enterprise project management. One binary. Your data stays yours.**
**企業專案管理，一個 binary，數據完全屬於你。**

Self-hosted project management with Gantt, agile boards, team planner and a
built-in multi-step approval engine — **no per-seat fees, no paid feature
walls**. SSO/LDAP/SAML/SCIM, baselines and approvals are in the free AGPL
edition, not locked behind an Enterprise tier.

![Gantt chart](docs/user-guide/images/en/14-gantt.png)

- **Try it in 5 minutes**: `docker compose up -d` — see [Quickstart](#quickstart-development-stack) and the [5-minute demo](docs/promo/DEMO.md)
- **No per-seat pricing**: deploy once, unlimited users. 100 people cost the same as 10.
- **Data residency**: runs on your server or private cloud; nothing leaves your network.
- **Approval audit trail**: Status Gate multi-step approvals with delegation, mandatory rejection reasons and immutable journals.
- **繁體中文原生**: native zh-HK + English UI, CJK Gantt PDF export.

**Languages:** English | [繁體中文（香港）](./docs/zh-HK/README.md) | [简体中文](./docs/zh-CN/README.md)

---

A 100% clean-room, AGPLv3-licensed enterprise project management platform built from scratch in **Rust** (Axum 0.8 + SQLx 0.8 + SeaQuery + PostgreSQL 17+) and **Angular 22.3** (Zoneless Signals + Optimus UI (MIT) + Tailwind v4 + Angular CDK + Transloco `zh-HK`/`en`).

## Core Capabilities

- **Dual-Mode Multi-Tenancy (`org_id`) & PostgreSQL 17+ Storage**: Every core table carries `org_id` isolation (with default org `id = 1`, `slug = 'default'` for single-node self-hosting), `ltree` hierarchical projects & work-package trees, `JSONB` dynamic custom fields, `pg_trgm` trigram search, and `tstzrange` + GiST exclusion constraints on audit journals.
- **Enterprise Auth & Decoupled Local Org Governance**:
  - Local auth verifying legacy `$2a$/$2b$` `bcrypt` hashes and `Argon2id` hashes (all new/updated passwords hashed with `Argon2id`), JWT sessions with `revoked_tokens`, TOTP 2FA (`totp-rs`), and scoped Personal Access Tokens (`oh_pat_`).
  - OIDC / OAuth 2.0 (Authorization Code + PKCE `S256` + JWKS), LDAP / AD (`rustls`), SAML 2.0 SP (`xml-sec` + `roxmltree`), and SCIM 2.0 (`/scim/v2/Users` with `oh_scim_` bearer tokens).
  - **Strict Governance Invariant**: External OIDC/LDAP/SAML/SCIM providers handle authentication and user `active`/`locked` status ONLY — they never overwrite or clear local `groups`, `group_members`, `org_memberships` (department tags, job title, `supervisor_user_id`), or RBAC `project_memberships`.
- **Projects, Work Packages & Original Status Gate Approval Engine**:
  - Projects (`ltree` subprojects, per-project module toggles, RBAC), Work Packages (`#id`), 8 relation types (`blocks`/`precedes`/`follows`/`relates`/`duplicates`/`includes`/`requires`/`partof`), Custom Fields (`JSONB`), Custom Actions, Bulk Edit, Internal Comments (`restricted`), full Journals, Watchers & real-time WebSocket notifications, Saved Queries, and Split-screen CDK Virtual Scroll tree table.
  - Multi-step **Status Gate** workflow approval engine (`workflow_approval_gates` / `workflow_approval_steps`), project supervisor overrides, time-bounded `approval_delegations`, mandatory rejection reason -> `reject_to_status_id`, and immutable journal audit trails.
- **Visual Scheduling, Agile, Knowledge & Reporting**:
  - Interactive **Gantt Chart** (drag scheduling, dependency arrows, auto/manual scheduling, free historical journal-backed **Baselines**), **Agile Boards (Kanban)** (all 6 column modes), **Backlogs & Multi-Active Sprints + Burndown**, **Calendar & Team Planner** (working days & holidays), **Wiki** (tree pages, GFM Markdown, `#1234` macros, revisions/diff, attachments), **Time & Costs** (timer, cost types, effective-dated hourly rates, reporting), customizable **Project Overview & My Page** dashboards, and **CSV / XLSX / CJK Gantt PDF** exports.
- **Self-Contained Release Packaging**:
  - Single embedded `openhelm-server` binary (`rust-embed` Angular SPA + embedded SQLx migrations + embedded `NotoSansHK-Regular.ttf` PDF font) and `< 80 MB` multi-stage `alpine:latest` Docker image.

## Workspace Layout

| Path | Purpose |
|---|---|
| `crates/openhelm-core` | Clean-room domain models, ID newtypes, `CoreError`, RBAC evaluator, Status Gate state machine, scheduling/burndown rules, custom actions |
| `crates/openhelm-db` | PostgreSQL 17+ pool, embedded SQLx migrations, SeaQuery builders, tenant-scoped (`org_id`) repositories & `WorkPackageQueryEngine` |
| `crates/openhelm-auth` | Argon2id/Bcrypt, JWT, TOTP, PAT (`oh_pat_`), OIDC PKCE/JWKS, LDAP `rustls`, SAML 2.0 SP (`xml-sec` + `roxmltree`), SCIM 2.0 (`oh_scim_` tokens, filter/patch parser), governance guardrails |
| `crates/openhelm-server` | Axum 0.8 + Utoipa 5.5 OpenAPI HTTP/WS server (`/healthz`, `/api/v1/*`, `/scim/v2/*`, `/swagger-ui`, `/api-docs/openapi.json`), CSV/XLSX/Gantt PDF exports, embedded Angular SPA (`rust-embed`) |
| `crates/openhelm-migrate` | Direct legacy PostgreSQL + `files/` migrator CLI (`--dry-run`, `UNNEST` batching, SHA-256 attachment verification, sequence calibration, `bcrypt` preservation, explicit out-of-scope skip reporting) |
| `frontend/` | Angular 22.3 Zoneless Signals + Optimus UI (MIT) + Tailwind v4 + Angular CDK + Transloco (`zh-HK` / `en`) SPA |

## Quickstart (Development Stack)

```bash
cp .env.example .env
# Edit .env with your local passwords/JWT secret before starting
docker compose up -d          # Starts postgres, legacy-pg, mock-oidc, mock-ldap, mock-saml
./fixtures/mock-ldap/seed_lldap.sh

# Build Angular SPA (embedded into release binary; also served from frontend/dist/openhelm/browser in dev)
cd frontend && npm ci && npx ng build --configuration production && cd ..

# Run server (export .env first; executes embedded SQLx migrations and admin bootstrap automatically on startup)
set -a; source .env; set +a
cargo run -p openhelm-server
```

Default admin credentials on initial bootstrap:
- Login: `admin`
- Password: value of `OPENHELM_ADMIN_PASSWORD`. If unset, a one-time random password is generated and printed once in the server log on first bootstrap — there is no default password.

Endpoints:
- Web UI: `http://localhost:8080/`
- OpenAPI Swagger UI: `http://localhost:8080/swagger-ui`
- OpenAPI JSON Spec: `http://localhost:8080/api-docs/openapi.json`
- Health check: `http://localhost:8080/healthz`

## Documentation

- [Production Installation & Operations Guide (`docs/INSTALL.md`)](./docs/INSTALL.md) — Single-binary & `< 80 MB` Docker deployment, reverse proxy/TLS, OIDC/LDAP/SAML/SCIM setup, upgrades
- [User Guide (`docs/user-guide/USER_GUIDE.md`)](./docs/user-guide/USER_GUIDE.md) — Illustrated tour of every screen: sign-in, work packages, status-gate approvals, Gantt, boards, backlogs, wiki, time & costs, administration
- [Leaflet (`docs/leaflet/`)](./docs/leaflet/) — Printable A4 one-page leaflet (PDF + PNG) in English and 繁體中文（香港）
- [Legacy Migration Runbook (`docs/MIGRATION.md`)](./docs/MIGRATION.md) — Operator guide for `openhelm-migrate` (`--dry-run`, SHA-256 verification, sequence calibration, skipped out-of-scope tables)
- 100k Work Packages benchmark harness (`tests/benchmark/`: `run_benchmark.sh`, `seed_100k.sql`, `bench.mjs`) — synthetic 100k WP latency/throughput harness with PostgreSQL 17+ query optimizations
- 中文文件（Chinese documentation）: [繁體中文（香港）](./docs/zh-HK/README.md) · [简体中文](./docs/zh-CN/README.md) — full `README` / `INSTALL` / `MIGRATION` translations

## License

GNU Affero General Public License v3.0 (`AGPL-3.0-only`). See [LICENSE](./LICENSE).
