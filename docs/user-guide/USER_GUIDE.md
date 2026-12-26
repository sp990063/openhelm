# OpenHelm — User Guide

**Languages:** English | [繁體中文（香港）](../zh-HK/USER_GUIDE.md)

> Every screenshot in this guide is a real screen of OpenHelm, captured from the bundled demo dataset
> (*Apollo Platform Modernisation* — 3 projects, 31 work packages, 2 boards, 4 wiki pages, 6 time entries).
> Screenshots exist in English and in 繁體中文（香港）; the language switch in the top bar toggles the whole UI.

---

## Contents

1. [What OpenHelm is](#1-what-openhelm-is)
2. [Signing in](#2-signing-in)
3. [Finding your way around](#3-finding-your-way-around)
4. [My Page — your daily dashboard](#4-my-page--your-daily-dashboard)
5. [Projects](#5-projects)
6. [Work packages](#6-work-packages)
7. [Status gate approvals](#7-status-gate-approvals)
8. [Gantt chart](#8-gantt-chart)
9. [Boards](#9-boards)
10. [Backlogs and sprints](#10-backlogs-and-sprints)
11. [Calendar and Team Planner](#11-calendar-and-team-planner)
12. [Wiki](#12-wiki)
13. [Time and costs](#13-time-and-costs)
14. [Notifications](#14-notifications)
15. [Your account and security](#15-your-account-and-security)
16. [Project settings](#16-project-settings)
17. [Administration](#17-administration)
18. [Roles and permissions](#18-roles-and-permissions)
19. [Data migration from a legacy system](#19-data-migration-from-a-legacy-system)
20. [Scope boundaries — what OpenHelm deliberately does not do](#20-scope-boundaries--what-openhelm-deliberately-does-not-do)
21. [FAQ and troubleshooting](#21-faq-and-troubleshooting)
22. [Where to learn more](#22-where-to-learn-more)
23. [How these screenshots were generated](#23-how-these-screenshots-were-generated)

---

## 1. What OpenHelm is

OpenHelm is a self-hosted project management platform: **Rust** workspace (`openhelm-server`, `openhelm-migrate`,
`openhelm-db`, `openhelm-auth`, `openhelm-core`), **PostgreSQL 17+** and an **Angular 22** frontend. It ships as a
single self-contained binary or a `< 80 MB` Docker image, and its interface is bilingual
(English / 繁體中文（香港）) with a one-click switch.

Eight modules are available per project and can be enabled or disabled independently in **Project Settings → Modules**:

| Module | What it gives you |
|---|---|
| Work Packages | The core tracker: types, statuses, priorities, hierarchy, filters, exports |
| Gantt Chart | Timeline with drag-to-reschedule and resize, dependency arrows, as-of baseline comparison, PDF export |
| Boards | Kanban with seven grouping modes, WIP limits and drag-and-drop |
| Backlogs | Sprint planning: buckets, story points, multi active sprints, burndown chart |
| Calendar | Work packages placed on a month grid by start/due date |
| Team Planner | Who is working on what, week by week |
| Wiki | GFM pages, revisions with diff, attachments, `#1234` references |
| Time & Costs | Time and cost logging, hourly rates, report and CSV/XLSX export |

Everything is organised by organisation (`org_id`), so one deployment can serve several tenants while keeping
projects, users and approval chains separate.

---

## 2. Signing in

![Sign-in screen](images/en/01-login.jpg)

1. Open the deployment URL (for example `https://pm.example.com`).
2. Enter your **login** and **password**, then press **Sign in**.
3. If your account has TOTP two-factor enabled, the form asks for the 6-digit code in the same step.

**Single sign-on.** When an administrator has configured an identity provider, additional buttons appear below the
local form (OIDC / OAuth 2.0, SAML 2.0). Both paths end in the same session; the directory is only used for
*authentication* and for enabling/disabling accounts.

**First run.** A fresh installation creates one administrator account (`admin`) with the password from
`OPENHELM_ADMIN_PASSWORD` (documented default in `docs/INSTALL.md`). Change it immediately:
*My Account → change password*, then enable 2FA.

**Lost session?** Sessions are JWT based and expire (`OPENHELM_JWT_TTL_SECS`). When the token expires you are
returned to the sign-in screen; nothing you typed into a form is saved, so finish long edits before leaving the
machine.

---

## 3. Finding your way around

![My Page](images/en/02-my-page.jpg)

**Top bar**

| Element | What it does |
|---|---|
| ☰ | Collapse/expand the sidebar |
| OpenHelm logo | Return to My Page |
| **Select a project** picker | Jump straight into a project's Overview; lists every project you are a member of |
| Search box (`Search #id or subject…`) | Global work package search — type `#1234` for an exact ID, or any words from the subject |
| **+** | Quick create a work package without leaving the page you are on |
| 🔔 Bell with a counter | Notifications; click to open the notification list |
| **English / 繁體中文** | Language switch. The choice is stored on your account and applies to every device |
| Your avatar / login | Sign out, open My Page or Account & Security |

**Sidebar — workspace scope** (no project selected)

*My Page · Projects · Work Packages · Gantt Chart · Boards · Calendar · Team Planner · Time & Costs ·
Notifications · Administration*

**Sidebar — inside a project**

*Overview · Work Packages · Gantt Chart · Boards · Backlogs · Calendar · Team Planner · Wiki · Time & Costs ·
Project Settings*, plus **← Back to Workspace** at the top. Only modules enabled for that project appear.

**Global workspaces.** *Work Packages*, *Gantt Chart*, *Boards*, *Calendar*, *Team Planner* and *Time & Costs*
also exist at workspace level — they show the same views across every project you can see, which is how you
answer "what is assigned to me across all projects?".

---

## 4. My Page — your daily dashboard

![My Page with pending approvals](images/en/02-my-page.jpg)

My Page is the landing page and it is your approval inbox.

| Widget | Contents |
|---|---|
| **Pending My Approval** | Every work package waiting for *your* decision, with the gate name, the transition (`In progress → Closed`) and an inline **reason / comment** field plus **Approve** and **Reject** buttons |
| **My Work Packages** | Work packages assigned to you or for which you are responsible |
| **Recent Notifications** | The latest notification lines, with a *View all notifications* link |

* **Approve** advances the approval chain. If the gate has a second step, the work package moves on to that
  approver and you will see it disappear from your list.
* **Reject** requires a reason. The reason is written into the journal, the work package returns to the gate's
  "reject to" status, and the author is notified.
* **Customize** opens the dashboard grid editor: choose the column and row count and which widgets sit where.
  The layout is stored per user (and per project for the project Overview).

A supervisor's view of the same page, after one of their team submitted a work package:

![Supervisor view of My Page](images/en/43-maya-my-page.jpg)

> The pending item shows **no Approve button** when the work package is not yet at your step, and shows the
> delegation marker when the named approver is on leave and has delegated to you.

---

## 5. Projects

### 5.1 The project list

![Projects list](images/en/05-projects.jpg)

*Projects* lists every project you are a member of with its identifier, name, status and module badges.
**New project** asks for a name, an identifier (lower case, dashes — used in URLs such as
`/projects/apollo-platform/overview`), a description and the modules to enable.

### 5.2 Project overview

![Project overview](images/en/06-project-overview.jpg)

The Overview is the project's home page: description, sub-projects, the list of enabled modules, project status
(public or private) and a **Work Packages Overview** widget that counts open and closed work packages.

* **Customize** rearranges the override widgets for everybody who opens this project.
* **Work Packages** and **Project Settings** shortcuts sit in the header.
* Sub-projects appear under **SUBPROJECTS** and inherit nothing automatically — memberships, modules and boards
  are configured per project.

---

## 6. Work packages

### 6.1 The list

![Work package list](images/en/07-work-packages.jpg)

The toolbar, left to right:

| Control | Notes |
|---|---|
| **Filter by #id or text (Enter)…** | Free text, `#1234` exact match, or a saved query |
| **Filters** | Structured conditions on type, status, priority, assignee, dates, versions, custom fields |
| Group-by dropdown (`(None)`) | Group the list by status, assignee, version, priority, type or a custom field |
| **Hierarchy** checkbox | Show parent/child tree indentation with expand/collapse |
| **Show sums** | Adds a totals row for estimated hours, story points and progress |
| **Export CSV** / **Export Excel (XLSX)** | Exports exactly the rows and columns you are looking at |
| **Saved Queries** / **Save Query** | Store the current filter + sort + columns for yourself (or share it) |
| **+ Create** | New work package in this project |

Row behaviour:

* **Status**, **Priority** and **Assignee** are inline dropdowns. Change one and the change is saved at once,
  journaled, and (for status) validated against the workflow matrix and status gates.
* Click the subject or the `#ID` link to open the split-screen detail panel.
* The counter at the top right (`26 / 26`) shows how many rows match versus the total.

### 6.2 The detail panel — six tabs

![Work package detail — overview](images/en/08-wp-detail-overview.jpg)

Selecting a row opens a split screen: the list stays on the left, the work package opens on the right.
The header shows `#ID`, type, project, an editable subject and a status dropdown.

| Tab | What it shows |
|---|---|
| **Overview** | Type, priority, assignee, responsible, version, category, dates, estimated/remaining hours, done %, story points, parent, manual scheduling, description (GFM) |
| **Activity** | The journal: field changes, comments, approvals and who did what, in order |
| **Relations** | Blocks, is blocked by, precedes, follows, relates, duplicates — plus the lag in days |
| **Watchers** | Who gets notified about this work package; add and remove people |
| **Files** | Attachments with size, type, SHA-256 digest and download links |
| **Approvals** | The approval chain for this work package: gate, steps, approver, decision, reason, timestamps |

Activity:

![Activity tab](images/en/09-wp-detail-activity.jpg)

Relations:

![Relations tab](images/en/10-wp-detail-relations.jpg)

Watchers:

![Watchers tab](images/en/11-wp-detail-watchers.jpg)

Files:

![Files tab](images/en/12-wp-detail-files.jpg)

Approvals:

![Approvals tab](images/en/13-wp-detail-approvals.jpg)

### 6.3 Descriptions, references and attachments

* Descriptions and comments are **GFM Markdown**: headings, lists, tables, code fences, task lists.
* Writing `#1234` in a description, comment or wiki page links to that work package; the wiki renderer
  resolves the references (`resolve-macros`) so a renamed project does not break the link.
* Files can be attached to work packages and wiki pages. The stored digest is SHA-256, and attachments are
  written under `OPENHELM_FILES_DIR` (default `./files`) — back that directory up together with PostgreSQL.
* The maximum attachment size is governed by `OPENHELM_MAX_ATTACHMENT_BYTES` (50 MiB by default).

---

## 7. Status gate approvals

This is the feature that separates OpenHelm from a plain tracker: **closing work can require named approvals**,
resolved from your organisation chart, not from a hard-coded role.

### 7.1 How a gate is defined (administrator)

*Administration → Workflows & Status Gates* has two tabs:

* **Transition Matrix** — for a work package type and role, tick which status → status moves are allowed.
  `Asg` (assignee only) and `Aut` (author only) narrow a transition further.
* **Status Gate Approval Designer** — for a type and a transition (for example Task: *In progress → Closed*),
  define one or more ordered steps and the status to fall back to on rejection.

Approver kinds available for a step:

| Approver kind | Resolves to |
|---|---|
| `submitter_supervisor` | The direct supervisor of the person who requested the approval, from *Org Memberships* |
| `assignee_supervisor` | The direct supervisor of the assignee |
| `project_supervisor` | The project-level supervisor override, falling back to the organisation supervisor |
| `project_role` | Everyone holding a given project role (for example *Project admin*) |
| `specific_user` | One named person |

### 7.2 Requesting, approving, rejecting

1. An author changes the status of a work package to **Pending approval** (or a transition that has a gate).
2. OpenHelm creates an approval request and notifies the first-step approver. The work package shows
   *Pending approval* in every list, board and Gantt.
3. The approver opens **My Page** (or the **Approvals** tab) and chooses **Approve** or **Reject**.
   * Approving a multi-step gate advances to the next step; the last approval applies the target status.
   * Rejecting **requires a reason**; the reason is stored in the journal and the work package moves to the
     gate's *reject to* status (usually *Rejected*).
4. Every decision is append-only: the approval chain is never rewritten, and the related journal entries carry
   the actor, the timestamp and the reason.

### 7.3 Delegation (leave cover)

*Administration → Approval Delegations* lets an approver hand their approval duty to another person for a date
range (for example year-end leave). While the delegation is active:

* the delegate sees the pending item on **My Page**,
* the item is marked as delegated, and the journal records both the delegate and the original approver.

![Approval delegations](images/en/32-admin-approval-delegations.jpg)

---

## 8. Gantt chart

![Gantt chart](images/en/14-gantt.jpg)

| Control | Notes |
|---|---|
| **Day / Week / Month / Quarter** | Zoom level of the timeline |
| **Today** | Scroll to the current date (red line) |
| **Fit** | Scale the timeline to the visible work packages |
| **Search** | Filter rows by subject |
| **Baseline Comparison** | Overlay the saved baseline bars on top of the current plan |
| **Export PDF** | Vector PDF of exactly this view, with the CJK font subset embedded |
| **+ New Work Package** | Create directly from the chart |

* Rows follow the work package hierarchy (parents above children).
* **Precedes / follows** relations draw dependency arrows and honour the lag in days.
* Each row shows its scheduling mode (`Manual` when dates are pinned, otherwise derived from children and
  relations), start, due date and duration in days.
* Long bars in the screenshot are epics; the dependency arrow between `#4` and `#5` comes from the *precedes*
  relation set on the Relations tab.

The same chart exists at workspace level (*Gantt Chart* in the sidebar), spanning every project you can see.

---

## 9. Boards

![Boards list](images/en/15-boards.jpg)

A board belongs to a project; the list shows the board name, its **mode** and how many cards it holds.

![Status board](images/en/16-board-status.jpg)

### 9.1 The seven board modes

| Mode | Columns come from | Cards appear when |
|---|---|---|
| **Free** | You create columns by hand | You add cards manually |
| **Status** | One column per work package status | A work package's status matches the column |
| **Assignee** | One column per assignee | Assigned to that person |
| **Version** | One column per version | Target version matches |
| **Subproject** | One column per sub-project | Belongs to that sub-project |
| **Parent–child** | One column per parent work package | Child of that parent |
| **Custom field** | One column per custom field value | The field value matches the column |

Status/assignee/version/subproject/parent/custom-field boards are **derived**: moving a card between two columns
changes the underlying field (status, assignee, version…) and writes a journal entry, so the board and the list
can never disagree.

### 9.2 Kanban with WIP limits

![Kanban board with WIP limits](images/en/17-board-kanban-wip.jpg)

A *Free* board is a manual Kanban: columns are created with a name, a colour and an optional **WIP limit**.
The header shows the card count against the limit so an over-full column is obvious at a glance. Drag a card to
another column to move it; the position inside the column is preserved.

* **Filter cards by #id or subject** narrows a busy board without changing the underlying work packages.
* **+ New Work Package** creates a card in place.

---

## 10. Backlogs and sprints

![Backlogs and burndown](images/en/18-backlogs.jpg)

* **Burndown Chart** — initial, completed and remaining story points for the selected sprint, with the guideline
  and the projection. Switch sprints with the dropdown in the top right.
* **Active Sprints** — every running sprint with its date range, goal, points and the ordered list of work
  packages inside it. Drag to reorder, edit story points inline, or press **Complete Sprint** to close it and
  move unfinished items.
* **+ New Sprint** creates the next sprint with a name, goal and date range. A sprint is planned while it is
  *planned*, then started — several sprints may be active at the same time.
* **Backlog buckets** group the unscheduled items (for example *Quick wins* and *Platform hardening*) so the
  backlog stays readable.
* **+ New Work Package** creates an item directly on the backlog.

---

## 11. Calendar and Team Planner

![Calendar](images/en/19-calendar.jpg)

**Calendar** places work packages on a month grid by start and due date — useful for spotting overlaps and
holiday weeks (administrators configure non-working days in *Working Days & Holidays*).

![Team Planner](images/en/20-team-planner.jpg)

**Team Planner** shows one row per person and the work assigned to them over the weeks, so you can balance load
before a sprint starts.

---

## 12. Wiki

![Wiki page list](images/en/21-wiki.jpg)

Each project has its own wiki. Pages are GFM Markdown with:

* **Revisions** — every save creates a revision with a comment, and any two revisions can be compared (the diff
  is served by the API and rendered in the UI).
* **Attachments** — files attached to a wiki page, with the same SHA-256 digest and storage rules as work
  package attachments.
* **`#1234` references** — a link to a work package that survives renames.
* **Nested pages** — pages can have a parent page and a position in the sidebar tree.

![Wiki page](images/en/22-wiki-page.jpg)

---

## 13. Time and costs

![Time and costs](images/en/23-time-costs.jpg)

Three tabs: **Log & Entries**, **Report**, **Rates & Cost Types**.

**Log Time** — pick an activity (for example *Development*), the work package, the date and the hours, add a
comment, then **Log Time**. **Start Timer** starts a running entry that can be stopped later from the same row.

**Log Cost** — record a cost line against a cost type with units, date and an optional overridden cost.

**Recent Time Entries** lists what has been logged with user, hours, cost and a **Delete** action. Hours and
costs roll up into the work package's *spent time* and into the project report.

* **Report** aggregates by activity, user, work package or cost type for a date range.
* **Rates & Cost Types** (project settings/administration) define hourly rates per user or per cost type; a rate
  effective on the spent-on date is what prices the entry.
* **Export CSV** and **Export Excel (XLSX)** export the report exactly as filtered.

---

## 14. Notifications

![Notifications](images/en/03-notifications.jpg)

The bell in the top bar shows unread notifications; the **Notifications** page lists them all with a
*mark all as read* action. Notifications are created when you are assigned a work package, mentioned, made a
watcher, added to an approval step, when an approval is requested, approved or rejected, or when a delegation
makes you the acting approver. Clicking a notification opens the work package.

---

## 15. Your account and security

![Account and security](images/en/04-my-account.jpg)

* **Profile Summary** — login, email, display name, organisation info.
* **Two-Factor Authentication (TOTP)** — *Enable 2FA* shows a QR code/secret, asks for a first code, and issues
  recovery codes. Administrators can require it for every account.
* **Personal Access Tokens (PAT)** — create a token with a name, scopes (default `api`) and an optional expiry.
  The token value is shown once. PATs are the way to call the REST API from scripts and CI.
* **Language** — switch between English and 繁體中文（香港） from the top bar; the setting follows your account.
* **Password** — change it from the same page. Changing a password does not log other sessions out instantly,
  so rotate tokens after a suspected compromise.

The full REST surface is documented by the running server: `GET /api-docs/openapi.json` and `/api-docs`.

---

## 16. Project settings

Every project has its own settings, reachable from the gear icon in the sidebar.

![Project settings — general](images/en/24-settings-general.jpg)

| Tab | What you configure |
|---|---|
| **General** | Name, identifier, description, active flag, public flag, status code and explanation |
| **Modules** | Which of the eight modules are enabled for this project |
| **Members** | Who is a member and with which project role (Project admin / Member / Reader) |
| **Supervisors** | Project-level supervisor overrides — who approves for this project when the organisation supervisor is not the right person |
| **Versions** | Releases with start/effective dates, status and optional wiki page; versions drive the Gantt/board filters |
| **Categories** | Categories used to classify work packages |
| **Activities** | Which time-entry activities are available in this project |

![Project settings — modules](images/en/25-settings-modules.jpg)

![Project settings — members](images/en/26-settings-members.jpg)

![Project settings — supervisors](images/en/27-settings-supervisors.jpg)

![Project settings — versions](images/en/28-settings-versions.jpg)

---

## 17. Administration

*Administration* is visible to administrators only. The sidebar groups the pages:

| Group | Page | Purpose |
|---|---|---|
| Users & permissions | **Users** | Create, edit, deactivate users; reset passwords; set the account language |
| | **Groups** | Named groups with members — the unit you assign to projects again and again |
| | **Roles & Permissions** | The five built-in roles and which permission bits each one carries |
| Organization & approvals | **Org Memberships** | The organisation chart: department, job title, employee code and the **direct supervisor** that approval gates resolve against. Supports CSV import |
| | **Approval Delegations** | Temporary leave cover for approvers (delegator → delegate, date range, reason) |
| Work packages | **Types** | Task, Milestone, Phase, Feature, Epic, Bug and your own; per-type colour and default |
| | **Statuses** | Status list with default, closed and read-only flags |
| | **Priorities** | Priority list with colours |
| | **Custom Fields** | JSONB-backed custom fields: text, list, integer, boolean, date, user, version; scoped to projects |
| | **Custom Actions** | Reusable button actions on work packages |
| | **Workflows & Status Gates** | Transition matrix per type + role, and the status-gate approval designer |
| | **Working Days & Holidays** | Working days per week, non-working days and holidays used for duration and Gantt maths |
| Authentication | **Auth Providers** | OIDC / OAuth 2.0 clients, LDAP/AD directories, SAML 2.0 identity providers, SCIM 2.0 provisioning clients |

![Admin — users](images/en/29-admin-users.jpg)

![Admin — org memberships](images/en/30-admin-org-memberships.jpg)

![Admin — groups](images/en/31-admin-groups.jpg)

![Admin — workflows and status gates](images/en/33-admin-workflows.jpg)

![Admin — auth providers](images/en/34-admin-auth-providers.jpg)

![Admin — custom fields](images/en/35-admin-custom-fields.jpg)

![Admin — working days](images/en/36-admin-working-days.jpg)

**Governance rule worth knowing:** identity providers (OIDC, LDAP, SAML, SCIM) only authenticate users and
enable/disable accounts. They never touch **Groups**, **Org Memberships**, **supervisors** or **project roles** —
so a directory sync cannot change who approves what.

---

## 18. Roles and permissions

| Role | Typical use |
|---|---|
| **Project admin** | Configures the project: settings, modules, members, versions, boards, wiki |
| **Member** | Creates and edits work packages, logs time, comments, edits wiki pages |
| **Reader** | Read-only access to the project's work packages, wiki and boards |
| **Non-member** | The fallback role for users who are not in the project (usually no access) |
| **Anonymous** | Public projects only (project flag *public*) |

Permissions are checked per request against the role's permission bits, plus the workflow transition matrix and
(enabled) status gates. When a button is missing, it is usually because the role lacks the permission, the
module is disabled for the project, or a workflow transition is not allowed for your role.

---

## 19. Data migration from a legacy system

`openhelm-migrate` is a separate CLI that reads a legacy PostgreSQL database and its `files/` directory and
writes into OpenHelm, preserving work package IDs, journal history, attachments (SHA-256 verified) and bcrypt
password hashes. It supports `--dry-run` and a JSON report, and it skips out-of-scope tables on purpose.

The operator runbook — flags, dry-run output, sequence calibration, verification checklist — is
[docs/MIGRATION.md](../MIGRATION.md). Because screenshots and examples in this guide come from a demo dataset,
nothing here touches a real migration.

---

## 20. Scope boundaries — what OpenHelm deliberately does not do

Nine adjacent feature areas are **intentionally absent** (their routes return 404):

Meetings · News · Forums · Documents · Budgets · External cloud storage integrations · GitHub/GitLab pull
requests · BIM · SVN/Git repository browsing

If you need one of them, the answer is "not here" — not "maybe later".

---

## 21. FAQ and troubleshooting

**I cannot see a project.** You are not a member. Ask a project admin to add you under
*Project Settings → Members*, or ask for a group membership.

**A status dropdown is greyed out or missing options.** The workflow matrix does not allow that transition for
your role (or the status is read-only).

**I set a status to Pending approval and nothing happens.** The transition has a gate with no resolvable
approver — usually the submitter has no supervisor in *Org Memberships*. An administrator should fill in the
organisation chart or add a delegation.

**Approve is not on My Page, but the work package is pending.** You are not the approver at the current step, or
the step resolved to a project supervisor override that you do not hold.

**Gantt shows "Manual" on rows.** Dates were pinned manually (`schedule_manually`). Clear it to let dates derive
from children and relations.

**Numbers look stale after a bulk change.** Reload the view — lists, boards and the Gantt read from the same
data but each holds its own snapshot until refreshed or filtered.

**Language did not change everywhere.** The switcher stores the language in your account; a page loaded in
another tab keeps its own rendering until reloaded.

**Screenshots here show a demo project.** The Apollo Platform Modernisation dataset is created by the
`docs`/screenshot seed scripts; it is not part of a fresh installation.

---

## 22. Where to learn more

| Document | Contents |
|---|---|
| [README](../../README.md) | What OpenHelm is, capability list, quick start |
| [docs/INSTALL.md](../INSTALL.md) | Single-binary and Docker installation, reverse proxy/TLS, environment variables, upgrades |
| [docs/MIGRATION.md](../MIGRATION.md) | `openhelm-migrate` runbook for legacy data |
| [docs/leaflet](../leaflet/) | One-page leaflet (A4 PDF + PNG) — English and 繁體中文（香港） |
| [LICENSE](../../LICENSE) | GNU Affero General Public License v3.0 |

The server documents its own API: `/api-docs` (HTML) and `/api-docs/openapi.json` (OpenAPI 3).

---

## 23. How these screenshots were generated

* The demo dataset (*Apollo Platform Modernisation*) was created through the public REST API into a throwaway
  database — three projects (one a sub-project), six team members with a supervisor chain, two approval gates
  (single-step and two-step), 31 work packages with hierarchy, dates, story points and relations, an active
  sprint with a burndown, two boards (one status-driven, one free Kanban with WIP limits), four wiki pages with
  two revisions, six time entries and two attachments.
* Each screen was captured with headless Chrome at 1440×900, once with the UI language set to English and once
  to 繁體中文（香港）. Nothing is mocked or edited afterwards.
* The third-party "Invalid PrimeUI License" badge that the component library shows when no licence key is
  configured was hidden with a single CSS rule for these captures (`#p-license-host{display:none}`); it is not
  hidden in your own deployment — configure a licence key there if you see it.
