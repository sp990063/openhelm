# Changelog

All notable changes to OpenHelm are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- SMTP email (password reset + invitations), outbound webhooks with
  HMAC signing, CSV work-package import, backup/restore CLI subcommands.
- Promo README and 5-minute demo guide under `docs/promo/` (separate PR).

### Security
- Fail-fast on development secrets, random one-time admin password (no
  default), CORS allowlist, per-IP rate limiting.
- Rendered Markdown HTML is now additionally sanitized with DOMPurify
  before being trusted in the browser.

## 0.1.0 - 2026-12-26

Initial version (not yet tagged/released).

### Added
- Self-hosted enterprise project management platform: Rust workspace
  (Axum + SQLx + PostgreSQL 17) with an Angular frontend, bilingual
  zh-HK/en UI, AGPL-3.0.
- Projects and work packages with hierarchical trees, 8 relation types,
  custom fields/actions, bulk edit, saved queries, watchers and real-time
  notifications.
- Status Gate multi-step approval engine with delegation, mandatory
  rejection reasons and immutable journal audit trails.
- Gantt (drag scheduling, baselines, CJK PDF export), Agile boards,
  backlogs with multiple active sprints and burndown, calendar, team
  planner, wiki, time & cost tracking, dashboards.
- Enterprise identity: local accounts (Argon2id, legacy bcrypt verify),
  OIDC/OAuth 2.0 with PKCE, LDAP/AD, SAML 2.0, SCIM 2.0, TOTP 2FA and
  scoped personal access tokens, with a governance invariant that external
  providers never overwrite local groups, org memberships or project RBAC.
- Single embedded `openhelm-server` binary and < 80 MB Docker image;
  legacy-system migrator CLI with `--dry-run` and SHA-256 attachment
  verification.
- Documentation in English, 繁體中文（香港）and 简体中文， illustrated user
  guide and printable A4 leaflet.

[Unreleased]: https://github.com/sp990063/openhelm/compare/v0.1.0...HEAD
