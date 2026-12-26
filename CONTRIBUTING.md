# Contributing to OpenHelm

Thanks for your interest. OpenHelm is a clean-room, AGPL-3.0-licensed
enterprise project management platform: a Rust workspace
(`crates/openhelm-core`, `-db`, `-auth`, `-server`, `-migrate`) plus an
Angular frontend in `frontend/`, backed by PostgreSQL 17.

## Development setup

```bash
cp .env.example .env        # set your own passwords / JWT secret
docker compose up -d        # PostgreSQL + mock OIDC/LDAP/SAML
./fixtures/mock-ldap/seed_lldap.sh
cd frontend && npm ci && npx ng build --configuration production && cd ..
set -a; source .env; set +a
cargo run -p openhelm-server
```

The web UI is at <http://localhost:8080/>, OpenAPI docs at
<http://localhost:8080/swagger-ui>.

## Before you open a pull request

- Rust: `cargo test --workspace --lib --bins` must pass. DB-backed
  integration tests (`crates/*/tests`, `tests/`) need PostgreSQL; run the
  ones your change touches.
- Frontend: `cd frontend && npx ng build --configuration production` must
  succeed, and unit tests (`npm test`) must pass.
- Keep changes scoped: one concern per PR, with tests for new behaviour.
- Database changes go through a new migration in `migrations/` — never edit
  a migration that has shipped.
- UI strings must be added to both `frontend/public/i18n/en.json` and
  `frontend/public/i18n/zh-HK.json` (keys must stay in parity).
- Security-sensitive areas (auth, RBAC, the IdP governance invariant,
  Markdown rendering) need extra care and test coverage; see
  [SECURITY.md](./SECURITY.md) for reporting vulnerabilities privately.

## Clean-room rule

OpenHelm is implemented from scratch. Do not copy code, assets or text from
other project-management products. Contributions must be your own work (or
clearly licensed compatibly with AGPL-3.0) and will be licensed under
AGPL-3.0-only, the project licence.

## Commit and PR style

- Conventional-commit-style subjects are appreciated
  (`feat:`, `fix:`, `docs:`, `test:`, `chore:`).
- Describe what changed, why, and how you verified it. Screenshots help for
  UI changes (EN and zh-HK if text changed).

## Releases

Maintainers tag `vX.Y.Z`; the release workflow builds the server binary and
Docker image and publishes a GitHub release. Update
[CHANGELOG.md](./CHANGELOG.md) in the same PR that lands a user-visible
change.
