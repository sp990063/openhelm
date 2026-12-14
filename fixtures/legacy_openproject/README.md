# Synthetic Legacy OpenProject Fixture (`fixtures/legacy_openproject/`)

Deterministic, idempotent legacy OpenProject PostgreSQL schema, seed data, and CarrierWave `files/` attachment directory for verifying `openhelm-migrate`.

## Usage

```bash
# Load clean fixture into legacy-pg (:5433)
./fixtures/legacy_openproject/load.sh

# Load fixture with intentional missing CarrierWave file (attachment id=99)
./fixtures/legacy_openproject/load.sh --with-missing-file
```

## Seeded Test Credentials
- **Bcrypt password** (`legacy_alice`, `legacy_bob`, `legacy_locked`): `LegacyPass123!`
  - `legacy_alice`: `$2b$10$...` (`status = 1`, `zh-HK`, linked to `corp-oidc` via `user_auth_provider_links`)
  - `legacy_bob`: `$2a$10$...` (`status = 1`, `en`, linked via `users.identity_url = 'corp-oidc:legacy-sub-bob'`)
  - `legacy_carol`: `status = 1`, linked via `users.ldap_auth_source_id = 1` (`Corporate AD`)
  - `legacy_locked`: `$2b$10$...` (`status = 3` locked)
  - `DeletedUser` (`id = 6`): referenced by WP `#101` (`author_id = 6`)

## Seeded Work Package IDs & Attachment Checksums
- Work Packages (6 rows, gapped `#id`, `MAX(id) = 1250` -> next created WP gets `#1251`):
  - `#101` (root, proj 1) -> `#102` (child, proj 1) -> `#1234` (grandchild, proj 1)
  - `#1240` (root, proj 2) -> `#1245` (child, proj 2)
  - `#1250` (root, proj 3)
- In-scope CarrierWave Attachments (`files/attachment/file/<id>/<filename>`):
  - `id=1` (`#101`): `architecture-spec.txt` (`183` bytes, SHA-256 `06f7ee4a462e1e31d336b2f465804025fa3c311e9219fd2f36294988d3bb004c`)
  - `id=2` (`#1234`): `release-checklist.md` (`232` bytes, SHA-256 `59608b82ab43742227199f1b8ace4870cd657cb8bf8825c29677ad2956fb84d1`)
  - `id=3` (`#1240`): `sample-binary.bin` (`4096` bytes, SHA-256 `c8f5d0341d54d951a71b136e6e2afcb14d11ed8489a7ae126a8fee0df6ecf193`)
- Out-of-scope Attachments (`Document`, `Meeting`, must NOT be migrated):
  - `id=4` (`legacy-doc.txt`), `id=5` (`meeting-notes.txt`)
- Populated Out-of-Scope Tables (must be skipped & counted):
  - `meetings` (2), `meeting_participants` (2), `news` (2), `forums` (1), `messages` (2), `documents` (2), `budgets` (1), `labor_budget_items` (1), `material_budget_items` (1)
- M3.2 Migrator v2 Agile & Calendar Tables:
  - `settings` (`working_days`: `[1, 2, 3, 4, 6]`), `non_working_days` (2 rows)
  - `sprints` (3 rows: 2 concurrent `active` + 1 `in_planning` on Project 1) + `sprint_goals` (2 rows)
  - `queries` (2 user queries `hidden=false` + 4 hidden board column queries `hidden=true`)
  - `grids` (2 `Boards::Grid` — Status & Sprint-linked Free — + 1 deferred `Grids::Overview`), `grid_widgets` (4 board column widgets + 1 overview widget), `ordered_work_packages` (5 board card placements)
