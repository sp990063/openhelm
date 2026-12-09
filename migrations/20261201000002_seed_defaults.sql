-- Default Organization (id = 1, slug = 'default')
INSERT INTO organizations (id, slug, name, is_default)
VALUES (1, 'default', 'Default Organization', TRUE)
ON CONFLICT (id) DO NOTHING;

-- Initial Admin User Bootstrap (credentials populated via Argon2id by openhelm-db::ensure_admin_bootstrap)
INSERT INTO users (id, org_id, login, firstname, lastname, mail, admin, status, language, first_login)
VALUES (1, 1, 'admin', 'System', 'Administrator', 'admin@openhelm.local', TRUE, 'active', 'en', FALSE)
ON CONFLICT (id) DO NOTHING;

INSERT INTO org_memberships (org_id, user_id, department, job_title)
VALUES (1, 1, 'Administration', 'System Administrator')
ON CONFLICT (org_id, user_id) DO NOTHING;

-- Built-in Roles
INSERT INTO roles (id, org_id, name, role_type, builtin, position) VALUES
    (1, 1, 'Project admin', 'project', 0, 1),
    (2, 1, 'Member',        'project', 0, 2),
    (3, 1, 'Reader',        'project', 0, 3),
    (4, 1, 'Non-member',    'project', 1, 4),
    (5, 1, 'Anonymous',     'project', 2, 5)
ON CONFLICT (id) DO NOTHING;

-- Role Permissions
INSERT INTO role_permissions (org_id, role_id, permission) VALUES
    -- Project admin (1)
    (1, 1, 'view_project'), (1, 1, 'edit_project'), (1, 1, 'select_project_modules'),
    (1, 1, 'manage_members'), (1, 1, 'manage_project_supervisors'), (1, 1, 'manage_versions'),
    (1, 1, 'manage_categories'), (1, 1, 'view_work_packages'), (1, 1, 'add_work_packages'),
    (1, 1, 'edit_work_packages'), (1, 1, 'delete_work_packages'), (1, 1, 'assign_work_packages'),
    (1, 1, 'add_work_package_notes'), (1, 1, 'edit_own_work_package_notes'),
    (1, 1, 'view_internal_comments'), (1, 1, 'add_internal_comments'),
    (1, 1, 'manage_work_package_relations'), (1, 1, 'view_work_package_watchers'),
    (1, 1, 'manage_work_package_watchers'), (1, 1, 'add_attachments'), (1, 1, 'delete_attachments'),
    (1, 1, 'approve_work_packages'), (1, 1, 'view_queries'), (1, 1, 'save_queries'),
    (1, 1, 'manage_public_queries'),
    -- Member (2)
    (1, 2, 'view_project'), (1, 2, 'view_work_packages'), (1, 2, 'add_work_packages'),
    (1, 2, 'edit_work_packages'), (1, 2, 'assign_work_packages'), (1, 2, 'add_work_package_notes'),
    (1, 2, 'edit_own_work_package_notes'), (1, 2, 'view_internal_comments'), (1, 2, 'add_internal_comments'),
    (1, 2, 'manage_work_package_relations'), (1, 2, 'view_work_package_watchers'),
    (1, 2, 'manage_work_package_watchers'), (1, 2, 'add_attachments'),
    (1, 2, 'approve_work_packages'), (1, 2, 'view_queries'), (1, 2, 'save_queries'),
    -- Reader (3)
    (1, 3, 'view_project'), (1, 3, 'view_work_packages'), (1, 3, 'view_queries'),
    -- Non-member (4)
    (1, 4, 'view_project'), (1, 4, 'view_work_packages'),
    -- Anonymous (5)
    (1, 5, 'view_project'), (1, 5, 'view_work_packages')
ON CONFLICT (role_id, permission) DO NOTHING;

-- Default WP Types
INSERT INTO wp_types (id, org_id, name, color, position, is_default, is_milestone, is_standard) VALUES
    (1, 1, 'Task',      '#1A67A3', 1, TRUE,  FALSE, TRUE),
    (2, 1, 'Milestone', '#35C53F', 2, FALSE, TRUE,  FALSE),
    (3, 1, 'Phase',     '#684E9D', 3, FALSE, FALSE, FALSE),
    (4, 1, 'Feature',   '#338800', 4, FALSE, FALSE, FALSE),
    (5, 1, 'Epic',      '#7E22CE', 5, FALSE, FALSE, FALSE),
    (6, 1, 'Bug',       '#C92A2A', 6, FALSE, FALSE, FALSE)
ON CONFLICT (id) DO NOTHING;

-- Default WP Statuses
INSERT INTO wp_statuses (id, org_id, name, color, position, is_default, is_closed, is_readonly, default_done_ratio, category) VALUES
    (1, 1, 'New',              '#1098AD', 1, TRUE,  FALSE, FALSE, 0,   'to_do'),
    (2, 1, 'In progress',      '#F59F00', 2, FALSE, FALSE, FALSE, 30,  'in_progress'),
    (3, 1, 'Pending approval', '#7048E8', 3, FALSE, FALSE, FALSE, 80,  'in_progress'),
    (4, 1, 'Closed',           '#2F9E44', 4, FALSE, TRUE,  TRUE,  100, 'closed'),
    (5, 1, 'Rejected',         '#E03131', 5, FALSE, TRUE,  FALSE, 0,   'closed')
ON CONFLICT (id) DO NOTHING;

-- Default Priorities
INSERT INTO priorities (id, org_id, name, color, position, is_default, active) VALUES
    (1, 1, 'Low',       '#748FFC', 1, FALSE, TRUE),
    (2, 1, 'Normal',    '#1A67A3', 2, TRUE,  TRUE),
    (3, 1, 'High',      '#F76707', 3, FALSE, TRUE),
    (4, 1, 'Immediate', '#C92A2A', 4, FALSE, TRUE)
ON CONFLICT (id) DO NOTHING;

-- Default Workflows (allow transitions across default types for Project admin & Member)
INSERT INTO workflows (org_id, type_id, role_id, old_status_id, new_status_id)
SELECT 1, t.id, r.id, s_old.id, s_new.id
FROM wp_types t
CROSS JOIN roles r
CROSS JOIN wp_statuses s_old
CROSS JOIN wp_statuses s_new
WHERE t.org_id = 1
  AND r.id IN (1, 2)
  AND s_old.org_id = 1
  AND s_new.org_id = 1
  AND s_old.id <> s_new.id
ON CONFLICT DO NOTHING;

-- Synchronize PostgreSQL sequences after explicit-ID seeding
SELECT setval(pg_get_serial_sequence('organizations', 'id'), COALESCE((SELECT MAX(id) FROM organizations), 1), TRUE);
SELECT setval(pg_get_serial_sequence('users', 'id'), COALESCE((SELECT MAX(id) FROM users), 1), TRUE);
SELECT setval(pg_get_serial_sequence('roles', 'id'), COALESCE((SELECT MAX(id) FROM roles), 1), TRUE);
SELECT setval(pg_get_serial_sequence('wp_types', 'id'), COALESCE((SELECT MAX(id) FROM wp_types), 1), TRUE);
SELECT setval(pg_get_serial_sequence('wp_statuses', 'id'), COALESCE((SELECT MAX(id) FROM wp_statuses), 1), TRUE);
SELECT setval(pg_get_serial_sequence('priorities', 'id'), COALESCE((SELECT MAX(id) FROM priorities), 1), TRUE);
