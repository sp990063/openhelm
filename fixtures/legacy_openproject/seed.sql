-- Synthetic Legacy OpenProject Deterministic Seed Data
-- Plaintext password for all seeded bcrypt users: LegacyPass123!

-- 1. Users & Groups (8 rows: 5 Users, 1 DeletedUser, 2 Groups)
INSERT INTO users (id, login, firstname, lastname, mail, admin, status, language, type, identity_url, ldap_auth_source_id, first_login) VALUES
    (1,  'admin',         'Legacy',  'Admin',     'admin@legacy.example.org',        TRUE,  1, 'en',    'User',        NULL,                        NULL, FALSE),
    (2,  'legacy_alice',  'Alice',   'Legacy',    'legacy_alice@example.org',        FALSE, 1, 'zh-HK', 'User',        NULL,                        NULL, FALSE),
    (3,  'legacy_bob',    'Bob',     'Builder',   'legacy_bob@example.org',          FALSE, 1, 'en',    'User',        'corp-oidc:legacy-sub-bob',  NULL, FALSE),
    (4,  'legacy_carol',  'Carol',   'Ldap',      'legacy_carol@example.org',        FALSE, 1, 'en',    'User',        NULL,                        1,    FALSE),
    (5,  'legacy_locked', 'Locked',  'User',      'legacy_locked@example.org',       FALSE, 3, 'en',    'User',        NULL,                        NULL, TRUE),
    (6,  '',              'Deleted', 'User',      '',                                FALSE, 5, 'en',    'DeletedUser', NULL,                        NULL, FALSE),
    (10, '',              '',        'Legacy Core Team', '',                         FALSE, 1, 'en',    'Group',       NULL,                        NULL, FALSE),
    (11, '',              '',        'Legacy QA Guild',  '',                         FALSE, 1, 'en',    'Group',       NULL,                        NULL, FALSE);

-- Real bcrypt hashes for plaintext password "LegacyPass123!"
INSERT INTO user_passwords (id, user_id, hashed_password, type) VALUES
    (1, 2, '$2b$10$ZAu1g7wtvzpGWuVxORw6NOBP3hK0JcwzjpKPbcYqVPGTKF1F89fJm', 'UserPassword::Bcrypt'),
    (2, 3, '$2a$10$E/rH8xO/H4gYfiXN0MO05OFYA0muRkGntOTUfrySxHRJDwy9Jh4qm', 'UserPassword::Bcrypt'),
    (3, 5, '$2b$10$E/rH8xO/H4gYfiXN0MO05OFYA0muRkGntOTUfrySxHRJDwy9Jh4qm', 'UserPassword::Bcrypt');

-- 2. Auth Providers & LDAP Auth Sources & Links
INSERT INTO auth_providers (id, type, slug, display_name, available, limit_self_registration, options, creator_id) VALUES
    (1, 'OpenIDConnect::Provider', 'corp-oidc', 'Corporate OIDC', TRUE, FALSE,
     '{"issuer_url":"http://localhost:8081/default","client_id":"openhelm-legacy-oidc","client_secret":"legacy-secret","scopes":["openid","profile","email"]}'::jsonb, 1);

INSERT INTO ldap_auth_sources (id, name, host, port, account, account_password, base_dn, attr_login, attr_firstname, attr_lastname, attr_mail, onthefly_register, tls_mode, verify_peer, filter_string) VALUES
    (1, 'Corporate AD', 'localhost', 3890, 'uid=admin,ou=people,dc=openhelm,dc=local', 'openhelm_ldap_admin', 'dc=openhelm,dc=local',
     'uid', 'givenName', 'sn', 'mail', TRUE, 0, FALSE, '(uid={login})');

INSERT INTO user_auth_provider_links (id, user_id, auth_provider_id, external_id) VALUES
    (1, 2, 1, 'legacy-sub-alice');

INSERT INTO group_users (group_id, user_id) VALUES
    (10, 2),
    (10, 3),
    (11, 4);

-- 3. Roles & Permissions (21 perms: 18 valid + 3 OOS)
INSERT INTO roles (id, name, type, builtin, position) VALUES
    (1, 'Non member',       'Role',        1, 1),
    (2, 'Anonymous',        'Role',        2, 2),
    (3, 'Legacy Manager',   'ProjectRole', 0, 3),
    (4, 'Legacy Developer', 'ProjectRole', 0, 4),
    (5, 'Legacy Viewer',    'ProjectRole', 0, 5);

INSERT INTO role_permissions (role_id, permission) VALUES
    -- Role 3: Legacy Manager (12 + 6 agile valid + 3 OOS)
    (3, 'view_project'), (3, 'edit_project'), (3, 'manage_members'),
    (3, 'manage_versions'), (3, 'manage_categories'), (3, 'view_work_packages'),
    (3, 'add_work_packages'), (3, 'edit_work_packages'), (3, 'assign_work_packages'),
    (3, 'view_internal_comments'), (3, 'add_internal_comments'), (3, 'manage_public_queries'),
    (3, 'manage_board_views'), (3, 'show_board_views'), (3, 'view_sprints'),
    (3, 'create_sprints'), (3, 'start_complete_sprint'), (3, 'manage_sprint_items'),
    (3, 'view_wiki_pages'), (3, 'edit_wiki_pages'), (3, 'view_wiki_edits'),
    (3, 'log_time'), (3, 'view_time_entries'), (3, 'log_costs'), (3, 'view_cost_entries'),
    (3, 'view_hourly_rates'), (3, 'view_cost_rates'), (3, 'edit_hourly_rates'),
    (3, 'view_meetings'), (3, 'manage_news'), (3, 'view_budgets'),
    -- Role 4: Legacy Developer (4 + 2 agile + 3 v3 valid)
    (4, 'view_project'), (4, 'view_work_packages'), (4, 'add_work_packages'), (4, 'edit_work_packages'),
    (4, 'show_board_views'), (4, 'view_sprints'),
    (4, 'view_wiki_pages'), (4, 'log_time'), (4, 'view_time_entries'),
    -- Role 5: Legacy Viewer (2 valid; intentionally lacks view_internal_comments)
    (5, 'view_project'), (5, 'view_work_packages');

-- 4. Projects & Enabled Modules
INSERT INTO projects (id, name, description, public, parent_id, identifier, active, lft, rgt, status_code, status_explanation) VALUES
    (1, 'Legacy Alpha',      'Root legacy project for M1.3 verification', TRUE,  NULL, 'legacy-alpha',      TRUE,  1, 6, 0, 'On schedule'),
    (2, 'Legacy Alpha Sub',  'Child subproject under Legacy Alpha',        FALSE, 1,    'legacy-alpha-sub',  TRUE,  2, 5, 1, 'Dependency risk'),
    (3, 'Legacy Alpha Leaf', 'Grandchild leaf project under Alpha Sub',    FALSE, 2,    'legacy-alpha-leaf', TRUE,  3, 4, 2, 'Blocked by upstream'),
    (4, 'Legacy Beta',       'Archived legacy project',                    FALSE, NULL, 'legacy-beta',       FALSE, 7, 8, 4, 'Completed');

INSERT INTO enabled_modules (project_id, name) VALUES
    -- Project 1: 8 valid + 6 OOS
    (1, 'work_package_tracking'), (1, 'gantt'), (1, 'board_view'), (1, 'backlogs'),
    (1, 'calendar_view'), (1, 'team_planner_view'), (1, 'wiki'), (1, 'costs'),
    (1, 'meetings'), (1, 'news'), (1, 'forums'), (1, 'documents'), (1, 'budgets'), (1, 'storages'),
    -- Project 2: 2 valid + 2 OOS
    (2, 'work_package_tracking'), (2, 'gantt'), (2, 'meetings'), (2, 'documents'),
    -- Project 3: 1 valid
    (3, 'work_package_tracking'),
    -- Project 4: 1 valid + 1 OOS
    (4, 'work_package_tracking'), (4, 'news');

-- 5. Members & Member Roles (with inherited_from referencing member_roles.id)
INSERT INTO members (id, user_id, project_id) VALUES
    (1, 10, 1), -- Group Legacy Core Team on Project 1
    (2, 2,  1), -- Alice on Project 1
    (3, 3,  1), -- Bob on Project 1
    (4, 11, 2), -- Group Legacy QA Guild on Project 2
    (5, 4,  2), -- Carol on Project 2
    (6, 2,  4); -- Alice on Project 4

INSERT INTO member_roles (id, member_id, role_id, inherited_from) VALUES
    (1, 1, 4, NULL), -- Group 10 direct Developer
    (2, 2, 3, NULL), -- Alice direct Manager
    (3, 2, 4, 1),    -- Alice inherited Developer from Group 10 (member_roles.id = 1)
    (4, 3, 4, 1),    -- Bob inherited Developer from Group 10 (member_roles.id = 1)
    (5, 4, 5, NULL), -- Group 11 direct Viewer
    (6, 5, 5, 5),    -- Carol inherited Viewer from Group 11 (member_roles.id = 5)
    (7, 6, 3, NULL); -- Alice direct Manager on Project 4

-- 6. Metadata: Colors, Types, Statuses, Workflows, Enumerations, Categories, Versions
INSERT INTO colors (id, name, hexcode) VALUES
    (1, 'Blue',   '#1A67A3'),
    (2, 'Green',  '#35C53F'),
    (3, 'Amber',  '#F59F00'),
    (4, 'Red',    '#C92A2A'),
    (5, 'Purple', '#7E22CE'),
    (6, 'Teal',   '#1098AD');

INSERT INTO types (id, name, position, is_in_roadmap, is_milestone, is_default, is_standard, color_id, description) VALUES
    (1, 'Task',               1, TRUE,  FALSE, TRUE,  TRUE,  1, 'Standard legacy task'),
    (2, 'Milestone',          2, TRUE,  TRUE,  FALSE, FALSE, 2, 'Legacy milestone'),
    (3, 'Feature',            3, TRUE,  FALSE, FALSE, FALSE, 5, 'Legacy feature'),
    (4, 'Legacy Custom Type', 4, FALSE, FALSE, FALSE, FALSE, 6, 'Custom migrated type');

INSERT INTO projects_types (project_id, type_id) VALUES
    (1, 1), (1, 2), (1, 3), (1, 4),
    (2, 1), (2, 4),
    (3, 1), (3, 2);

INSERT INTO statuses (id, name, is_closed, is_default, is_readonly, position, default_done_ratio, color_id) VALUES
    (1, 'New',         FALSE, TRUE,  FALSE, 1, 0,   6),
    (2, 'In progress', FALSE, FALSE, FALSE, 2, 30,  3),
    (3, 'Closed',      TRUE,  FALSE, TRUE,  3, 100, 2),
    (4, 'Legacy UAT',  FALSE, FALSE, FALSE, 4, 80,  5);

INSERT INTO workflows (id, type_id, old_status_id, new_status_id, role_id, assignee, author) VALUES
    (1,  1, 1, 2, 3, FALSE, FALSE),
    (2,  1, 2, 3, 3, FALSE, FALSE),
    (3,  1, 1, 2, 4, FALSE, FALSE),
    (4,  1, 2, 4, 3, FALSE, FALSE),
    (5,  3, 1, 2, 3, FALSE, FALSE),
    (6,  3, 2, 3, 3, FALSE, FALSE),
    (7,  3, 1, 2, 4, FALSE, FALSE),
    (8,  4, 1, 4, 3, FALSE, FALSE),
    (9,  4, 4, 3, 3, FALSE, FALSE),
    (10, 2, 1, 3, 3, FALSE, FALSE);

INSERT INTO enumerations (id, name, position, is_default, type, active, color_id) VALUES
    (1, 'Low',         1, FALSE, 'IssuePriority',     TRUE, 1),
    (2, 'Normal',      2, TRUE,  'IssuePriority',     TRUE, 2),
    (3, 'High',        3, FALSE, 'IssuePriority',     TRUE, 3),
    (4, 'Immediate',   4, FALSE, 'IssuePriority',     TRUE, 4),
    (5, 'Development', 1, TRUE,  'TimeEntryActivity', TRUE, 1);

INSERT INTO enumerations (id, name, position, is_default, type, active, project_id, color_id) VALUES
    (6, 'Legacy Audit', 2, FALSE, 'TimeEntryActivity', TRUE, 1, 1);

INSERT INTO categories (id, project_id, name, assigned_to_id) VALUES
    (1, 1, 'Backend', 2),
    (2, 1, 'Frontend', 3),
    (3, 2, 'QA', 4);

INSERT INTO versions (id, project_id, name, description, start_date, effective_date, status, sharing) VALUES
    (1, 1, 'v1.0-legacy', 'First legacy release', '2026-01-01', '2026-06-30', 'open',   'tree'),
    (2, 1, 'v0.9-archive','Closed beta release',  '2025-10-01', '2025-12-31', 'closed', 'none');

-- 7. Custom Fields, Options & Values
INSERT INTO custom_fields (id, type, name, field_format, regexp, min_length, max_length, is_required, is_for_all, is_filter, searchable, editable, multi_value, admin_only, default_value, position) VALUES
    (1, 'WorkPackageCustomField', 'Ref Code',          'string', '^[A-Z]+-[0-9]+$', 3, 32, FALSE, TRUE,  TRUE, TRUE,  TRUE, FALSE, FALSE, NULL, 1),
    (2, 'WorkPackageCustomField', 'Impact Areas',      'list',   NULL,              NULL, NULL, FALSE, TRUE, TRUE, FALSE, TRUE, TRUE, FALSE, NULL, 2),
    (3, 'WorkPackageCustomField', 'Risk Level',        'list',   NULL,              NULL, NULL, FALSE, TRUE, TRUE, FALSE, TRUE, FALSE, FALSE, '1',  3),
    (4, 'WorkPackageCustomField', 'Story Weight',      'int',    NULL,              NULL, NULL, FALSE, FALSE, TRUE, FALSE, TRUE, FALSE, FALSE, NULL, 4),
    (5, 'WorkPackageCustomField', 'Security Reviewed', 'bool',   NULL,              NULL, NULL, FALSE, TRUE, TRUE, FALSE, TRUE, FALSE, FALSE, '0',  5),
    (6, 'ProjectCustomField',     'Cost Center',       'string', NULL,              NULL, NULL, FALSE, TRUE, TRUE, FALSE, TRUE, FALSE, FALSE, NULL, 6),
    (7, 'TimeEntryCustomField',   'Billing Tag',       'string', NULL,              NULL, NULL, FALSE, TRUE, TRUE, FALSE, TRUE, FALSE, FALSE, NULL, 7);

INSERT INTO custom_options (id, custom_field_id, position, default_value, value) VALUES
    (1, 3, 1, TRUE,  'Low'),
    (2, 3, 2, FALSE, 'Medium'),
    (3, 3, 3, FALSE, 'High'),
    (4, 2, 1, FALSE, 'Backend'),
    (5, 2, 2, FALSE, 'Database'),
    (6, 2, 3, FALSE, 'Auth');

INSERT INTO custom_fields_projects (custom_field_id, project_id) VALUES
    (4, 1),
    (4, 2);

INSERT INTO custom_fields_types (custom_field_id, type_id) VALUES
    (4, 1),
    (4, 3);

INSERT INTO custom_values (id, customized_type, customized_id, custom_field_id, value) VALUES
    (1,  'Project',     1,    6, 'CC-ALPHA'),
    (2,  'WorkPackage', 101,  1, 'LEG-101'),
    (3,  'WorkPackage', 101,  2, '4'),
    (4,  'WorkPackage', 101,  2, '5'),
    (5,  'WorkPackage', 101,  3, '3'),
    (6,  'WorkPackage', 101,  4, '13'),
    (7,  'WorkPackage', 101,  5, 't'),
    (8,  'WorkPackage', 1234, 1, 'LEG-1234'),
    (9,  'WorkPackage', 1234, 3, '2'),
    (10, 'WorkPackage', 1234, 5, '1'),
    (11, 'WorkPackage', 1240, 1, 'LEG-1240'),
    (12, 'WorkPackage', 1240, 3, '1'),
    (13, 'TimeEntry',   1,    7, 'BILL-ALPHA');

-- 7b. Working Days, Non-Working Days & Multi-Active Sprints (M3.2 v2)
INSERT INTO settings (id, name, value) VALUES
    (1, 'working_days', E'---\n- 1\n- 2\n- 3\n- 4\n- 6\n'),
    (2, 'costs_currency', 'HKD');

INSERT INTO non_working_days (id, name, date) VALUES
    (1, 'Legacy Foundation Holiday', '2026-02-16'),
    (2, 'Legacy Team Offsite',       '2026-03-09');

INSERT INTO sprints (id, project_id, name, status, start_date, finish_date, sharing, started_at, completed_at) VALUES
    (1, 1, 'Legacy Sprint Alpha', 'active',      '2026-02-01', '2026-02-14', 'none', '2026-02-01 08:00:00', NULL),
    (2, 1, 'Legacy Sprint Beta',  'active',      '2026-02-10', '2026-02-25', 'none', '2026-02-10 08:00:00', NULL),
    (3, 1, 'Legacy Sprint Next',  'in_planning', '2026-03-01', '2026-03-14', 'none', NULL, NULL);

INSERT INTO sprint_goals (id, sprint_id, text) VALUES
    (1, 1, 'Deliver core architecture and subtask spec'),
    (2, 2, 'Finish critical migration task');

-- 8. Work Packages (6 rows, gapped #ids, MAX(id) = 1250 -> next created is #1251)
INSERT INTO work_packages (id, type_id, project_id, subject, description, start_date, due_date, duration, category_id, status_id, assigned_to_id, priority_id, version_id, author_id, lock_version, done_ratio, estimated_hours, parent_id, responsible_id, schedule_manually, story_points, sprint_id, position) VALUES
    (101,  1, 1, 'Legacy Architecture Root',     'Root package authored by deleted user', '2026-02-01', '2026-02-28', 28, 1, 2, 2, 3, 1, 6, 2, 40, 24.0, NULL, 2, TRUE,  8, 1, 1),
    (102,  1, 1, 'Legacy Subtask Spec',          'Child of #101',                         '2026-02-02', '2026-02-10', 9,  2, 1, 3, 2, 1, 2, 0, 0,  8.0,  101,  2, TRUE,  3, 1, 2),
    (1234, 3, 1, 'Critical Core Migration Task', '<p>Migrate <strong>core</strong> engine &amp; verify #101</p>', '2026-02-11', '2026-02-25', 15, 1, 2, 3, 4, 1, 2, 1, 60, 16.0, 102, 2, TRUE,  5, 2, 1),
    (1240, 4, 2, 'Subproject UAT Deliverable',   'Root in Legacy Alpha Sub',              '2026-03-01', '2026-03-15', 15, 3, 4, 2, 2, NULL, 4, 0, 80, 12.0, NULL, 4, FALSE, 5, NULL, 1),
    (1245, 1, 2, 'Subproject Child Verification','Child of #1240',                        '2026-03-02', '2026-03-10', 9,  3, 1, 4, 1, NULL, 2, 0, 0,  4.0,  1240, NULL, TRUE, 2, NULL, 2),
    (1250, 2, 3, 'Leaf Milestone Gate',          'Root milestone in Legacy Alpha Leaf',   '2026-04-01', '2026-04-01', 1,  NULL, 1, 3, 2, NULL, 3, 0, 0, 0.0, NULL, NULL, TRUE, 1, NULL, 1);

-- 9. Relations (all 8 OpenHelm semantic types + lag; strictly DAG-acyclic, no ancestor-descendant precedes/follows)
INSERT INTO relations (id, from_id, to_id, relation_type, lag, description) VALUES
    (1, 102,  101,  'relates',    NULL, 'Related root context'),
    (2, 1245, 102,  'follows',    2,    'Follows subtask with 2-day lag'),
    (3, 102,  1240, 'precedes',   3,    'Precedes subproject UAT by 3 days'),
    (4, 1240, 1234, 'blocked',    NULL, 'Legacy reversed blocked -> OpenHelm blocks 1234->1240'),
    (5, 1250, 1240, 'duplicated', NULL, 'Legacy reversed duplicated -> OpenHelm duplicates 1240->1250'),
    (6, 1245, 101,  'includes',   NULL, 'Includes verification'),
    (7, 1245, 1250, 'partof',     NULL, 'Part of milestone'),
    (8, 1250, 1234, 'required',   NULL, 'Legacy reversed required -> OpenHelm requires 1234->1250');

-- 10. Journals (8 WP + 3 OOS) & Journal Snapshot Data
INSERT INTO work_package_journals (id, type_id, project_id, subject, description, start_date, due_date, duration, category_id, status_id, assigned_to_id, priority_id, version_id, author_id, done_ratio, estimated_hours, parent_id, responsible_id, story_points, sprint_id) VALUES
    (1, 1, 1, 'Legacy Architecture Root', 'Initial draft', '2026-02-01', '2026-02-28', 28, 1, 1, 2, 2, 1, 6, 0, 24.0, NULL, 2, 5, NULL),
    (2, 1, 1, 'Legacy Architecture Root', 'Root package authored by deleted user', '2026-02-01', '2026-02-28', 28, 1, 2, 2, 3, 1, 6, 40, 24.0, NULL, 2, 8, 1),
    (3, 1, 1, 'Legacy Architecture Root', 'Root package authored by deleted user', '2026-02-01', '2026-02-28', 28, 1, 2, 2, 3, 1, 6, 40, 24.0, NULL, 2, 8, 1),
    (4, 1, 1, 'Legacy Subtask Spec', 'Child of #101', '2026-02-02', '2026-02-10', 9, 2, 1, 3, 2, 1, 2, 0, 8.0, 101, 2, 3, 1),
    (5, 3, 1, 'Critical Core Migration Task', '<p>Initial spec</p>', '2026-02-11', '2026-02-25', 15, 1, 1, 3, 4, 1, 2, 0, 16.0, 102, 2, 5, NULL),
    (6, 3, 1, 'Critical Core Migration Task', '<p>Migrate <strong>core</strong> engine &amp; verify #101</p>', '2026-02-11', '2026-02-25', 15, 1, 2, 3, 4, 1, 2, 60, 16.0, 102, 2, 5, 2),
    (7, 4, 2, 'Subproject UAT Deliverable', 'Root in Legacy Alpha Sub', '2026-03-01', '2026-03-15', 15, 3, 4, 2, 2, NULL, 4, 80, 12.0, NULL, 4, 5, NULL),
    (8, 1, 2, 'Subproject Child Verification', 'Child of #1240', '2026-03-02', '2026-03-10', 9, 3, 1, 4, 1, NULL, 2, 0, 4.0, 1240, NULL, 2, NULL),
    (9, 2, 3, 'Leaf Milestone Gate', 'Root milestone in Legacy Alpha Leaf', '2026-04-01', '2026-04-01', 1, NULL, 1, 3, 2, NULL, 3, 0, 0.0, NULL, NULL, 1, NULL);

INSERT INTO journals (id, journable_type, journable_id, user_id, notes, restricted, version, data_id, data_type, validity_period, created_at, updated_at) VALUES
    (1,  'WorkPackage', 101,  6, 'Initial creation by legacy user', FALSE, 1, 1, 'WorkPackageJournal', '[2026-02-01 09:00:00+00, 2026-02-02 10:00:00+00)', '2026-02-01 09:00:00', '2026-02-01 09:00:00'),
    (2,  'WorkPackage', 101,  2, '<p>Updated status and <strong>risk</strong> for #102</p>', FALSE, 2, 2, 'WorkPackageJournal', '[2026-02-02 10:00:00+00, 2026-02-03 11:00:00+00)', '2026-02-02 10:00:00', '2026-02-02 10:00:00'),
    (3,  'WorkPackage', 101,  2, 'Internal note: check security signoff before release', TRUE, 3, 3, 'WorkPackageJournal', '[2026-02-03 11:00:00+00,)', '2026-02-03 11:00:00', '2026-02-03 11:00:00'),
    (4,  'WorkPackage', 102,  2, NULL, FALSE, 1, 4, 'WorkPackageJournal', '[2026-02-02 09:00:00+00,)', '2026-02-02 09:00:00', '2026-02-02 09:00:00'),
    (5,  'WorkPackage', 1234, 2, 'Created critical task', FALSE, 1, 5, 'WorkPackageJournal', '[2026-02-11 08:00:00+00, 2026-02-12 09:00:00+00)', '2026-02-11 08:00:00', '2026-02-11 08:00:00'),
    (6,  'WorkPackage', 1234, 2, 'Internal security review passed; checklist attached', TRUE, 2, 6, 'WorkPackageJournal', '[2026-02-12 09:00:00+00,)', '2026-02-12 09:00:00', '2026-02-12 09:00:00'),
    (7,  'WorkPackage', 1240, 4, NULL, FALSE, 1, 7, 'WorkPackageJournal', '[2026-03-01 09:00:00+00,)', '2026-03-01 09:00:00', '2026-03-01 09:00:00'),
    (8,  'WorkPackage', 1245, 2, NULL, FALSE, 1, 8, 'WorkPackageJournal', '[2026-03-02 09:00:00+00,)', '2026-03-02 09:00:00', '2026-03-02 09:00:00'),
    (9,  'WorkPackage', 1250, 3, NULL, FALSE, 1, 9, 'WorkPackageJournal', '[2026-04-01 09:00:00+00,)', '2026-04-01 09:00:00', '2026-04-01 09:00:00'),
    -- OOS polymorphic journals
    (10, 'Meeting',     1,    2, 'Meeting journal should be skipped', FALSE, 1, NULL, NULL, '[2026-02-01 09:00:00+00,)', '2026-02-01 09:00:00', '2026-02-01 09:00:00'),
    (11, 'News',        1,    2, 'News journal should be skipped',    FALSE, 1, NULL, NULL, '[2026-02-01 09:00:00+00,)', '2026-02-01 09:00:00', '2026-02-01 09:00:00'),
    (12, 'Document',    1,    2, 'Doc journal should be skipped',     FALSE, 1, NULL, NULL, '[2026-02-01 09:00:00+00,)', '2026-02-01 09:00:00', '2026-02-01 09:00:00');

INSERT INTO customizable_journals (id, journal_id, custom_field_id, value) VALUES
    (1, 1, 1, 'LEG-101'),
    (2, 2, 1, 'LEG-101'),
    (3, 2, 3, '3'),
    (4, 6, 1, 'LEG-1234');

INSERT INTO attachable_journals (id, journal_id, attachment_id, filename) VALUES
    (1, 2, 1, 'architecture-spec.txt'),
    (2, 6, 2, 'release-checklist.md');

-- 11. Attachments (3 WP + 2 OOS)
INSERT INTO attachments (id, container_id, container_type, filename, disk_filename, filesize, content_type, digest, downloads, author_id, description, file) VALUES
    (1, 101,  'WorkPackage', 'architecture-spec.txt', 'architecture-spec.txt', 183,  'text/plain',               'legacy_md5_placeholder_1', 2, 2, 'Architecture spec', 'architecture-spec.txt'),
    (2, 1234, 'WorkPackage', 'release-checklist.md',  'release-checklist.md',  232,  'text/markdown',            'legacy_md5_placeholder_2', 1, 2, 'Release checklist', 'release-checklist.md'),
    (3, 1240, 'WorkPackage', 'sample-binary.bin',     'sample-binary.bin',     4096, 'application/octet-stream', 'legacy_md5_placeholder_3', 0, 4, 'Binary artifact',   'sample-binary.bin'),
    (4, 1,    'Document',    'legacy-doc.txt',        'legacy-doc.txt',        63,   'text/plain',               'legacy_md5_placeholder_4', 0, 2, 'OOS Document file', 'legacy-doc.txt'),
    (5, 1,    'Meeting',     'meeting-notes.txt',     'meeting-notes.txt',     62,   'text/plain',               'legacy_md5_placeholder_5', 0, 2, 'OOS Meeting file',  'meeting-notes.txt'),
    (6, 2,    'WikiPage',    'wiki-diagram.txt',      'wiki-diagram.txt',      157,  'text/plain',               'legacy_md5_placeholder_6', 0, 2, 'Wiki diagram notes','wiki-diagram.txt');

-- 12. Watchers (3 WP + 1 WikiPage + 2 OOS)
INSERT INTO watchers (id, watchable_type, watchable_id, user_id) VALUES
    (1, 'WorkPackage', 101,  2),
    (2, 'WorkPackage', 1234, 2),
    (3, 'WorkPackage', 1234, 3),
    (4, 'Meeting',     1,    2),
    (5, 'News',        1,    3),
    (6, 'WikiPage',    2,    2);

-- 13. Saved Queries & Views (2 user queries + 4 hidden board column queries)
INSERT INTO queries (id, project_id, name, filters, user_id, public, column_names, sort_criteria, group_by, display_sums, timeline_visible, show_hierarchies, include_subprojects, starred, timeline_zoom_level, hidden) VALUES
    (1, 1, 'Legacy Critical Ref Query',
     E'---\nstatus_id:\n  :operator: o\n  :values: []\ncf_1:\n  :operator: "="\n  :values:\n  - LEG-1234\n',
     2, TRUE,
     E'---\n- :id\n- :subject\n- :status\n- :cf_1\n',
     E'---\n- - :id\n  - :desc\n',
     'status', FALSE, TRUE, TRUE, TRUE, TRUE, 1, FALSE),
    (2, NULL, 'My Legacy Assignments',
     E'---\nassigned_to_id:\n  :operator: "="\n  :values:\n  - me\n',
     2, FALSE,
     E'---\n- :id\n- :subject\n- :status\n- :priority\n',
     E'---\n- - :updated_at\n  - :desc\n',
     NULL, TRUE, FALSE, TRUE, TRUE, FALSE, 0, FALSE),
    (3, 1, 'New',
     E'---\nstatus_id:\n  :operator: "="\n  :values:\n  - "1"\n',
     2, TRUE, NULL, NULL, NULL, FALSE, FALSE, TRUE, TRUE, FALSE, 0, TRUE),
    (4, 1, 'In progress',
     E'---\nstatus_id:\n  :operator: "="\n  :values:\n  - "2"\n',
     2, TRUE, NULL, NULL, NULL, FALSE, FALSE, TRUE, TRUE, FALSE, 0, TRUE),
    (5, 1, 'Triage',
     E'---\nmanual_sort:\n  :operator: "="\n  :values: []\n',
     2, TRUE, NULL, NULL, NULL, FALSE, FALSE, TRUE, TRUE, FALSE, 0, TRUE),
    (6, 1, 'Ready',
     E'---\nmanual_sort:\n  :operator: "="\n  :values: []\n',
     2, TRUE, NULL, NULL, NULL, FALSE, FALSE, TRUE, TRUE, FALSE, 0, TRUE);

INSERT INTO views (id, query_id, type, options) VALUES
    (1, 1, 'work_packages_table', '{"highlighting_mode":"priority"}'::jsonb),
    (2, 2, 'work_packages_table', '{}'::jsonb);

-- 13b. Agile Boards & Ordered Cards (2 Boards::Grid + Grids::Overview + Grids::MyPage)
INSERT INTO grids (id, type, project_id, user_id, name, options, linked_type, linked_id, column_count, row_count) VALUES
    (1, 'Boards::Grid', 1, 2, 'Legacy Status Kanban', '{"type":"action","attribute":"status","filters":[]}', NULL, NULL, 2, 1),
    (2, 'Boards::Grid', 1, 2, 'Legacy Sprint Free Board', '{"type":"free"}', 'Sprint', 1, 2, 1),
    (3, 'Grids::Overview', 1, NULL, 'Legacy Overview Grid', '{}', NULL, NULL, 2, 2),
    (4, 'Grids::MyPage', NULL, 2, 'Alice My Page', '{}', NULL, NULL, 4, 4);

INSERT INTO grid_widgets (id, grid_id, start_row, end_row, start_column, end_column, identifier, options) VALUES
    (1, 1, 1, 2, 1, 2, 'work_package_query', '{"queryId":3,"queryName":"New","filters":[{"status":{"operator":"=","values":["1"]}}]}'),
    (2, 1, 1, 2, 2, 3, 'work_package_query', '{"queryId":4,"queryName":"In progress","filters":[{"status":{"operator":"=","values":["2"]}}]}'),
    (3, 2, 1, 2, 1, 2, 'work_package_query', '{"queryId":5,"queryName":"Triage"}'),
    (4, 2, 1, 2, 2, 3, 'work_package_query', '{"queryId":6,"queryName":"Ready"}'),
    (5, 3, 1, 2, 1, 2, 'project_description', '{}'),
    (6, 3, 1, 2, 2, 3, 'subitems', '{}'),
    (7, 3, 2, 3, 1, 2, 'news', '{}'),
    (8, 4, 1, 2, 1, 3, 'work_packages_assigned', '{}'),
    (9, 4, 2, 3, 1, 3, 'custom_text', '{"name":"Notes","text":"<p>Hello <strong>Team</strong></p>"}'),
    (10, 4, 3, 4, 1, 2, 'documents', '{}');

INSERT INTO ordered_work_packages (id, query_id, work_package_id, position) VALUES
    (1, 3, 102,  0),
    (2, 4, 101,  0),
    (3, 4, 1234, 1),
    (4, 5, 101,  0),
    (5, 6, 102,  0);

-- 14. Populated Out-of-Scope Legacy Tables (14 rows total across 9 tables)
INSERT INTO meetings (id, title, project_id, author_id) VALUES
    (1, 'Weekly Legacy Sync', 1, 2),
    (2, 'Subproject Kickoff', 2, 4);

INSERT INTO meeting_participants (id, meeting_id, user_id, invited, attended) VALUES
    (1, 1, 2, TRUE, TRUE),
    (2, 1, 3, TRUE, FALSE);

INSERT INTO news (id, project_id, title, summary, description, author_id) VALUES
    (1, 1, 'Legacy Alpha Kickoff', 'Project started', 'Must not migrate', 2),
    (2, 4, 'Legacy Beta Archived', 'Closed', 'Must not migrate', 2);

INSERT INTO forums (id, project_id, name, description) VALUES
    (1, 1, 'General Discussion', 'OOS Forum');

INSERT INTO messages (id, forum_id, subject, content, author_id) VALUES
    (1, 1, 'Welcome thread', 'First post', 2),
    (2, 1, 'Reply thread',   'Second post', 3);

INSERT INTO documents (id, project_id, title, description) VALUES
    (1, 1, 'Legacy Spec Doc', 'OOS document'),
    (2, 2, 'Subproject Doc',  'OOS document');

INSERT INTO budgets (id, project_id, author_id, subject, description) VALUES
    (1, 1, 2, 'FY26 Legacy Budget', 'OOS budget');

INSERT INTO labor_budget_items (id, budget_id, user_id, hours, comments) VALUES
    (1, 1, 2, 120.0, 'Engineering hours');

INSERT INTO material_budget_items (id, budget_id, units, comments) VALUES
    (1, 1, 10.0, 'Cloud seats');

-- 15. M4.2 Migrator v3 Wiki & Time & Costs Seed Data
INSERT INTO wikis (id, project_id, start_page, status) VALUES
    (1, 1, 'home', 1);

INSERT INTO wiki_pages (id, wiki_id, title, slug, parent_id, protected, author_id, lock_version, text, created_at, updated_at) VALUES
    (1, 1, 'Home', 'home', NULL, TRUE, 6, 1, '<p>Welcome to <strong>Legacy Alpha</strong> Wiki! See #1234.</p>', '2026-02-01 10:00:00', '2026-02-01 10:00:00'),
    (2, 1, 'Architecture Guide', 'architecture-guide', 1, FALSE, 2, 2, E'h1. Architecture\n\nLinked to #101 and #1234.', '2026-02-02 10:00:00', '2026-02-03 10:00:00');

INSERT INTO wiki_page_journals (id, author_id, text) VALUES
    (1, 6, '<p>Welcome to <strong>Legacy Alpha</strong> Wiki! See #1234.</p>'),
    (2, 2, E'h1. Architecture\n\nInitial draft for #101.'),
    (3, 2, E'h1. Architecture\n\nLinked to #101 and #1234.');

INSERT INTO journals (id, journable_type, journable_id, user_id, notes, restricted, version, data_id, data_type, validity_period, created_at, updated_at) VALUES
    (13, 'WikiPage', 1, 6, 'Initial wiki home', FALSE, 1, 1, 'WikiPageJournal', '[2026-02-01 10:00:00+00,)', '2026-02-01 10:00:00', '2026-02-01 10:00:00'),
    (14, 'WikiPage', 2, 2, 'First draft',       FALSE, 1, 2, 'WikiPageJournal', '[2026-02-02 10:00:00+00, 2026-02-03 10:00:00+00)', '2026-02-02 10:00:00', '2026-02-02 10:00:00'),
    (15, 'WikiPage', 2, 2, 'Added #1234 link',  FALSE, 2, 3, 'WikiPageJournal', '[2026-02-03 10:00:00+00,)', '2026-02-03 10:00:00', '2026-02-03 10:00:00');

INSERT INTO wiki_redirects (id, wiki_id, title, redirects_to) VALUES
    (1, 1, 'old-arch', 'architecture-guide');

INSERT INTO time_entry_activities_projects (id, activity_id, project_id, active) VALUES
    (1, 5, 1, TRUE),
    (2, 6, 1, TRUE);

INSERT INTO cost_types (id, name, unit, unit_plural, "default", deleted_at) VALUES
    (1, 'GPU Cluster Hour', 'hour', 'hours', TRUE, NULL),
    (2, 'Retired Hardware', 'unit', 'units', FALSE, '2026-01-15 00:00:00');

INSERT INTO rates (id, valid_from, rate, type, project_id, user_id, cost_type_id) VALUES
    (1, '2026-01-01', 150.0000, 'DefaultHourlyRate', NULL, 2, NULL),
    (2, '2026-01-01', 200.0000, 'HourlyRate', 1, 3, NULL),
    (3, '2026-01-01', 25.0000, 'CostRate', NULL, NULL, 1);

INSERT INTO time_entries (id, project_id, user_id, logged_by_id, work_package_id, activity_id, hours, comments, spent_on, start_time, time_zone, ongoing, overridden_costs) VALUES
    (1, 1, 2, 2, 101, 5, 2.5, 'Architecture review', '2026-02-05', 570, 'Asia/Hong_Kong', FALSE, NULL),
    (2, 1, 3, 2, 1234, 6, 1.5, 'Custom activity work', '2026-02-06', NULL, NULL, FALSE, 320.0000);

INSERT INTO cost_entries (id, project_id, user_id, logged_by_id, work_package_id, cost_type_id, units, spent_on, comments, overridden_costs) VALUES
    (1, 1, 2, 2, 1234, 1, 4.0, '2026-02-06', 'GPU training run', NULL),
    (2, 1, 2, 2, 101, 2, 1.0, '2026-01-10', 'Legacy retired hardware', 99.0000);

-- Calibrate legacy sequences
SELECT setval(pg_get_serial_sequence('wikis', 'id'), (SELECT MAX(id) FROM wikis), TRUE);
SELECT setval(pg_get_serial_sequence('wiki_pages', 'id'), (SELECT MAX(id) FROM wiki_pages), TRUE);
SELECT setval(pg_get_serial_sequence('wiki_page_journals', 'id'), (SELECT MAX(id) FROM wiki_page_journals), TRUE);
SELECT setval(pg_get_serial_sequence('wiki_redirects', 'id'), (SELECT MAX(id) FROM wiki_redirects), TRUE);
SELECT setval(pg_get_serial_sequence('time_entry_activities_projects', 'id'), (SELECT MAX(id) FROM time_entry_activities_projects), TRUE);
SELECT setval(pg_get_serial_sequence('cost_types', 'id'), (SELECT MAX(id) FROM cost_types), TRUE);
SELECT setval(pg_get_serial_sequence('rates', 'id'), (SELECT MAX(id) FROM rates), TRUE);
SELECT setval(pg_get_serial_sequence('time_entries', 'id'), (SELECT MAX(id) FROM time_entries), TRUE);
SELECT setval(pg_get_serial_sequence('cost_entries', 'id'), (SELECT MAX(id) FROM cost_entries), TRUE);
SELECT setval(pg_get_serial_sequence('users', 'id'), (SELECT MAX(id) FROM users), TRUE);
SELECT setval(pg_get_serial_sequence('user_passwords', 'id'), (SELECT MAX(id) FROM user_passwords), TRUE);
SELECT setval(pg_get_serial_sequence('auth_providers', 'id'), (SELECT MAX(id) FROM auth_providers), TRUE);
SELECT setval(pg_get_serial_sequence('ldap_auth_sources', 'id'), (SELECT MAX(id) FROM ldap_auth_sources), TRUE);
SELECT setval(pg_get_serial_sequence('user_auth_provider_links', 'id'), (SELECT MAX(id) FROM user_auth_provider_links), TRUE);
SELECT setval(pg_get_serial_sequence('roles', 'id'), (SELECT MAX(id) FROM roles), TRUE);
SELECT setval(pg_get_serial_sequence('projects', 'id'), (SELECT MAX(id) FROM projects), TRUE);
SELECT setval(pg_get_serial_sequence('members', 'id'), (SELECT MAX(id) FROM members), TRUE);
SELECT setval(pg_get_serial_sequence('member_roles', 'id'), (SELECT MAX(id) FROM member_roles), TRUE);
SELECT setval(pg_get_serial_sequence('colors', 'id'), (SELECT MAX(id) FROM colors), TRUE);
SELECT setval(pg_get_serial_sequence('types', 'id'), (SELECT MAX(id) FROM types), TRUE);
SELECT setval(pg_get_serial_sequence('statuses', 'id'), (SELECT MAX(id) FROM statuses), TRUE);
SELECT setval(pg_get_serial_sequence('workflows', 'id'), (SELECT MAX(id) FROM workflows), TRUE);
SELECT setval(pg_get_serial_sequence('enumerations', 'id'), (SELECT MAX(id) FROM enumerations), TRUE);
SELECT setval(pg_get_serial_sequence('categories', 'id'), (SELECT MAX(id) FROM categories), TRUE);
SELECT setval(pg_get_serial_sequence('versions', 'id'), (SELECT MAX(id) FROM versions), TRUE);
SELECT setval(pg_get_serial_sequence('custom_fields', 'id'), (SELECT MAX(id) FROM custom_fields), TRUE);
SELECT setval(pg_get_serial_sequence('custom_options', 'id'), (SELECT MAX(id) FROM custom_options), TRUE);
SELECT setval(pg_get_serial_sequence('custom_values', 'id'), (SELECT MAX(id) FROM custom_values), TRUE);
SELECT setval(pg_get_serial_sequence('work_packages', 'id'), (SELECT MAX(id) FROM work_packages), TRUE);
SELECT setval(pg_get_serial_sequence('relations', 'id'), (SELECT MAX(id) FROM relations), TRUE);
SELECT setval(pg_get_serial_sequence('work_package_journals', 'id'), (SELECT MAX(id) FROM work_package_journals), TRUE);
SELECT setval(pg_get_serial_sequence('journals', 'id'), (SELECT MAX(id) FROM journals), TRUE);
SELECT setval(pg_get_serial_sequence('customizable_journals', 'id'), (SELECT MAX(id) FROM customizable_journals), TRUE);
SELECT setval(pg_get_serial_sequence('attachable_journals', 'id'), (SELECT MAX(id) FROM attachable_journals), TRUE);
SELECT setval(pg_get_serial_sequence('attachments', 'id'), (SELECT MAX(id) FROM attachments), TRUE);
SELECT setval(pg_get_serial_sequence('watchers', 'id'), (SELECT MAX(id) FROM watchers), TRUE);
SELECT setval(pg_get_serial_sequence('queries', 'id'), (SELECT MAX(id) FROM queries), TRUE);
SELECT setval(pg_get_serial_sequence('views', 'id'), (SELECT MAX(id) FROM views), TRUE);
SELECT setval(pg_get_serial_sequence('settings', 'id'), (SELECT MAX(id) FROM settings), TRUE);
SELECT setval(pg_get_serial_sequence('non_working_days', 'id'), (SELECT MAX(id) FROM non_working_days), TRUE);
SELECT setval(pg_get_serial_sequence('sprints', 'id'), (SELECT MAX(id) FROM sprints), TRUE);
SELECT setval(pg_get_serial_sequence('sprint_goals', 'id'), (SELECT MAX(id) FROM sprint_goals), TRUE);
SELECT setval(pg_get_serial_sequence('grids', 'id'), (SELECT MAX(id) FROM grids), TRUE);
SELECT setval(pg_get_serial_sequence('grid_widgets', 'id'), (SELECT MAX(id) FROM grid_widgets), TRUE);
SELECT setval(pg_get_serial_sequence('ordered_work_packages', 'id'), (SELECT MAX(id) FROM ordered_work_packages), TRUE);
