-- M3.2 Agile Suite: Kanban Boards, Backlogs, Multi-Active Sprints & Burndown Indexes

-- 1. Sprints (multi-active concurrent sprints explicitly supported; NO single-active unique lock)
CREATE TABLE IF NOT EXISTS sprints (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id      BIGINT NOT NULL,
    name            TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    goal            TEXT,
    status          TEXT NOT NULL DEFAULT 'planned'
                    CHECK (status IN ('planned', 'active', 'completed')),
    start_date      DATE,
    finish_date     DATE,
    sharing         TEXT NOT NULL DEFAULT 'none'
                    CHECK (sharing IN ('none', 'descendants', 'hierarchy', 'tree', 'system')),
    started_at      TIMESTAMPTZ,
    completed_at    TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (finish_date IS NULL OR start_date IS NULL OR finish_date >= start_date),
    CHECK (status <> 'active' OR (start_date IS NOT NULL AND finish_date IS NOT NULL AND started_at IS NOT NULL AND completed_at IS NULL)),
    CHECK (status <> 'completed' OR (completed_at IS NOT NULL AND started_at IS NOT NULL)),
    CHECK (status <> 'planned' OR (started_at IS NULL AND completed_at IS NULL)),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_sprints_org_project_status
    ON sprints (org_id, project_id, status, start_date ASC NULLS LAST, id ASC);

-- 2. Backlog Buckets (custom backlog groups; WPs in a bucket have sprint_id IS NULL)
CREATE TABLE IF NOT EXISTS backlog_buckets (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id      BIGINT NOT NULL,
    name            TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    position        INT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, project_id, name),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_backlog_buckets_org_proj
    ON backlog_buckets (org_id, project_id, position ASC, id ASC);

-- 3. Alter work_packages to link sprints and backlog_buckets with XOR & non-negative story_points
ALTER TABLE work_packages
    ADD COLUMN IF NOT EXISTS backlog_bucket_id BIGINT;

ALTER TABLE work_packages
    ADD CONSTRAINT fk_wp_sprint
    FOREIGN KEY (org_id, sprint_id) REFERENCES sprints(org_id, id) ON DELETE SET NULL (sprint_id);

ALTER TABLE work_packages
    ADD CONSTRAINT fk_wp_backlog_bucket
    FOREIGN KEY (org_id, backlog_bucket_id) REFERENCES backlog_buckets(org_id, id) ON DELETE SET NULL (backlog_bucket_id);

ALTER TABLE work_packages
    ADD CONSTRAINT chk_wp_backlog_bucket_xor_sprint
    CHECK (backlog_bucket_id IS NULL OR sprint_id IS NULL);

ALTER TABLE work_packages
    ADD CONSTRAINT chk_wp_story_points_non_neg
    CHECK (story_points IS NULL OR story_points >= 0);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_sprint_pos
    ON work_packages (org_id, project_id, sprint_id, position ASC, id ASC);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_bucket_pos
    ON work_packages (org_id, project_id, backlog_bucket_id, position ASC, id ASC);

-- 4. Agile Kanban Boards (all 7 modes: free, status, assignee, version, subproject, parent_child, custom_field)
CREATE TABLE IF NOT EXISTS boards (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    project_id      BIGINT NOT NULL,
    sprint_id       BIGINT,
    name            TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    board_mode      TEXT NOT NULL
                    CHECK (board_mode IN ('free', 'status', 'assignee', 'version', 'subproject', 'parent_child', 'custom_field')),
    custom_field_id BIGINT,
    filters         JSONB NOT NULL DEFAULT '[]'::jsonb,
    options         JSONB NOT NULL DEFAULT '{}'::jsonb,
    position        INT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    CHECK (board_mode <> 'custom_field' OR custom_field_id IS NOT NULL),
    FOREIGN KEY (org_id, project_id) REFERENCES projects(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, sprint_id) REFERENCES sprints(org_id, id) ON DELETE SET NULL (sprint_id),
    FOREIGN KEY (org_id, custom_field_id) REFERENCES custom_fields(org_id, id) ON DELETE RESTRICT
);

CREATE INDEX IF NOT EXISTS idx_boards_org_project
    ON boards (org_id, project_id, position ASC, id ASC);

-- 5. Board Columns
CREATE TABLE IF NOT EXISTS board_columns (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id        BIGINT NOT NULL,
    name            TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    match_value     JSONB,
    color           TEXT,
    position        INT NOT NULL DEFAULT 0,
    wip_limit       INT CHECK (wip_limit IS NULL OR wip_limit >= 1),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, board_id) REFERENCES boards(org_id, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_board_columns_board_pos
    ON board_columns (org_id, board_id, position ASC, id ASC);

CREATE UNIQUE INDEX IF NOT EXISTS uq_board_columns_action_value
    ON board_columns (org_id, board_id, match_value)
    WHERE match_value IS NOT NULL;

-- 6. Board Cards (free mode membership + per-board card ordering across all modes)
CREATE TABLE IF NOT EXISTS board_cards (
    id              BIGSERIAL PRIMARY KEY,
    org_id          BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id        BIGINT NOT NULL,
    column_id       BIGINT,
    work_package_id BIGINT NOT NULL,
    position        INT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, board_id, work_package_id),
    FOREIGN KEY (org_id, board_id) REFERENCES boards(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, column_id) REFERENCES board_columns(org_id, id) ON DELETE CASCADE,
    FOREIGN KEY (org_id, work_package_id) REFERENCES work_packages(org_id, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_board_cards_lookup
    ON board_cards (org_id, board_id, column_id, position ASC, id ASC);

-- 7. Journal Burndown lookup index
CREATE INDEX IF NOT EXISTS idx_journal_changes_org_field_wp
    ON journal_changes (org_id, field_name, journal_id)
    WHERE field_name IN ('sprint_id', 'status_id', 'story_points', 'estimated_hours');

-- 8. Seed manage_boards & manage_sprints on default Project admin (1) & Member (2) roles in org_id = 1
INSERT INTO role_permissions (org_id, role_id, permission)
SELECT r.org_id, r.id, p.perm
FROM roles r
CROSS JOIN (VALUES ('manage_boards'), ('manage_sprints')) AS p(perm)
WHERE r.org_id = 1 AND r.id IN (1, 2)
ON CONFLICT (role_id, permission) DO NOTHING;
