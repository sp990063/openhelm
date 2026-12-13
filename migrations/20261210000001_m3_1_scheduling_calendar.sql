-- M3.1 Visual Scheduling Core: Working Days, Non-Working Days & Scheduling Indexes

CREATE TABLE IF NOT EXISTS working_days (
    org_id      BIGINT PRIMARY KEY REFERENCES organizations(id) ON DELETE CASCADE,
    monday      BOOLEAN NOT NULL DEFAULT TRUE,
    tuesday     BOOLEAN NOT NULL DEFAULT TRUE,
    wednesday   BOOLEAN NOT NULL DEFAULT TRUE,
    thursday    BOOLEAN NOT NULL DEFAULT TRUE,
    friday      BOOLEAN NOT NULL DEFAULT TRUE,
    saturday    BOOLEAN NOT NULL DEFAULT FALSE,
    sunday      BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT chk_working_days_at_least_one
        CHECK (monday OR tuesday OR wednesday OR thursday OR friday OR saturday OR sunday)
);

-- Seed default Monday-Friday working days for all existing organizations
INSERT INTO working_days (org_id)
SELECT id FROM organizations
ON CONFLICT (org_id) DO NOTHING;

CREATE TABLE IF NOT EXISTS non_working_days (
    id          BIGSERIAL PRIMARY KEY,
    org_id      BIGINT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (LENGTH(TRIM(name)) > 0),
    date        DATE NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, date)
);

CREATE INDEX IF NOT EXISTS idx_non_working_days_org_date
    ON non_working_days (org_id, date);

-- Scheduling, Gantt, Calendar & Team Planner query indexes
CREATE INDEX IF NOT EXISTS idx_wp_org_proj_dates
    ON work_packages (org_id, project_id, start_date, due_date);

CREATE INDEX IF NOT EXISTS idx_wp_org_dates_range
    ON work_packages USING GIST (org_id, daterange(start_date, due_date, '[]'))
    WHERE start_date IS NOT NULL AND due_date IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_wp_rel_org_type_from
    ON work_package_relations (org_id, relation_type, from_id);

CREATE INDEX IF NOT EXISTS idx_wp_rel_org_type_to
    ON work_package_relations (org_id, relation_type, to_id);
