# OpenHelm — 5-Minute Demo

### 五分鐘睇晒 OpenHelm 最強嘅嘢：審批、Gantt、Agile、企業登入。

This script takes you from a fresh clone to the four moments that make OpenHelm different. Total time: about five minutes once the stack is up. No sample data to invent — every step uses what ships in the repo.

---

## 0. Start it (1 minute)

```bash
git clone https://github.com/sp990063/openhelm.git
cd openhelm
cp .env.example .env        # set OPENHELM_ADMIN_PASSWORD and secrets first
docker compose up -d        # PostgreSQL 17 + mock OIDC / LDAP / SAML
./fixtures/mock-ldap/seed_lldap.sh
cd frontend && npm ci && npx ng build --configuration production && cd ..
set -a; source .env; set +a
cargo run -p openhelm-server
```

Open <http://localhost:8080/> and sign in as `admin` with the password from your `.env`. Migrations and admin bootstrap run automatically on first start.

> Production note: this compose stack is for evaluation. Real deployments use the single `openhelm-server` binary or the < 80 MB Docker image — see the [Install Guide](../INSTALL.md).

![Sign-in](../../user-guide/images/en/01-login.jpg)

## 1. The approval engine nobody else gives you free (1 minute)

Open a work package and go to its **Approvals** tab.

- Multi-step **Status Gate** workflow: work cannot change status until each gate is approved.
- Approvers can **delegate** for a bounded period (leave cover without sharing passwords).
- Rejection **requires a reason** and routes the item back to a defined status.
- Every decision lands in an **immutable journal** — who, when, why.

This is the feature that usually lives in a paid tier or a separate BPM tool. In OpenHelm it is core.

![Status Gate approvals](../../user-guide/images/en/13-wp-detail-approvals.jpg)

## 2. Gantt that behaves like a planning tool (1 minute)

Open the project **Gantt** view.

- Drag bars to reschedule; dependency arrows (`blocks`, `precedes`, `follows`) move with you.
- Switch between auto and manual scheduling per item.
- Save a **baseline** and compare against history — baselines are journal-backed and free, not an add-on.
- Export a **CJK-ready PDF** (Noto Sans HK embedded) for the steering committee.

![Gantt chart](../../user-guide/images/en/14-gantt.jpg)

## 3. Agile without a second tool (1 minute)

Open **Boards** and **Backlogs**.

- Kanban boards with 6 column modes, including WIP-aware status boards.
- Backlogs with **multiple active sprints** and burndown.
- The same work packages appear in Gantt, boards, calendar and team planner — one source of truth, four lenses.

![Agile boards](../../user-guide/images/en/15-boards.jpg)

![Backlogs and sprints](../../user-guide/images/en/18-backlogs.jpg)

## 4. Enterprise identity, governance intact (1 minute)

Go to **Administration → Authentication providers**. The evaluation stack already includes mock OIDC, LDAP and SAML servers, so you can try real sign-in flows immediately.

- **OIDC / OAuth 2.0** (Authorization Code + PKCE), **LDAP/AD**, **SAML 2.0**, **SCIM 2.0** provisioning, **TOTP 2FA**, scoped **personal access tokens**.
- The governance invariant to remember: external providers authenticate and activate/lock users **only**. They never overwrite local groups, department tags, job titles, supervisors or project permissions. Your org chart stays yours.

![Authentication providers](../../user-guide/images/en/34-admin-auth-providers.jpg)

## Bonus stops if you have two more minutes

- **My Page & notifications** — personal dashboard and real-time WebSocket updates.
- **Wiki** — tree pages, Markdown, `#1234` work-package macros, revision diff.
- **Time & costs** — timer, cost types, effective-dated hourly rates.
- **API** — full OpenAPI at <http://localhost:8080/swagger-ui>.
- **Performance** — run the 100k work-package harness in `tests/benchmark/` on your own hardware.

![My Page](../../user-guide/images/zh-HK/02-my-page.jpg)

---

## What you just saw

| Moment | Why it matters |
|---|---|
| Status Gate approvals | Audit-grade workflow without a BPM licence |
| Gantt + baselines + CJK PDF | Planning and reporting in one place, in your language |
| Boards, backlogs, sprints | Agile teams and waterfall programmes on the same data |
| OIDC/LDAP/SAML/SCIM + governance invariant | Enterprise identity without surrendering your org structure |
| One binary, < 80 MB Docker image | Deploy, back up and upgrade like it is 2026 |

**Next step:** read the [Install Guide](../INSTALL.md) for production deployment, or the [Migration Runbook](../MIGRATION.md) if you are moving from a legacy system — the migrator supports `--dry-run` and SHA-256 attachment verification, so you can rehearse the move before you commit to it.
