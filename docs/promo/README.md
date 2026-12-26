# OpenHelm

### Enterprise project management. One binary. Your data stays yours.

**OIDC · LDAP/AD · SAML · SCIM · approval workflows · Gantt · Agile boards — built in, not sold separately.**

OpenHelm is a self-hosted project management platform for organisations that need enterprise control without enterprise per-seat licensing. Deploy a single embedded binary (or a Docker image under 80 MB), connect your existing identity provider, and run projects, approvals, scheduling and reporting on infrastructure you own.

繁體中文（香港）原生支援 · English / zh-HK / zh-CN documentation

![Gantt chart with dependencies and baselines](../../user-guide/images/en/14-gantt.jpg)

---

## Why teams switch to OpenHelm

| Pain today | OpenHelm answer |
|---|---|
| Per-seat fees grow with every hire | AGPL-3.0 open source. Run it for 10 people or 10,000 — the licence cost is the same: zero. |
| SSO, LDAP, SAML and SCIM locked behind an "Enterprise" tier | All four are in the box, alongside TOTP 2FA and scoped personal access tokens. |
| Project data living in someone else's cloud | Fully self-hosted. One binary plus PostgreSQL 17. Your data never leaves your network. |
| Heavyweight stack to install and patch | A single `openhelm-server` binary with the web UI, migrations and PDF fonts embedded. Docker image < 80 MB. |
| Approvals handled by email and spreadsheets | A built-in multi-step **Status Gate** approval engine with delegation, mandatory rejection reasons and an immutable audit trail. |
| Identity sync overwriting your org chart | A strict governance invariant: external IdPs authenticate users only — they never overwrite local groups, job titles, supervisors or project RBAC. |
| Migrating off a legacy system feels risky | A dedicated migrator CLI with `--dry-run`, SHA-256 attachment verification and explicit skip reporting. |

## See it in action

| Work packages | Agile boards |
|---|---|
| ![Work packages](../../user-guide/images/en/07-work-packages.jpg) | ![Agile boards](../../user-guide/images/en/15-boards.jpg) |

| Status Gate approvals | Team planner |
|---|---|
| ![Approvals](../../user-guide/images/en/13-wp-detail-approvals.jpg) | ![Team planner](../../user-guide/images/en/20-team-planner.jpg) |

Full illustrated tour (88 screenshots, EN + zh-HK): [User Guide](../user-guide/USER_GUIDE.md) · Printable A4 leaflet: [EN](../leaflet/leaflet.en.pdf) / [繁體中文](../leaflet/leaflet.zh-HK.pdf)

## Everything a project office needs

- **Projects & work packages** — hierarchical subprojects, 8 relation types (`blocks`, `precedes`, `duplicates`, …), custom fields, custom actions, bulk edit, saved queries, watchers and real-time notifications.
- **Status Gate approvals** — multi-step gates, supervisor overrides, time-bounded delegation, rejection routed back to a defined status, every step journalled.
- **Visual scheduling** — drag-and-drop Gantt with dependency arrows, auto/manual scheduling and free historical baselines; calendar and team planner with working days and holidays.
- **Agile delivery** — Kanban boards (6 column modes), backlogs, multiple active sprints and burndown.
- **Knowledge & reporting** — tree wiki with Markdown, revisions and diff; time & cost tracking with effective-dated rates; CSV / XLSX / CJK-ready Gantt PDF exports.
- **Enterprise identity** — local accounts (Argon2id), OIDC/OAuth 2.0 with PKCE, LDAP/AD, SAML 2.0, SCIM 2.0 provisioning, TOTP 2FA, scoped API tokens.
- **Multi-tenancy when you need it** — every core table is organisation-scoped (`org_id`); run single-organisation self-hosting today, multi-org tomorrow.
- **Bilingual by design** — 繁體中文（香港）and English UI, documentation in EN / zh-HK / zh-CN, and CJK fonts embedded for PDF export.

## Try it in five minutes

```bash
git clone https://github.com/sp990063/openhelm.git
cd openhelm
cp .env.example .env        # set your own passwords / JWT secret first
docker compose up -d        # PostgreSQL + mock OIDC/LDAP/SAML for evaluation
cd frontend && npm ci && npx ng build --configuration production && cd ..
set -a; source .env; set +a
cargo run -p openhelm-server
```

Open <http://localhost:8080/> and sign in as `admin` with the password you set in `.env`.

Want the guided version? Follow the **[5-minute demo script](./DEMO.md)** — approvals, Gantt, boards and identity, in the order that shows OpenHelm at its best.

For production, deploy the single binary or the < 80 MB Docker image behind your reverse proxy: [Installation & Operations Guide](../INSTALL.md).

## Built for the long run

- **Rust** (Axum + SQLx) backend and **Angular** frontend — fast, memory-safe, boring to operate.
- **PostgreSQL 17** doing what it does best: `ltree` hierarchies, `JSONB` custom fields, trigram search, exclusion constraints on the audit journal.
- **OpenAPI** out of the box (`/swagger-ui`), so your other systems can integrate from day one.
- **100k work-package benchmark harness** included (`tests/benchmark/`) — verify performance on your own hardware instead of trusting a brochure.
- **100% clean-room** implementation under **AGPL-3.0**. Self-host it internally with confidence; the source is yours to audit.

## Who OpenHelm is for

- Government departments and public bodies that need data residency and Traditional Chinese (Hong Kong) support.
- Enterprises tired of per-seat pricing for SSO and approval workflows.
- IT teams that want one binary to deploy, back up and upgrade — not a fleet of services.
- Organisations migrating from a legacy project system that need a verifiable, dry-runnable migration path.

---

**Download OpenHelm, run the demo, and see how much enterprise project management you can get from a single binary.**

[5-minute demo](./DEMO.md) · [User Guide](../user-guide/USER_GUIDE.md) · [Install Guide](../INSTALL.md) · [Migration Runbook](../MIGRATION.md)
