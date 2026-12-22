-- M5.2 100k Work Packages Performance Tuning Indexes
-- Forward-only migration adding hierarchy ordering B-tree indexes,
-- composite filter/sort indexes, and Gantt null-sided partial date indexes.

-- 1. Hierarchy tree ordering & keyset cursor B-tree indexes
CREATE INDEX IF NOT EXISTS idx_wp_org_proj_hier_arr
    ON work_packages (org_id, project_id, (string_to_array(hierarchy_path::text, '.')::bigint[]), id);

CREATE INDEX IF NOT EXISTS idx_wp_org_hier_arr
    ON work_packages (org_id, (string_to_array(hierarchy_path::text, '.')::bigint[]), id);

-- 2. Saved Query composite filter & sort indexes
CREATE INDEX IF NOT EXISTS idx_wp_org_proj_status_updated
    ON work_packages (org_id, project_id, status_id, updated_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_updated
    ON work_packages (org_id, project_id, updated_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_wp_org_updated
    ON work_packages (org_id, updated_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_due_id
    ON work_packages (org_id, project_id, due_date ASC NULLS LAST, id ASC);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_type_status
    ON work_packages (org_id, project_id, type_id, status_id);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_assignee_status
    ON work_packages (org_id, project_id, assigned_to_id, status_id);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_priority
    ON work_packages (org_id, project_id, priority_id, id DESC);

CREATE INDEX IF NOT EXISTS idx_wp_org_priority_due
    ON work_packages (org_id, priority_id DESC, due_date ASC, id ASC);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_priority_due
    ON work_packages (org_id, project_id, priority_id DESC, due_date ASC, id ASC);

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_version
    ON work_packages (org_id, project_id, version_id, id DESC);

-- 3. Gantt dates_interval partial indexes for single-sided date bounds
CREATE INDEX IF NOT EXISTS idx_wp_org_proj_start_only
    ON work_packages (org_id, project_id, start_date)
    WHERE start_date IS NOT NULL AND due_date IS NULL;

CREATE INDEX IF NOT EXISTS idx_wp_org_proj_due_only
    ON work_packages (org_id, project_id, due_date)
    WHERE start_date IS NULL AND due_date IS NOT NULL;
