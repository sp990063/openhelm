# OpenHelm

**企业项目管理，一个 binary，数据完全属于你。**

自架项目管理系统：甘特图、敏捷看板、团队规划、内置多级审批引擎——
**没有 per-seat 收费，没有付费功能墙**。SSO/LDAP/SAML/SCIM、基线、审批全部在免费 AGPL 版里，不用升级 Enterprise 才能用。

![甘特图](../user-guide/images/zh-HK/14-gantt.jpg)

- **5 分钟试用**：`docker compose up -d`，见下方快速开始和 [5 分钟 demo](../promo/DEMO.md)
- **不按人头收费**：一次部署，全员任用。100 人和 10 人成本一样。
- **数据驻留**：装在自己服务器或私有云，数据不离开你的网络。
- **审批留痕**：Status Gate 多级审批，委派、拒绝必填理由、不可篡改日志。
- **繁体中文原生**：zh-HK + English 双语界面，甘特图 PDF 中文完美输出。

---

> 英文原文：[README.md](../../README.md) ・ 繁體中文版：[docs/zh-HK/README.md](../zh-HK/README.md)

**语言：** [English](../../README.md) | [繁體中文（香港）](../zh-HK/README.md) | [简体中文](./README.md)

一个 100% clean-room、以 AGPLv3 授权的企业级项目管理平台，从零开始以 **Rust**（Axum 0.8 + SQLx 0.8 + SeaQuery + PostgreSQL 17+）与 **Angular 22.3**（Zoneless Signals + Optimus UI（MIT） + Tailwind v4 + Angular CDK + Transloco `zh-HK`/`en`）建构。

## 核心功能

- **双模式多租户（`org_id`）与 PostgreSQL 17+ 存储**：每张核心资料表都带有 `org_id` 隔离（单节点自架时使用默认组织 `id = 1`、`slug = 'default'`）、`ltree` 层级项目与工作项目树、`JSONB` 动态自订栏位、`pg_trgm` 三元组搜索，以及审计日志上的 `tstzrange` + GiST 排他约束。
- **企业级认证与解耦的本地组织治理**：
  - 本地认证可验证旧有的 `$2a$/$2b$` `bcrypt` 杂凑与 `Argon2id` 杂凑（所有新增／更新的密码一律以 `Argon2id` 杂凑），并提供 JWT 工作阶段与 `revoked_tokens`、TOTP 2FA（`totp-rs`），以及具作用域的个人访问权杖（`oh_pat_`）。
  - OIDC / OAuth 2.0（Authorization Code + PKCE `S256` + JWKS）、LDAP / AD（`rustls`）、SAML 2.0 SP（`xml-sec` + `roxmltree`）与 SCIM 2.0（`/scim/v2/Users`，使用 `oh_scim_` bearer token）。
  - **严格治理不变量**：外部 OIDC/LDAP/SAML/SCIM 提供者只负责身份验证与用户的 `active`/`locked` 状态 — 绝不会覆盖或清除本地的 `groups`、`group_members`、`org_memberships`（部门标签、职称、`supervisor_user_id`）或 RBAC `project_memberships`。
- **项目、工作项目与原创 Status Gate 审批引擎**：
  - 项目（`ltree` 子项目、每项目模组开关、RBAC）、工作项目（`#id`）、8 种关联类型（`blocks`/`precedes`/`follows`/`relates`/`duplicates`/`includes`/`requires`/`partof`）、自订栏位（`JSONB`）、自订动作、批次编辑、内部留言（`restricted`）、完整 Journals、关注者与即时 WebSocket 通知、已存储查询，以及分割画面的 CDK 虚拟卷动树状表格。
  - 多步骤 **Status Gate** 工作流程审批引擎（`workflow_approval_gates` / `workflow_approval_steps`）、项目主管覆盖、具时效的 `approval_delegations`、强制填写拒绝理由 -> `reject_to_status_id`，以及不可变更的 journal 审计轨迹。
- **视觉化排程、敏捷、知识与报表**：
  - 互动式 **甘特图**（拖曳排程、相依箭头、自动／手动排程、免费且以历史 journal 为基础的 **Baselines**）、**敏捷看板（Kanban）**（全部 6 种栏位模式）、**待办清单与多重进行中 Sprint + 燃尽图**、**日历与团队规划**（工作日与假期）、**Wiki**（树状页面、GFM Markdown、`#1234` 巨集、修订／差异比对、附件）、**工时与成本**（计时器、成本类型、具生效日期的时薪、报表）、可自订的 **项目总览与我的页面** 仪表板，以及 **CSV / XLSX / CJK 甘特图 PDF** 导出。
- **自包含的发行封装**：
  - 单一内嵌式 `openhelm-server` 可执行文件（`rust-embed` Angular SPA + 内嵌 SQLx 迁移 + 内嵌 `NotoSansHK-Regular.ttf` PDF 字体），以及 `< 80 MB` 的多阶段 `alpine:latest` Docker 镜像。

## 工作区结构

| 路径 | 用途 |
|---|---|
| `crates/openhelm-core` | Clean-room 领域模型、ID newtype、`CoreError`、RBAC 评估器、Status Gate 状态机、排程／燃尽规则、自订动作 |
| `crates/openhelm-db` | PostgreSQL 17+ 连接池、内嵌 SQLx 迁移、SeaQuery 建构器、租户隔离（`org_id`）的 repository 与 `WorkPackageQueryEngine` |
| `crates/openhelm-auth` | Argon2id/Bcrypt、JWT、TOTP、PAT（`oh_pat_`）、OIDC PKCE/JWKS、LDAP `rustls`、SAML 2.0 SP（`xml-sec` + `roxmltree`）、SCIM 2.0（`oh_scim_` token、filter/patch 解析器）、治理护栏 |
| `crates/openhelm-server` | Axum 0.8 + Utoipa 5.5 OpenAPI HTTP/WS 服务器（`/healthz`、`/api/v1/*`、`/scim/v2/*`、`/swagger-ui`、`/api-docs/openapi.json`）、CSV/XLSX/甘特图 PDF 导出、内嵌 Angular SPA（`rust-embed`） |
| `crates/openhelm-migrate` | 直接连接旧版 PostgreSQL 与 `files/` 的迁移 CLI（`--dry-run`、`UNNEST` 批次处理、SHA-256 附件验证、sequence 校正、`bcrypt` 保留、明确的范围外略过报告） |
| `frontend/` | Angular 22.3 Zoneless Signals + Optimus UI（MIT） + Tailwind v4 + Angular CDK + Transloco（`zh-HK` / `en`）SPA |

## 快速开始（开发环境堆叠）

```bash
cp .env.example .env
# 启动前先编辑 .env，填入本机密码／JWT secret
docker compose up -d          # 启动 postgres、legacy-pg、mock-oidc、mock-ldap、mock-saml
./fixtures/mock-ldap/seed_lldap.sh

# 构建 Angular SPA（会内嵌至发行可执行文件；开发时也由 frontend/dist/openhelm/browser 提供）
cd frontend && npm ci && npx ng build --configuration production && cd ..

# 执行服务器（先 export .env；启动时会自动执行内嵌 SQLx 迁移与管理员初始化）
set -a; source .env; set +a
cargo run -p openhelm-server
```

首次启动时的默认管理员凭证：
- 登录名称：`admin`
- 密码：`OPENHELM_ADMIN_PASSWORD` 的值。未设置时，系统会随机生成一次性密码并只在首次启动日志印一次——没有默认密码。

端点：
- Web UI：`http://localhost:8080/`
- OpenAPI Swagger UI：`http://localhost:8080/swagger-ui`
- OpenAPI JSON 规格：`http://localhost:8080/api-docs/openapi.json`
- 健康检查：`http://localhost:8080/healthz`

## 文件

- [生产环境安装与运维指南（`docs/INSTALL.md`）](../INSTALL.md) — 单一可执行文件与 `< 80 MB` Docker 部署、反向代理／TLS、OIDC/LDAP/SAML/SCIM 设置、升级
- [用户手册（`docs/user-guide/USER_GUIDE.md`）](../user-guide/USER_GUIDE.md) — 逐屏图解：登录、工作包、状态关卡审批、Gantt、看板、待办清单、Wiki、工时与成本、管理（另备[繁體中文（香港）版](../zh-HK/USER_GUIDE.md)）
- [旧版迁移执行手册（`docs/MIGRATION.md`）](../MIGRATION.md) — `openhelm-migrate` 操作指南（`--dry-run`、SHA-256 验证、sequence 校正、略过的范围外资料表）
- 10 万个工作项目基准测试工具（`tests/benchmark/`：`run_benchmark.sh`、`seed_100k.sql`、`bench.mjs`）— 具备 PostgreSQL 17+ 查询最佳化的合成 10 万 WP 延迟／吞吐量测试工具
- 中文文件：[繁体中文（香港）](./README.md) · [简体中文](../zh-CN/README.md) — 完整的 `README` / `INSTALL` / `MIGRATION` 翻译

## 授权

GNU Affero General Public License v3.0（`AGPL-3.0-only`）。详见 [LICENSE](../../LICENSE)。
