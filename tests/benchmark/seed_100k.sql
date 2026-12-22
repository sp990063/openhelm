-- OpenHelm 100k Work Packages Synthetic Benchmark Seed
-- Intended ONLY for ephemeral benchmark database (e.g. openhelm_bench_100k).
-- Assumes migrations have already run (default org_id=1, admin user_id=1, default types/statuses/priorities/roles).

-- 1. Projects: 1 root + 10 subprojects (bench-sub-1 holds 40k WPs, bench-sub-2..10 hold 60k WPs)
INSERT INTO projects (id, org_id, identifier, name, description, public, active, parent_id, path, enabled_modules)
VALUES (
    100, 1, 'bench-root', 'Benchmark Root Portfolio',
    '100k WP synthetic benchmark root project', TRUE, TRUE, NULL, '100'::ltree,
    ARRAY['work_package_tracking','gantt','boards','backlogs','calendar','team_planner','wiki','time_and_costs']
)
ON CONFLICT (id) DO NOTHING;

INSERT INTO projects (id, org_id, identifier, name, description, public, active, parent_id, path, enabled_modules)
SELECT
    100 + g,
    1,
    'bench-sub-' || g,
    'Benchmark Stream ' || g,
    'Synthetic subproject ' || g || ' for 100k WP benchmark',
    TRUE,
    TRUE,
    100,
    ('100.' || (100 + g))::ltree,
    ARRAY['work_package_tracking','gantt','boards','backlogs','calendar','team_planner','wiki','time_and_costs']
FROM generate_series(1, 10) AS g
ON CONFLICT (id) DO NOTHING;

-- 2. 20 Benchmark Users + Project Memberships
INSERT INTO users (id, org_id, login, firstname, lastname, mail, admin, status, language, first_login)
SELECT
    100 + g,
    1,
    'bench_user_' || g,
    'Bench',
    'User' || g,
    'bench_user_' || g || '@bench.openhelm.local',
    FALSE,
    'active',
    CASE WHEN g % 2 = 0 THEN 'zh-HK' ELSE 'en' END,
    FALSE
FROM generate_series(1, 20) AS g
ON CONFLICT (id) DO NOTHING;

INSERT INTO project_memberships (id, org_id, project_id, user_id)
SELECT
    1000 + ((p - 100) * 20) + u,
    1,
    p,
    100 + u
FROM generate_series(100, 110) AS p
CROSS JOIN generate_series(1, 20) AS u
ON CONFLICT (org_id, project_id, user_id) WHERE project_id IS NOT NULL AND user_id IS NOT NULL AND entity_type IS NULL DO NOTHING;

INSERT INTO project_member_roles (org_id, project_membership_id, role_id)
SELECT
    1,
    pm.id,
    2 -- Member
FROM project_memberships pm
WHERE pm.org_id = 1 AND pm.project_id BETWEEN 100 AND 110 AND pm.user_id BETWEEN 101 AND 120
ON CONFLICT (project_membership_id, role_id, inherited_from_membership_id) DO NOTHING;

-- 3. Versions & Categories (5 per subproject)
INSERT INTO versions (id, org_id, project_id, name, start_date, effective_date, status, sharing)
SELECT
    1000 + ((p - 101) * 5) + v,
    1,
    p,
    'Release v' || (p - 100) || '.' || v,
    DATE '2026-01-01' + ((v - 1) * 30),
    DATE '2026-01-30' + ((v - 1) * 30),
    CASE WHEN v <= 2 THEN 'closed' ELSE 'open' END,
    'descendants'
FROM generate_series(101, 110) AS p
CROSS JOIN generate_series(1, 5) AS v
ON CONFLICT (id) DO NOTHING;

INSERT INTO categories (id, org_id, project_id, name, assigned_to_id)
SELECT
    1000 + ((p - 101) * 5) + c,
    1,
    p,
    'Category ' || c,
    101 + ((p + c) % 20)
FROM generate_series(101, 110) AS p
CROSS JOIN generate_series(1, 5) AS c
ON CONFLICT (id) DO NOTHING;

-- 4. 5 WorkPackage Custom Fields + Options
INSERT INTO custom_fields (id, org_id, customized_type, name, field_key, field_format, is_for_all, is_filter, searchable, editable, position)
VALUES
    (101, 1, 'WorkPackage', 'Component',   'cf_component',   'list',   TRUE, TRUE, TRUE, TRUE, 1),
    (102, 1, 'WorkPackage', 'Story Size',  'cf_story_size',  'int',    TRUE, TRUE, FALSE, TRUE, 2),
    (103, 1, 'WorkPackage', 'Regression',  'cf_regression',  'bool',   TRUE, TRUE, FALSE, TRUE, 3),
    (104, 1, 'WorkPackage', 'Region',      'cf_region',      'string', TRUE, TRUE, TRUE, TRUE, 4),
    (105, 1, 'WorkPackage', 'Risk Score',  'cf_risk_score',  'float',  TRUE, TRUE, FALSE, TRUE, 5)
ON CONFLICT (id) DO NOTHING;

INSERT INTO custom_field_options (id, org_id, custom_field_id, value, position, is_default)
VALUES
    (1001, 1, 101, 'Gateway',   1, TRUE),
    (1002, 1, 101, 'Billing',   2, FALSE),
    (1003, 1, 101, 'Scheduler', 3, FALSE),
    (1004, 1, 101, 'Auth',      4, FALSE),
    (1005, 1, 101, 'UI',        5, FALSE)
ON CONFLICT (id) DO NOTHING;

-- 5. 100,000 Work Packages across 3-level ltree hierarchy
--    sub-1 (project_id=101): 40,000 WPs (2,000 depth-0 Epics, 8,000 depth-1, 30,000 depth-2)
--    sub-2..10 (project_id=102..110): 60,000 WPs (3,000 depth-0 Epics, 12,000 depth-1, 45,000 depth-2)
WITH raw_rows AS (
    SELECT
        i::bigint AS id,
        CASE
            WHEN i <= 2000 THEN 101::bigint
            WHEN i <= 10000 THEN 101::bigint
            WHEN i <= 40000 THEN 101::bigint
            WHEN i <= 43000 THEN (102 + ((i - 40001) % 9))::bigint
            WHEN i <= 55000 THEN (102 + (((40001 + ((i - 43001) % 3000)) - 40001) % 9))::bigint
            ELSE (102 + (((40001 + (((43001 + ((i - 55001) % 12000)) - 43001) % 3000)) - 40001) % 9))::bigint
        END AS project_id,
        CASE
            WHEN i <= 2000 THEN NULL::bigint
            WHEN i <= 10000 THEN (1 + ((i - 2001) % 2000))::bigint
            WHEN i <= 40000 THEN (2001 + ((i - 10001) % 8000))::bigint
            WHEN i <= 43000 THEN NULL::bigint
            WHEN i <= 55000 THEN (40001 + ((i - 43001) % 3000))::bigint
            ELSE (43001 + ((i - 55001) % 12000))::bigint
        END AS parent_id,
        CASE
            WHEN i <= 2000 THEN i::text::ltree
            WHEN i <= 10000 THEN ((1 + ((i - 2001) % 2000))::text || '.' || i::text)::ltree
            WHEN i <= 40000 THEN (
                (1 + (((2001 + ((i - 10001) % 8000)) - 2001) % 2000))::text
                || '.' || (2001 + ((i - 10001) % 8000))::text
                || '.' || i::text
            )::ltree
            WHEN i <= 43000 THEN i::text::ltree
            WHEN i <= 55000 THEN ((40001 + ((i - 43001) % 3000))::text || '.' || i::text)::ltree
            ELSE (
                (40001 + (((43001 + ((i - 55001) % 12000)) - 43001) % 3000))::text
                || '.' || (43001 + ((i - 55001) % 12000))::text
                || '.' || i::text
            )::ltree
        END AS hierarchy_path,
        CASE
            WHEN i <= 2000 OR (i BETWEEN 40001 AND 43000) THEN 5::bigint -- Epic
            WHEN i <= 10000 OR (i BETWEEN 43001 AND 55000) THEN (CASE WHEN i % 2 = 0 THEN 3 ELSE 4 END)::bigint -- Phase/Feature
            ELSE (CASE WHEN i % 10 = 0 THEN 2 WHEN i % 4 = 0 THEN 6 ELSE 1 END)::bigint -- Milestone/Bug/Task
        END AS type_id,
        CASE
            WHEN i % 10 IN (0, 1, 2) THEN 1::bigint -- New (30%)
            WHEN i % 10 IN (3, 4, 5) THEN 2::bigint -- In progress (30%)
            WHEN i % 10 = 6 THEN 3::bigint           -- Pending approval (10%)
            WHEN i % 10 IN (7, 8) THEN 4::bigint     -- Closed (20%)
            ELSE 5::bigint                           -- Rejected (10%)
        END AS status_id,
        (1 + (i % 4))::bigint AS priority_id,
        i
    FROM generate_series(1, 100000) AS i
)
INSERT INTO work_packages (
    id, org_id, project_id, type_id, status_id, priority_id, category_id, version_id,
    author_id, assigned_to_id, responsible_id, parent_id, hierarchy_path,
    subject, description, start_date, due_date, duration,
    done_ratio, estimated_hours, remaining_hours, schedule_manually, story_points,
    position, custom_data, created_at, updated_at
)
SELECT
    r.id,
    1,
    r.project_id,
    r.type_id,
    r.status_id,
    r.priority_id,
    1000 + ((r.project_id - 101) * 5) + 1 + (r.i % 5),
    1000 + ((r.project_id - 101) * 5) + 1 + (r.i % 5),
    101 + (r.i % 20),
    CASE WHEN r.i % 10 = 0 THEN NULL ELSE 101 + ((r.i + 3) % 20) END,
    CASE WHEN r.i % 5 = 0 THEN 101 + ((r.i + 7) % 20) ELSE NULL END,
    r.parent_id,
    r.hierarchy_path,
    CASE
        WHEN r.i % 20 = 0 THEN 'Gateway routing optimization #' || r.i
        WHEN r.i % 5 = 1 THEN 'Scheduler timeline sync #' || r.i
        WHEN r.i % 5 = 2 THEN 'Billing invoice export #' || r.i
        WHEN r.i % 5 = 3 THEN 'Auth SAML assertion check #' || r.i
        ELSE 'Platform deliverable task #' || r.i
    END,
    'Synthetic benchmark work package #' || r.i || ' in stream ' || (r.project_id - 100) ||
    CASE WHEN r.i % 25 = 0 THEN ' covering Gateway API latency profiling.' ELSE ' covering sprint delivery.' END,
    CASE
        WHEN r.i % 20 < 14 THEN DATE '2026-06-01' + (r.i % 180)
        WHEN r.i % 20 IN (14, 15) THEN DATE '2026-06-01' + (r.i % 180)
        ELSE NULL
    END AS start_date,
    CASE
        WHEN r.i % 20 < 14 THEN DATE '2026-06-01' + (r.i % 180) + (1 + (r.i % 21))
        WHEN r.i % 20 = 16 THEN DATE '2026-06-01' + (r.i % 180) + 7
        ELSE NULL
    END AS due_date,
    CASE WHEN r.i % 20 < 14 THEN (1 + (r.i % 21)) ELSE NULL END,
    (r.i % 11) * 10,
    ((1 + (r.i % 16)) * 2)::double precision,
    ((r.i % 8) * 1.5)::double precision,
    (r.i % 3 <> 0),
    (1 + (r.i % 13)),
    r.i,
    jsonb_build_object(
        'cf_component', (ARRAY['Gateway','Billing','Scheduler','Auth','UI'])[1 + (r.i % 5)],
        'cf_story_size', (1 + (r.i % 21)),
        'cf_regression', (r.i % 7 = 0),
        'cf_region', (ARRAY['hk-east','us-west','eu-central'])[1 + (r.i % 3)],
        'cf_risk_score', ((r.i % 100)::double precision / 10.0)
    ),
    NOW() - ((r.i % 86400) || ' minutes')::interval - interval '2 days',
    NOW() - ((r.i % 86400) || ' minutes')::interval
FROM raw_rows r;

-- 6. 25,000 Acyclic Work Package Relations (disjoint from_id < to_id pairs)
INSERT INTO work_package_relations (org_id, from_id, to_id, relation_type, lag, description)
SELECT
    1,
    CASE
        WHEN r <= 1000 THEN (r * 2 - 1)::bigint
        WHEN r <= 5000 THEN (2001 + (r - 1001) * 2)::bigint
        WHEN r <= 20000 THEN (10001 + (r - 5001) * 2)::bigint
        ELSE (55001 + (r - 20001) * 2)::bigint
    END,
    CASE
        WHEN r <= 1000 THEN (r * 2)::bigint
        WHEN r <= 5000 THEN (2002 + (r - 1001) * 2)::bigint
        WHEN r <= 20000 THEN (10002 + (r - 5001) * 2)::bigint
        ELSE (55002 + (r - 20001) * 2)::bigint
    END,
    (ARRAY['precedes','follows','blocks','relates'])[1 + (r % 4)],
    CASE WHEN r % 4 IN (0, 1) THEN (r % 5) ELSE NULL END,
    'Bench relation #' || r
FROM generate_series(1, 25000) AS r;

-- 7. 120,000 Journals (100k v1 + 20k v2 with journal_changes for baseline replay)
INSERT INTO journals (org_id, journable_type, journable_id, user_id, version, notes, restricted, validity_period, created_at, updated_at)
SELECT
    1,
    'WorkPackage',
    i,
    101 + (i % 20),
    1,
    CASE WHEN i % 10 = 0 THEN 'Initial creation for #' || i ELSE NULL END,
    FALSE,
    CASE
        WHEN i <= 20000 THEN tstzrange(NOW() - interval '7 days', NOW() - interval '12 hours', '[)')
        ELSE tstzrange(NOW() - interval '7 days', NULL, '[)')
    END,
    NOW() - interval '7 days',
    NOW() - interval '7 days'
FROM generate_series(1, 100000) AS i;

WITH v2_journals AS (
    INSERT INTO journals (org_id, journable_type, journable_id, user_id, version, notes, restricted, validity_period, created_at, updated_at)
    SELECT
        1,
        'WorkPackage',
        i,
        101 + (i % 20),
        2,
        'Rescheduled baseline target #' || i,
        FALSE,
        tstzrange(NOW() - interval '12 hours', NULL, '[)'),
        NOW() - interval '12 hours',
        NOW() - interval '12 hours'
    FROM generate_series(1, 20000) AS i
    RETURNING id, journable_id
)
INSERT INTO journal_changes (org_id, journal_id, field_name, old_value, new_value)
SELECT
    1,
    vj.id,
    'due_date',
    to_jsonb(to_char(DATE '2026-06-01' + ((vj.journable_id % 180)::int) + 3, 'YYYY-MM-DD')),
    to_jsonb(to_char(DATE '2026-06-01' + ((vj.journable_id % 180)::int) + (1 + (vj.journable_id % 21)::int), 'YYYY-MM-DD'))
FROM v2_journals vj;

-- 8. Synchronize sequences
SELECT setval(pg_get_serial_sequence('projects', 'id'), COALESCE((SELECT MAX(id) FROM projects), 1), TRUE);
SELECT setval(pg_get_serial_sequence('users', 'id'), COALESCE((SELECT MAX(id) FROM users), 1), TRUE);
SELECT setval(pg_get_serial_sequence('project_memberships', 'id'), COALESCE((SELECT MAX(id) FROM project_memberships), 1), TRUE);
SELECT setval(pg_get_serial_sequence('versions', 'id'), COALESCE((SELECT MAX(id) FROM versions), 1), TRUE);
SELECT setval(pg_get_serial_sequence('categories', 'id'), COALESCE((SELECT MAX(id) FROM categories), 1), TRUE);
SELECT setval(pg_get_serial_sequence('custom_fields', 'id'), COALESCE((SELECT MAX(id) FROM custom_fields), 1), TRUE);
SELECT setval(pg_get_serial_sequence('custom_field_options', 'id'), COALESCE((SELECT MAX(id) FROM custom_field_options), 1), TRUE);
SELECT setval(pg_get_serial_sequence('work_packages', 'id'), COALESCE((SELECT MAX(id) FROM work_packages), 1), TRUE);
SELECT setval(pg_get_serial_sequence('work_package_relations', 'id'), COALESCE((SELECT MAX(id) FROM work_package_relations), 1), TRUE);
SELECT setval(pg_get_serial_sequence('journals', 'id'), COALESCE((SELECT MAX(id) FROM journals), 1), TRUE);
SELECT setval(pg_get_serial_sequence('journal_changes', 'id'), COALESCE((SELECT MAX(id) FROM journal_changes), 1), TRUE);

-- 9. Refresh PostgreSQL planner statistics
VACUUM (ANALYZE) projects;
VACUUM (ANALYZE) work_packages;
VACUUM (ANALYZE) work_package_relations;
VACUUM (ANALYZE) journals;
VACUUM (ANALYZE) journal_changes;
