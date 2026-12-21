-- M4.1: F21 Wiki Knowledge Base, F22 Time & Costs, F23 Full Customizable Dashboards (grids/grid_widgets)

-- =========================================================================
-- 1. F21 Wiki Knowledge Base
-- =========================================================================
CREATE TABLE IF NOT EXISTS wikis (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id  BIGINT NOT NULL,
    start_page  TEXT NOT NULL DEFAULT 'wiki' CHECK (LENGTH(TRIM(start_page)) > 0),
    status      INT NOT NULL DEFAULT 1 CHECK (status IN (0, 1)),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, project_id),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS wiki_pages (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    wiki_id         BIGINT NOT NULL,
    project_id      BIGINT NOT NULL,
    parent_id       BIGINT,
    title           TEXT NOT NULL CHECK (LENGTH(TRIM(title)) > 0),
    slug            TEXT NOT NULL CHECK (LENGTH(TRIM(slug)) > 0),
    protected       BOOLEAN NOT NULL DEFAULT FALSE,
    position        INT NOT NULL DEFAULT 0,
    author_id       BIGINT NOT NULL,
    lock_version    INT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (parent_id IS NULL OR parent_id <> id),
    FOREIGN KEY (org_id, wiki_id) REFERENCES wikis(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, parent_id) REFERENCES wiki_pages(org_id, id) ON DELETE SET NULL (parent_id),
    FOREIGN KEY (org_id, author_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_wiki_pages_org_wiki_slug
    ON wiki_pages (org_id, wiki_id, LOWER(slug));
CREATE INDEX IF NOT EXISTS idx_wiki_pages_org_proj_parent
    ON wiki_pages (org_id, project_id, parent_id, position ASC, id ASC);
CREATE INDEX IF NOT EXISTS idx_wiki_pages_title_trgm
    ON wiki_pages USING GIN (title gin_trgm_ops);

CREATE TABLE IF NOT EXISTS wiki_contents (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    page_id         BIGINT NOT NULL,
    author_id       BIGINT NOT NULL,
    text            TEXT NOT NULL DEFAULT '',
    comments        TEXT,
    version         INT NOT NULL DEFAULT 1 CHECK (version >= 1),
    lock_version    INT NOT NULL DEFAULT 0,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, page_id),
    FOREIGN KEY (org_id, page_id) REFERENCES wiki_pages(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, author_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);
CREATE INDEX IF NOT EXISTS idx_wiki_contents_text_trgm
    ON wiki_contents USING GIN (text gin_trgm_ops);

CREATE TABLE IF NOT EXISTS wiki_content_revisions (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    page_id     BIGINT NOT NULL,
    author_id   BIGINT NOT NULL,
    version     INT NOT NULL CHECK (version >= 1),
    text        TEXT NOT NULL DEFAULT '',
    comments    TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, page_id, version),
    FOREIGN KEY (org_id, page_id) REFERENCES wiki_pages(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, author_id) REFERENCES users(org_id, id) ON DELETE RESTRICT
);
CREATE INDEX IF NOT EXISTS idx_wiki_revisions_page_ver
    ON wiki_content_revisions (org_id, page_id, version DESC);

CREATE TABLE IF NOT EXISTS wiki_redirects (
    id                      BIGSERIAL PRIMARY KEY,
    org_id                  BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    wiki_id                 BIGINT NOT NULL,
    title                   TEXT NOT NULL CHECK (LENGTH(TRIM(title)) > 0),
    redirects_to            TEXT NOT NULL CHECK (LENGTH(TRIM(redirects_to)) > 0),
    redirects_to_page_id    BIGINT NOT NULL,
    redirects_to_wiki_id    BIGINT NOT NULL,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (LOWER(title) <> LOWER(redirects_to)),
    FOREIGN KEY (org_id, wiki_id) REFERENCES wikis(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, redirects_to_page_id) REFERENCES wiki_pages(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, redirects_to_wiki_id) REFERENCES wikis(org_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_wiki_redirects_org_wiki_title
    ON wiki_redirects (org_id, wiki_id, LOWER(title));
CREATE INDEX IF NOT EXISTS idx_wiki_redirects_target_page
    ON wiki_redirects (org_id, redirects_to_page_id);

-- =========================================================================
-- 2. F22 Time & Costs
-- =========================================================================
CREATE TABLE IF NOT EXISTS time_entry_activities (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id  BIGINT,
    name        TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    position    INT NOT NULL DEFAULT 1,
    is_default  BOOLEAN NOT NULL DEFAULT FALSE,
    active      BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_time_entry_activities_scope_name
    ON time_entry_activities (org_id, COALESCE(project_id, 0), LOWER(name));

CREATE TABLE IF NOT EXISTS project_time_entry_activities (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id  BIGINT NOT NULL,
    activity_id BIGINT NOT NULL,
    active      BOOLEAN NOT NULL DEFAULT TRUE,
    is_default  BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, project_id, activity_id),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, activity_id) REFERENCES time_entry_activities(org_id, id) ON DELETE CASCADE
);

-- Seed default activities for all existing orgs
INSERT INTO time_entry_activities (org_id, project_id, name, position, is_default, active)
SELECT o.id, NULL, a.name, a.pos, a.is_def, TRUE
FROM organizations o
CROSS JOIN (VALUES
    ('Management', 1, FALSE),
    ('Specification', 2, FALSE),
    ('Development', 3, TRUE),
    ('Testing', 4, FALSE),
    ('Support', 5, FALSE)
) AS a(name, pos, is_def)
ON CONFLICT DO NOTHING;

CREATE TABLE IF NOT EXISTS time_entries (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id          BIGINT NOT NULL,
    work_package_id     BIGINT,
    user_id             BIGINT NOT NULL,
    logged_by_id        BIGINT NOT NULL,
    activity_id         BIGINT NOT NULL,
    hours               DOUBLE PRECISION NOT NULL DEFAULT 0 CHECK (hours >= 0 AND hours <= 1000),
    comments            TEXT,
    spent_on            DATE NOT NULL,
    start_time          TIMESTAMPTZ,
    end_time            TIMESTAMPTZ,
    ongoing             BOOLEAN NOT NULL DEFAULT FALSE,
    overridden_costs    NUMERIC(14, 4) CHECK (overridden_costs IS NULL OR overridden_costs >= 0),
    custom_data         JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (NOT ongoing OR start_time IS NOT NULL),
    CHECK (ongoing OR hours > 0),
    CHECK (end_time IS NULL OR start_time IS NULL OR end_time >= start_time),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, work_package_id) REFERENCES work_packages(org_id, id) ON DELETE SET NULL (work_package_id),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, logged_by_id) REFERENCES users(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, activity_id) REFERENCES time_entry_activities(org_id, id) ON DELETE RESTRICT
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_time_entries_ongoing_user
    ON time_entries (org_id, user_id) WHERE ongoing = TRUE;
CREATE INDEX IF NOT EXISTS idx_time_entries_org_proj_spent
    ON time_entries (org_id, project_id, spent_on DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_time_entries_org_wp
    ON time_entries (org_id, work_package_id) WHERE work_package_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_time_entries_org_user_spent
    ON time_entries (org_id, user_id, spent_on DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_time_entries_custom_data_gin
    ON time_entries USING GIN (custom_data jsonb_path_ops);

CREATE TABLE IF NOT EXISTS hourly_rates (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id     BIGINT,
    project_id  BIGINT,
    valid_from  DATE NOT NULL,
    rate        NUMERIC(14, 4) NOT NULL CHECK (rate >= 0),
    currency    TEXT NOT NULL DEFAULT 'USD' CHECK (LENGTH(TRIM(currency)) BETWEEN 3 AND 8),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE NULLS NOT DISTINCT (org_id, user_id, project_id, valid_from),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_hourly_rates_lookup
    ON hourly_rates (org_id, user_id, project_id, valid_from DESC, id DESC);

CREATE TABLE IF NOT EXISTS cost_types (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    unit        TEXT NOT NULL CHECK (LENGTH(TRIM(unit)) > 0),
    unit_plural TEXT NOT NULL CHECK (LENGTH(TRIM(unit_plural)) > 0),
    is_default  BOOLEAN NOT NULL DEFAULT FALSE,
    deleted_at  TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id)
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_cost_types_org_name_active
    ON cost_types (org_id, LOWER(name)) WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS cost_rates (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    cost_type_id    BIGINT NOT NULL,
    valid_from      DATE NOT NULL,
    rate            NUMERIC(14, 4) NOT NULL CHECK (rate >= 0),
    currency        TEXT NOT NULL DEFAULT 'USD' CHECK (LENGTH(TRIM(currency)) BETWEEN 3 AND 8),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, cost_type_id, valid_from),
    FOREIGN KEY (org_id, cost_type_id) REFERENCES cost_types(org_id, id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_cost_rates_lookup
    ON cost_rates (org_id, cost_type_id, valid_from DESC, id DESC);

CREATE TABLE IF NOT EXISTS cost_entries (
    id                  BIGSERIAL PRIMARY KEY,
    org_id              BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id          BIGINT NOT NULL,
    work_package_id     BIGINT,
    user_id             BIGINT NOT NULL,
    logged_by_id        BIGINT NOT NULL,
    cost_type_id        BIGINT NOT NULL,
    units               DOUBLE PRECISION NOT NULL CHECK (units > 0 AND units <= 1000000),
    spent_on            DATE NOT NULL,
    comments            TEXT,
    overridden_costs    NUMERIC(14, 4) CHECK (overridden_costs IS NULL OR overridden_costs >= 0),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, work_package_id) REFERENCES work_packages(org_id, id) ON DELETE SET NULL (work_package_id),
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, logged_by_id) REFERENCES users(org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, cost_type_id) REFERENCES cost_types(org_id, id) ON DELETE RESTRICT
);
CREATE INDEX IF NOT EXISTS idx_cost_entries_org_proj_spent
    ON cost_entries (org_id, project_id, spent_on DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_cost_entries_org_wp
    ON cost_entries (org_id, work_package_id) WHERE work_package_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_cost_entries_org_user_spent
    ON cost_entries (org_id, user_id, spent_on DESC, id DESC);

-- =========================================================================
-- 3. F23 (Full) Customizable Dashboards: grids & grid_widgets
-- =========================================================================
CREATE TABLE IF NOT EXISTS grids (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    grid_type       TEXT NOT NULL CHECK (grid_type IN ('my_page', 'project_overview')),
    project_id      BIGINT,
    user_id         BIGINT,
    name            TEXT NOT NULL DEFAULT 'Dashboard',
    row_count       INT NOT NULL DEFAULT 6 CHECK (row_count BETWEEN 1 AND 50),
    column_count    INT NOT NULL DEFAULT 4 CHECK (column_count BETWEEN 1 AND 12),
    options         JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (
        (grid_type = 'my_page' AND user_id IS NOT NULL AND project_id IS NULL)
        OR (grid_type = 'project_overview' AND project_id IS NOT NULL AND user_id IS NULL)
    ),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, user_id) REFERENCES users(org_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_grids_my_page
    ON grids (org_id, user_id) WHERE grid_type = 'my_page';
CREATE UNIQUE INDEX IF NOT EXISTS uq_grids_project_overview
    ON grids (org_id, project_id) WHERE grid_type = 'project_overview';

CREATE TABLE IF NOT EXISTS grid_widgets (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    grid_id         BIGINT NOT NULL,
    widget_key      TEXT NOT NULL,
    identifier      TEXT NOT NULL CHECK (LENGTH(TRIM(identifier)) > 0),
    title           TEXT,
    start_row       INT NOT NULL DEFAULT 1 CHECK (start_row >= 1),
    end_row         INT NOT NULL DEFAULT 2,
    start_column    INT NOT NULL DEFAULT 1 CHECK (start_column >= 1),
    end_column      INT NOT NULL DEFAULT 2,
    options         JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, grid_id, widget_key),
    CHECK (end_row > start_row),
    CHECK (end_column > start_column),
    FOREIGN KEY (org_id, grid_id) REFERENCES grids(org_id, id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_grid_widgets_grid
    ON grid_widgets (org_id, grid_id, start_row ASC, start_column ASC, id ASC);

-- Backfill any existing rows from M1 `dashboards` into `grids` + `grid_widgets`
INSERT INTO grids (org_id, grid_type, project_id, user_id, name, row_count, column_count, created_at, updated_at)
SELECT org_id, dashboard_type, project_id, user_id, name,
       GREATEST(1, LEAST(50, row_count)),
       GREATEST(1, LEAST(12, column_count)),
       created_at, updated_at
FROM dashboards
ON CONFLICT DO NOTHING;

INSERT INTO grid_widgets (org_id, grid_id, widget_key, identifier, title, start_row, end_row, start_column, end_column, options)
SELECT g.org_id,
       g.id,
       COALESCE(NULLIF(TRIM(w.elem->>'id'), ''), COALESCE(NULLIF(TRIM(w.elem->>'identifier'), ''), 'widget_' || w.ord::text)),
       COALESCE(NULLIF(TRIM(w.elem->>'identifier'), ''), NULLIF(TRIM(w.elem->>'id'), ''), 'custom_text'),
       NULLIF(TRIM(w.elem->>'title'), ''),
       GREATEST(1, COALESCE((w.elem->>'start_row')::int, 1)),
       GREATEST(GREATEST(1, COALESCE((w.elem->>'start_row')::int, 1)) + 1, COALESCE((w.elem->>'end_row')::int, 2)),
       GREATEST(1, COALESCE((w.elem->>'start_column')::int, 1)),
       GREATEST(GREATEST(1, COALESCE((w.elem->>'start_column')::int, 1)) + 1, COALESCE((w.elem->>'end_column')::int, 3)),
       COALESCE(w.elem->'options', '{}'::jsonb)
FROM dashboards d
INNER JOIN grids g
    ON g.org_id = d.org_id
   AND g.grid_type = d.dashboard_type
   AND ((d.dashboard_type = 'my_page' AND g.user_id = d.user_id)
        OR (d.dashboard_type = 'project_overview' AND g.project_id = d.project_id))
CROSS JOIN LATERAL jsonb_array_elements(
    CASE WHEN jsonb_typeof(d.widgets) = 'array' THEN d.widgets ELSE '[]'::jsonb END
) WITH ORDINALITY AS w(elem, ord)
ON CONFLICT DO NOTHING;

-- =========================================================================
-- 4. Seed Wiki & Time & Costs Permissions on Default org_id = 1 Roles
-- =========================================================================
INSERT INTO role_permissions (org_id, role_id, permission)
SELECT r.org_id, r.id, p.perm
FROM roles r
CROSS JOIN (VALUES
    (1, 'view_wiki_pages'), (1, 'edit_wiki_pages'), (1, 'delete_wiki_pages'), (1, 'protect_wiki_pages'),
    (1, 'view_time_entries'), (1, 'view_own_time_entries'), (1, 'log_time'),
    (1, 'edit_time_entries'), (1, 'edit_own_time_entries'), (1, 'manage_project_activities'),
    (1, 'view_cost_entries'), (1, 'view_own_cost_entries'), (1, 'log_costs'),
    (1, 'edit_cost_entries'), (1, 'edit_own_cost_entries'),
    (1, 'view_hourly_rates'), (1, 'view_own_hourly_rates'), (1, 'edit_hourly_rates'), (1, 'view_cost_rates'),
    (2, 'view_wiki_pages'), (2, 'edit_wiki_pages'),
    (2, 'view_time_entries'), (2, 'view_own_time_entries'), (2, 'log_time'), (2, 'edit_own_time_entries'),
    (2, 'view_cost_entries'), (2, 'view_own_cost_entries'), (2, 'log_costs'), (2, 'edit_own_cost_entries'),
    (2, 'view_own_hourly_rates'), (2, 'view_cost_rates'),
    (3, 'view_wiki_pages'), (3, 'view_time_entries'), (3, 'view_cost_entries'),
    (4, 'view_wiki_pages')
) AS p(role_id, perm)
WHERE r.org_id = 1 AND r.id = p.role_id
ON CONFLICT (role_id, permission) DO NOTHING;
