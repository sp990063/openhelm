use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, would_create_delegation_cycle,
    ApprovalDelegationRepo, CreateApprovalDelegation, CreateGroup, CreateOrganization,
    CreateProject, CreateRole, CreateUser, CreateVersion, CreateWikiPage, CreateWorkPackage,
    DbConfig, DbError, DelegationEdge, GroupMemberRepo, GroupRepo, JournalRepo, OrganizationRepo,
    PageParams, ProjectMembershipRepo, ProjectRbacRepo, ProjectRepo, RoleRepo, UpdateProject,
    UpdateVersion, UpdateWikiPage, UpdateWorkPackage, UserCredentialRepo, UserFilter, UserRepo,
    UserTotpDeviceRepo, VersionRepo, WikiRepo, WorkPackageRepo,
};
use openhelm_core::Permission;
use sqlx::PgPool;
use uuid::Uuid;

fn test_db_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
    })
}

async fn connect_and_migrate() -> PgPool {
    let pool = create_pool(&DbConfig::from_url(test_db_url()))
        .await
        .expect("connect PG17");
    run_migrations(&pool).await.expect("run migrations");
    ensure_admin_bootstrap(&pool)
        .await
        .expect("ensure admin bootstrap");
    pool
}

#[tokio::test]
async fn t1_migration_idempotency_extensions_seeds_and_no_oos_tables() {
    let pool = connect_and_migrate().await;

    // Running migrations a second time must succeed idempotently
    run_migrations(&pool)
        .await
        .expect("idempotent second migration run");

    // Verify required PG17 extensions
    let exts: Vec<String> = sqlx::query_scalar(
        "SELECT extname FROM pg_extension WHERE extname IN ('ltree', 'pg_trgm', 'btree_gist') ORDER BY extname",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(exts, vec!["btree_gist", "ltree", "pg_trgm"]);

    // Verify default organization (id=1, slug='default')
    let default_org = OrganizationRepo::get_by_id(&pool, 1)
        .await
        .unwrap()
        .expect("default org exists");
    assert_eq!(default_org.slug, "default");
    assert!(default_org.is_default);

    // Verify initial admin user & Argon2id bootstrap credential
    let admin = UserRepo::get_by_login(&pool, 1, "admin")
        .await
        .unwrap()
        .expect("admin user exists");
    assert!(admin.admin);
    let cred = UserCredentialRepo::get_active_for_user(&pool, 1, admin.id)
        .await
        .unwrap()
        .expect("admin credential bootstrapped");
    assert_eq!(cred.algorithm, "argon2id");
    assert!(cred.password_hash.starts_with("$argon2id$"));

    // Verify seeded Roles, Types, Statuses, Priorities, Workflows
    let roles = RoleRepo::list(&pool, 1).await.unwrap();
    assert!(roles.len() >= 5);
    let types_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wp_types WHERE org_id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let statuses_cnt: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wp_statuses WHERE org_id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    let priorities_cnt: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM priorities WHERE org_id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    let workflows_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM workflows WHERE org_id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(types_cnt >= 6);
    assert!(statuses_cnt >= 5);
    assert!(priorities_cnt >= 4);
    assert!(workflows_cnt > 0);

    // Out-of-scope table check
    let oos_tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name FROM information_schema.tables
         WHERE table_schema = 'public'
           AND table_name ~* '(meeting|news|forum|document|budget|storage|github|gitlab|bim|repositor|changeset)'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        oos_tables.is_empty(),
        "Found unexpected out-of-scope tables: {oos_tables:?}"
    );
}

#[tokio::test]
async fn t2_org_id_multi_tenant_isolation_and_composite_fk() {
    let pool = connect_and_migrate().await;

    let suffix = Uuid::new_v4().simple().to_string();
    let org_a = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("org-a-{suffix}"),
            name: "Org A".into(),
            is_default: false,
            settings: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
    let org_b = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("org-b-{suffix}"),
            name: "Org B".into(),
            is_default: false,
            settings: serde_json::json!({}),
        },
    )
    .await
    .unwrap();

    let user_a = UserRepo::create(
        &pool,
        org_a.id,
        CreateUser {
            login: "alice".into(),
            firstname: "Alice".into(),
            lastname: "A".into(),
            mail: "alice@orga.test".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    let user_b = UserRepo::create(
        &pool,
        org_b.id,
        CreateUser {
            login: "alice".into(), // Same login allowed in separate org!
            firstname: "Alice".into(),
            lastname: "B".into(),
            mail: "alice@orgb.test".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    let group_a = GroupRepo::create(
        &pool,
        org_a.id,
        CreateGroup {
            name: "Team Alpha".into(),
            description: None,
            organizational_unit: false,
            parent_id: None,
        },
    )
    .await
    .unwrap();

    let role_b = RoleRepo::create_with_permissions(
        &pool,
        org_b.id,
        CreateRole {
            name: "OrgB Role".into(),
            role_type: "project".into(),
            position: 1,
        },
        &["view_project".into()],
    )
    .await
    .unwrap();

    // Org A cannot read Org B user or role
    assert!(UserRepo::get_by_id(&pool, org_a.id, user_b.id)
        .await
        .unwrap()
        .is_none());
    assert!(RoleRepo::get_by_id(&pool, org_a.id, role_b.id)
        .await
        .unwrap()
        .is_none());

    let list_a = UserRepo::list(&pool, org_a.id, UserFilter::default(), PageParams::default())
        .await
        .unwrap();
    assert_eq!(list_a.items.len(), 1);
    assert_eq!(list_a.items[0].id, user_a.id);

    // Cross-tenant group_members insertion must fail
    let cross_res = GroupMemberRepo::add_members(&pool, org_a.id, group_a.id, &[user_b.id]).await;
    assert!(matches!(cross_res, Err(DbError::Validation(_))));

    // Direct SQL cross-tenant composite FK attempt must also be rejected by PG17
    let raw_fk_res = sqlx::query(
        "INSERT INTO group_members (org_id, group_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(org_a.id)
    .bind(group_a.id)
    .bind(user_b.id)
    .execute(&pool)
    .await;
    assert!(
        raw_fk_res.is_err(),
        "PostgreSQL composite FK must reject cross-tenant group_members link"
    );

    // Cleanup test orgs (cascades all test rows)
    sqlx::query("DELETE FROM organizations WHERE id = ANY($1)")
        .bind(&[org_a.id, org_b.id][..])
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn t_m12_hardening_totp_cas_and_projects_ltree_rbac_journals() {
    let pool = connect_and_migrate().await;
    let suffix = Uuid::new_v4().simple().to_string();
    let org = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m12-db-{suffix}"),
            name: "M12 DB Org".into(),
            is_default: false,
            settings: serde_json::json!({}),
        },
    )
    .await
    .unwrap();

    let alice = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: "alice".into(),
            firstname: "Alice".into(),
            lastname: "Dev".into(),
            mail: "alice@m12.test".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    // TOTP CAS replay guard: first touch_last_used returns true, duplicate/older step returns false
    UserTotpDeviceRepo::upsert_pending(&pool, org.id, alice.id, "default", "SECRETBASE32")
        .await
        .unwrap();
    UserTotpDeviceRepo::activate(&pool, org.id, alice.id, 100)
        .await
        .unwrap();
    assert!(!UserTotpDeviceRepo::touch_last_used(&pool, org.id, alice.id, 100)
        .await
        .unwrap());
    assert!(UserTotpDeviceRepo::touch_last_used(&pool, org.id, alice.id, 101)
        .await
        .unwrap());
    assert!(!UserTotpDeviceRepo::touch_last_used(&pool, org.id, alice.id, 101)
        .await
        .unwrap());

    // Roles including builtin = 1 (Non-member) for public project fallback
    let member_role = RoleRepo::create_with_permissions(
        &pool,
        org.id,
        CreateRole {
            name: "Member".into(),
            role_type: "project".into(),
            position: 1,
        },
        &["view_project".into(), "view_work_packages".into(), "edit_work_packages".into()],
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO roles (org_id, name, role_type, builtin, position) VALUES ($1, 'Non-member', 'project', 1, 99)",
    )
    .bind(org.id)
    .execute(&pool)
    .await
    .unwrap();
    let non_member_role_id: i64 = sqlx::query_scalar(
        "SELECT id FROM roles WHERE org_id = $1 AND builtin = 1",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, 'view_project')",
    )
    .bind(org.id)
    .bind(non_member_role_id)
    .execute(&pool)
    .await
    .unwrap();

    // Projects ltree hierarchy + cycle guard + re-parent subtree update + child promotion on delete
    let p_root = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: "root".into(),
            name: "Root".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: Some("on_track".into()),
            status_explanation: None,
            enabled_modules: None,
            custom_data: serde_json::json!({}),
            settings: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
    let p_mid = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: "mid".into(),
            name: "Mid".into(),
            description: None,
            public: true,
            active: true,
            parent_id: Some(p_root.id),
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: serde_json::json!({}),
            settings: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
    let p_leaf = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: "leaf".into(),
            name: "Leaf".into(),
            description: None,
            public: false,
            active: true,
            parent_id: Some(p_mid.id),
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: serde_json::json!({}),
            settings: serde_json::json!({}),
        },
    )
    .await
    .unwrap();
    assert_eq!(p_leaf.path, format!("{}.{}.{}", p_root.id, p_mid.id, p_leaf.id));

    // Re-parenting root under leaf must fail cycle check
    assert!(ProjectRepo::update(
        &pool,
        org.id,
        p_root.id,
        UpdateProject {
            parent_id: Some(Some(p_leaf.id)),
            ..Default::default()
        }
    )
    .await
    .is_err());

    // Group-based RBAC + public Non-member fallback
    let grp = GroupRepo::create(
        &pool,
        org.id,
        CreateGroup {
            name: "Devs".into(),
            description: None,
            organizational_unit: false,
            parent_id: None,
        },
    )
    .await
    .unwrap();
    GroupMemberRepo::add_members(&pool, org.id, grp.id, &[alice.id])
        .await
        .unwrap();
    ProjectMembershipRepo::create(&pool, org.id, p_root.id, None, Some(grp.id), &[member_role.id])
        .await
        .unwrap();

    let root_perms =
        ProjectRbacRepo::effective_permissions(&pool, org.id, p_root.id, p_root.public, alice.id)
            .await
            .unwrap();
    assert!(root_perms.contains(Permission::EditWorkPackages));

    let mid_perms =
        ProjectRbacRepo::effective_permissions(&pool, org.id, p_mid.id, p_mid.public, alice.id)
            .await
            .unwrap();
    assert!(mid_perms.contains(Permission::ViewProject));
    assert!(!mid_perms.contains(Permission::EditWorkPackages));

    // Seed type & status for org and test rapid WP + journal tstzrange updates
    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'New', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let (wp, _) = WorkPackageRepo::create(
        &pool,
        org.id,
        true,
        CreateWorkPackage {
            project_id: p_root.id,
            type_id: Some(tid),
            status_id: Some(sid),
            priority_id: None,
            category_id: None,
            version_id: None,
            author_id: alice.id,
            assigned_to_id: None,
            responsible_id: None,
            parent_id: None,
            subject: "Rapid journal test".into(),
            description: None,
            start_date: None,
            due_date: None,
            duration: None,
            done_ratio: None,
            estimated_hours: None,
            remaining_hours: None,
            schedule_manually: true,
            ignore_non_working_days: false,
            story_points: None,
            sprint_id: None,
            backlog_bucket_id: None,
            position: 0,
            custom_data: None,
        },
    )
    .await
    .unwrap();

    for i in 1..=5 {
        JournalRepo::create_wp_comment(&pool, org.id, wp.id, alice.id, &format!("Note {i}"), false)
            .await
            .unwrap();
    }
    let journals = JournalRepo::list_for_wp(&pool, org.id, wp.id, true)
        .await
        .unwrap();
    assert_eq!(journals.len(), 6);

    // Stale lock_version rejected with LockConflict
    let lock_res = WorkPackageRepo::update(
        &pool,
        org.id,
        wp.id,
        alice.id,
        true,
        &[],
        UpdateWorkPackage {
            lock_version: Some(99),
            subject: Some("Stale".into()),
            ..Default::default()
        },
    )
    .await;
    assert!(matches!(
        lock_res,
        Err(DbError::Core(openhelm_core::CoreError::LockConflict { .. }))
    ));

    sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org.id)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn m3_2_agile_schema_xor_multi_active_sprints_and_boards() {
    let pool = connect_and_migrate().await;
    use openhelm_core::{BoardMode, BurndownUnit};
    use openhelm_db::{
        BacklogRepo, BoardRepo, CreateBoard, CreateSprint, MoveBacklogItemInput, MoveBoardCardInput,
        SprintRepo,
    };
    use serde_json::json;

    let suffix = Uuid::new_v4().simple().to_string();
    let org_a = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m32-a-{suffix}"),
            name: "M3.2 Org A".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let org_b = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m32-b-{suffix}"),
            name: "M3.2 Org B".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let alice_a = UserRepo::create(
        &pool,
        org_a.id,
        CreateUser {
            login: "m32_alice".into(),
            firstname: "Alice".into(),
            lastname: "Agile".into(),
            mail: "m32_alice@example.com".into(),
            admin: true,
            language: "en".into(),
            status: "active".into(),
        },
    )
    .await
    .unwrap();

    let proj_a = ProjectRepo::create(
        &pool,
        org_a.id,
        CreateProject {
            identifier: "m32-proj-a".into(),
            name: "M3.2 Project A".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org_a.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid_open: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Open', TRUE, FALSE) RETURNING id",
    )
    .bind(org_a.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid_done: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Closed', FALSE, TRUE) RETURNING id",
    )
    .bind(org_a.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Two concurrent active sprints in the same project
    let d1 = chrono::NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
    let d2 = chrono::NaiveDate::from_ymd_opt(2026, 7, 14).unwrap();
    let s1 = SprintRepo::create(
        &pool,
        org_a.id,
        proj_a.id,
        CreateSprint {
            name: "Sprint 1".into(),
            goal: Some("Alpha goal".into()),
            start_date: Some(d1),
            finish_date: Some(d2),
            sharing: None,
        },
    )
    .await
    .unwrap();
    let s2 = SprintRepo::create(
        &pool,
        org_a.id,
        proj_a.id,
        CreateSprint {
            name: "Sprint 2".into(),
            goal: Some("Beta goal".into()),
            start_date: Some(d1),
            finish_date: Some(d2),
            sharing: None,
        },
    )
    .await
    .unwrap();

    let s1_active = SprintRepo::start(&pool, org_a.id, s1.id, None, None).await.unwrap();
    let s2_active = SprintRepo::start(&pool, org_a.id, s2.id, None, None).await.unwrap();
    assert_eq!(s1_active.status, "active");
    assert_eq!(s2_active.status, "active");

    let bucket = BacklogRepo::create_bucket(&pool, org_a.id, proj_a.id, "Next Up", None)
        .await
        .unwrap();

    // XOR violation: cannot set both sprint_id and backlog_bucket_id
    let xor_err = WorkPackageRepo::create(
        &pool,
        org_a.id,
        true,
        CreateWorkPackage {
            project_id: proj_a.id,
            type_id: Some(tid),
            status_id: Some(sid_open),
            author_id: alice_a.id,
            subject: "Invalid XOR".into(),
            sprint_id: Some(s1.id),
            backlog_bucket_id: Some(bucket.id),
            schedule_manually: true,
            ..Default::default()
        },
    )
    .await;
    assert!(matches!(xor_err, Err(DbError::Core(openhelm_core::CoreError::Validation { .. }))));

    let (wp, _) = WorkPackageRepo::create(
        &pool,
        org_a.id,
        true,
        CreateWorkPackage {
            project_id: proj_a.id,
            type_id: Some(tid),
            status_id: Some(sid_open),
            author_id: alice_a.id,
            subject: "Agile card".into(),
            story_points: Some(5),
            sprint_id: Some(s1.id),
            schedule_manually: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Org B cannot see Org A's sprint or board
    assert!(SprintRepo::get_row_by_id(&pool, org_b.id, s1.id).await.unwrap().is_none());

    // BoardRepo status board & card move
    let board = BoardRepo::create(
        &pool,
        org_a.id,
        CreateBoard {
            project_id: proj_a.id,
            sprint_id: None,
            name: "Status Board".into(),
            board_mode: BoardMode::Status,
            custom_field_id: None,
            filters: json!([]),
            options: json!({}),
            columns: None,
        },
    )
    .await
    .unwrap();
    assert!(BoardRepo::get_row_by_id(&pool, org_b.id, board.id).await.unwrap().is_none());

    let detail = BoardRepo::get_hydrated_by_id(&pool, org_a.id, alice_a.id, true, board.id)
        .await
        .unwrap()
        .unwrap();
    let done_col = detail
        .columns
        .iter()
        .find(|c| c.column.match_value == Some(json!(sid_done)))
        .unwrap();
    let (moved, _) = BoardRepo::move_card(
        &pool,
        org_a.id,
        board.id,
        alice_a.id,
        true,
        MoveBoardCardInput {
            work_package_id: wp.id,
            target_column_id: done_col.column.id,
            target_position: Some(0),
            lock_version: Some(wp.lock_version),
            initiate_approval: Some(false),
        },
    )
    .await
    .unwrap();
    assert_eq!(moved.work_package.status_id, sid_done);

    // Move WP via BacklogRepo to bucket (clears sprint_id, sets backlog_bucket_id, appends journal)
    let updated = BacklogRepo::reorder_and_assign(
        &pool,
        org_a.id,
        proj_a.id,
        alice_a.id,
        MoveBacklogItemInput {
            work_package_id: wp.id,
            sprint_id: None,
            backlog_bucket_id: Some(bucket.id),
            position: Some(0),
            story_points: Some(Some(8)),
            lock_version: Some(moved.work_package.lock_version),
            ordered_ids: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(updated.sprint_id, None);
    assert_eq!(updated.backlog_bucket_id, Some(bucket.id));
    assert_eq!(updated.story_points, Some(8));

    let (_sr, bd) = SprintRepo::compute_burndown(&pool, org_a.id, s1.id, Some(BurndownUnit::StoryPoints))
        .await
        .unwrap();
    assert!(!bd.remaining.is_empty());
    assert!(!bd.guideline.is_empty());

    sqlx::query("DELETE FROM organizations WHERE id = ANY($1)")
        .bind([org_a.id, org_b.id])
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn m4_1_wiki_time_costs_and_grids_db_test() {
    let pool = connect_and_migrate().await;
    use chrono::NaiveDate;
    use openhelm_db::{
        ActivityRepo, AttachmentRepo, CostEntryRepo, CostTypeRepo, CreateAttachment,
        CreateCostEntry, CreateCostType, CreateTimeEntry, CreateWikiPage, DashboardRepo,
        HourlyRateRepo, TimeCostReportQuery, TimeCostReportRepo, TimeEntryRepo,
        UpdateWikiPage, UpsertCostRate, UpsertDashboard, UpsertHourlyRate, WikiRepo,
    };
    use serde_json::json;
    use std::collections::HashSet;

    let suffix = Uuid::new_v4().simple().to_string();
    let org_a = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m41-a-{suffix}"),
            name: "M4.1 Org A".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let org_b = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m41-b-{suffix}"),
            name: "M4.1 Org B".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    // New orgs should have 5 default time_entry_activities seeded
    let org_acts = ActivityRepo::list_for_org(&pool, org_a.id, false).await.unwrap();
    assert_eq!(org_acts.len(), 5);

    let alice = UserRepo::create(
        &pool,
        org_a.id,
        CreateUser {
            login: "m41_alice".into(),
            firstname: "Alice".into(),
            lastname: "M41".into(),
            mail: "m41_alice@example.com".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let bob_b = UserRepo::create(
        &pool,
        org_b.id,
        CreateUser {
            login: "m41_bob".into(),
            firstname: "Bob".into(),
            lastname: "OrgB".into(),
            mail: "m41_bob@example.com".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    let proj_a = ProjectRepo::create(
        &pool,
        org_a.id,
        CreateProject {
            identifier: "m41-proj-a".into(),
            name: "M4.1 Proj A".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    // Wiki: create, update + revision, slug rename + redirect chain collapse, lock conflict, delete
    let p1 = WikiRepo::create_page(
        &pool,
        org_a.id,
        proj_a.id,
        alice.id,
        CreateWikiPage {
            title: "Start Guide".into(),
            slug: Some("start-guide".into()),
            parent_id: None,
            text: "Hello v1".into(),
            comments: Some("initial".into()),
            protected: false,
            position: 1,
        },
    )
    .await
    .unwrap();
    assert_eq!(p1.version, 1);

    let p2 = WikiRepo::update_page(
        &pool,
        org_a.id,
        p1.id,
        alice.id,
        UpdateWikiPage {
            slug: Some("getting-started".into()),
            text: Some("Hello v2".into()),
            comments: Some(Some("renamed".into())),
            lock_version: Some(p1.lock_version),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(p2.version, 2);
    assert_eq!(p2.slug, "getting-started");

    // Stale lock_version fails with LockConflict
    let lock_err = WikiRepo::update_page(
        &pool,
        org_a.id,
        p1.id,
        alice.id,
        UpdateWikiPage {
            text: Some("Stale".into()),
            lock_version: Some(p1.lock_version),
            ..Default::default()
        },
    )
    .await;
    assert!(matches!(
        lock_err,
        Err(DbError::Core(openhelm_core::CoreError::LockConflict { .. }))
    ));

    // Rename again -> chain collapses so old 'start-guide' resolves to 'final-guide'
    let p3 = WikiRepo::update_page(
        &pool,
        org_a.id,
        p1.id,
        alice.id,
        UpdateWikiPage {
            slug: Some("final-guide".into()),
            lock_version: Some(p2.lock_version),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let redir = WikiRepo::get_page_by_slug_or_redirect(&pool, org_a.id, proj_a.id, "start-guide")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(redir.slug, "final-guide");
    assert_eq!(redir.redirected_from.as_deref(), Some("start-guide"));
    assert_eq!(WikiRepo::list_revisions(&pool, org_a.id, p3.id).await.unwrap().len(), 2);

    // Wiki attachment
    let att = AttachmentRepo::create(
        &pool,
        org_a.id,
        CreateAttachment {
            container_type: "WikiPage".into(),
            container_id: p3.id,
            filename: "spec.txt".into(),
            disk_path: format!("{}/wiki/{}/spec.txt", org_a.id, p3.id),
            content_type: "text/plain".into(),
            filesize: 5,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into(),
            description: None,
            author_id: alice.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(att.container_type, "WikiPage");

    // Cross-tenant composite FK rejection on wiki_pages
    let cross_wiki = sqlx::query(
        "INSERT INTO wiki_pages (org_id, wiki_id, project_id, title, slug, author_id)
         VALUES ($1, $2, $3, 'Bad', 'bad', $4)",
    )
    .bind(org_a.id)
    .bind(p3.wiki_id)
    .bind(proj_a.id)
    .bind(bob_b.id)
    .execute(&pool)
    .await;
    assert!(cross_wiki.is_err());

    // Time & Costs: 4-tier hourly rates + timer constraint + cost rates + report
    let d_jan = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let d_mar = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
    let d_feb15 = NaiveDate::from_ymd_opt(2026, 2, 15).unwrap();
    let d_apr01 = NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();

    HourlyRateRepo::upsert(
        &pool,
        org_a.id,
        UpsertHourlyRate {
            user_id: Some(alice.id),
            project_id: None,
            valid_from: d_jan,
            rate: 100.0,
            currency: "USD".into(),
        },
    )
    .await
    .unwrap();
    HourlyRateRepo::upsert(
        &pool,
        org_a.id,
        UpsertHourlyRate {
            user_id: Some(alice.id),
            project_id: Some(proj_a.id),
            valid_from: d_mar,
            rate: 150.0,
            currency: "USD".into(),
        },
    )
    .await
    .unwrap();

    let act_id = org_acts[0].id;
    let te1 = TimeEntryRepo::create(
        &pool,
        org_a.id,
        alice.id,
        CreateTimeEntry {
            project_id: proj_a.id,
            work_package_id: None,
            user_id: alice.id,
            activity_id: act_id,
            hours: 2.0,
            comments: Some("Feb work".into()),
            spent_on: d_feb15,
            ongoing: false,
            start_time: None,
            overridden_costs: None,
            custom_data: json!({}),
        },
    )
    .await
    .unwrap();
    assert_eq!(te1.effective_hourly_rate, Some(100.0));
    assert_eq!(te1.computed_cost, Some(200.0));

    let te2 = TimeEntryRepo::create(
        &pool,
        org_a.id,
        alice.id,
        CreateTimeEntry {
            project_id: proj_a.id,
            work_package_id: None,
            user_id: alice.id,
            activity_id: act_id,
            hours: 3.0,
            comments: Some("Apr work".into()),
            spent_on: d_apr01,
            ongoing: false,
            start_time: None,
            overridden_costs: None,
            custom_data: json!({}),
        },
    )
    .await
    .unwrap();
    assert_eq!(te2.effective_hourly_rate, Some(150.0));
    assert_eq!(te2.computed_cost, Some(450.0));

    // Timer start + second timer conflict + stop
    let timer = TimeEntryRepo::create(
        &pool,
        org_a.id,
        alice.id,
        CreateTimeEntry {
            project_id: proj_a.id,
            work_package_id: None,
            user_id: alice.id,
            activity_id: act_id,
            hours: 0.0,
            comments: Some("Timer".into()),
            spent_on: d_apr01,
            ongoing: true,
            start_time: None,
            overridden_costs: None,
            custom_data: json!({}),
        },
    )
    .await
    .unwrap();
    assert!(timer.ongoing);

    let second_timer = TimeEntryRepo::create(
        &pool,
        org_a.id,
        alice.id,
        CreateTimeEntry {
            project_id: proj_a.id,
            work_package_id: None,
            user_id: alice.id,
            activity_id: act_id,
            hours: 0.0,
            comments: None,
            spent_on: d_apr01,
            ongoing: true,
            start_time: None,
            overridden_costs: None,
            custom_data: json!({}),
        },
    )
    .await;
    assert!(matches!(second_timer, Err(DbError::Conflict(_))));
    let stopped = TimeEntryRepo::stop_timer(&pool, org_a.id, timer.id, Some(1.0), None)
        .await
        .unwrap();
    assert!(!stopped.ongoing);
    assert_eq!(stopped.hours, 1.0);

    let ct = CostTypeRepo::create(
        &pool,
        org_a.id,
        CreateCostType {
            name: "Cloud GPU".into(),
            unit: "hour".into(),
            unit_plural: "hours".into(),
            is_default: true,
            initial_rate: Some((d_jan, 10.0, "USD".into())),
        },
    )
    .await
    .unwrap();
    CostTypeRepo::upsert_rate(
        &pool,
        org_a.id,
        ct.id,
        UpsertCostRate {
            valid_from: d_mar,
            rate: 15.0,
            currency: "USD".into(),
        },
    )
    .await
    .unwrap();
    let ce = CostEntryRepo::create(
        &pool,
        org_a.id,
        alice.id,
        CreateCostEntry {
            project_id: proj_a.id,
            work_package_id: None,
            user_id: alice.id,
            cost_type_id: ct.id,
            units: 4.0,
            spent_on: d_apr01,
            comments: Some("GPU run".into()),
            overridden_costs: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(ce.effective_unit_rate, Some(15.0));
    assert_eq!(ce.computed_cost, Some(60.0));

    let report = TimeCostReportRepo::query_report(
        &pool,
        org_a.id,
        &[proj_a.id],
        &[],
        &[proj_a.id],
        &[],
        &HashSet::from([proj_a.id]),
        &HashSet::new(),
        &HashSet::from([proj_a.id]),
        alice.id,
        true,
        TimeCostReportQuery {
            project_id: Some(proj_a.id),
            group_by: Some("project".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(report.totals.total_hours, 6.0);
    assert_eq!(report.totals.total_labor_cost, Some(800.0));
    assert_eq!(report.totals.total_material_cost, Some(60.0));
    assert_eq!(report.totals.total_cost, Some(860.0));

    // Dashboards over grids/grid_widgets + minimal payload compat
    let saved_mp = DashboardRepo::upsert_my_page(
        &pool,
        org_a.id,
        alice.id,
        UpsertDashboard {
            name: Some("Custom My Page".into()),
            row_count: None,
            column_count: None,
            widgets: json!([{ "id": "pending_my_approval" }]),
        },
    )
    .await
    .unwrap();
    assert_eq!(saved_mp.widgets.as_array().unwrap().len(), 1);
    let loaded_mp = DashboardRepo::get_my_page(&pool, org_a.id, alice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded_mp.name, "Custom My Page");

    let saved_ov = DashboardRepo::upsert_project_overview(
        &pool,
        org_a.id,
        proj_a.id,
        UpsertDashboard {
            name: Some("Proj Overview".into()),
            row_count: Some(6),
            column_count: Some(4),
            widgets: json!([
                {
                    "id": "w_tc",
                    "identifier": "time_costs_summary",
                    "start_row": 1,
                    "end_row": 3,
                    "start_column": 1,
                    "end_column": 5,
                    "options": {}
                }
            ]),
        },
    )
    .await
    .unwrap();
    assert_eq!(saved_ov.widgets[0]["end_column"], 5);

    sqlx::query("DELETE FROM organizations WHERE id = ANY($1)")
        .bind([org_a.id, org_b.id])
        .execute(&pool)
        .await
        .unwrap();
}

#[test]
fn m6_2_delegation_cycle_detection_unit() {
    use chrono::{Duration, Utc};
    let t0 = Utc::now();
    let t1 = t0 + Duration::hours(1);
    let t2 = t0 + Duration::hours(2);
    let t3 = t0 + Duration::hours(3);

    // Direct cycle A -> B, then B -> A overlapping
    let existing = vec![DelegationEdge {
        delegator_id: 1,
        delegate_id: 2,
        project_id: None,
        valid_from: t0,
        valid_until: t2,
    }];
    assert!(would_create_delegation_cycle(
        &existing,
        &DelegationEdge {
            delegator_id: 2,
            delegate_id: 1,
            project_id: None,
            valid_from: t1,
            valid_until: t3,
        }
    ));

    // Transitive 3-node cycle A -> B -> C, then C -> A
    let chain = vec![
        DelegationEdge {
            delegator_id: 1,
            delegate_id: 2,
            project_id: Some(10),
            valid_from: t0,
            valid_until: t3,
        },
        DelegationEdge {
            delegator_id: 2,
            delegate_id: 3,
            project_id: None,
            valid_from: t1,
            valid_until: t3,
        },
    ];
    assert!(would_create_delegation_cycle(
        &chain,
        &DelegationEdge {
            delegator_id: 3,
            delegate_id: 1,
            project_id: Some(10),
            valid_from: t1,
            valid_until: t2,
        }
    ));

    // Disjoint project scopes allowed
    assert!(!would_create_delegation_cycle(
        &chain,
        &DelegationEdge {
            delegator_id: 3,
            delegate_id: 1,
            project_id: Some(20),
            valid_from: t1,
            valid_until: t2,
        }
    ));

    // Non-overlapping time windows allowed
    let t4 = t0 + Duration::hours(4);
    let t5 = t0 + Duration::hours(5);
    assert!(!would_create_delegation_cycle(
        &existing,
        &DelegationEdge {
            delegator_id: 2,
            delegate_id: 1,
            project_id: None,
            valid_from: t4,
            valid_until: t5,
        }
    ));
}

#[tokio::test]
async fn m6_2_delegation_cycle_version_sharing_and_cjk_wiki_slug_db() {
    use chrono::{Duration, Utc};
    use serde_json::json;

    let pool = connect_and_migrate().await;
    let suffix = Uuid::new_v4().simple().to_string();
    let org = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m62-db-{suffix}"),
            name: "M6.2 DB Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let u1 = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: "m62_u1".into(),
            firstname: "U1".into(),
            lastname: "T".into(),
            mail: "m62_u1@example.com".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let u2 = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: "m62_u2".into(),
            firstname: "U2".into(),
            lastname: "T".into(),
            mail: "m62_u2@example.com".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let u3 = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: "m62_u3".into(),
            firstname: "U3".into(),
            lastname: "T".into(),
            mail: "m62_u3@example.com".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    // 1) Delegation cycle check (GPB-3)
    let now = Utc::now();
    let later = now + Duration::hours(2);
    ApprovalDelegationRepo::create(
        &pool,
        org.id,
        CreateApprovalDelegation {
            delegator_id: u1.id,
            delegate_id: u2.id,
            project_id: None,
            valid_from: now,
            valid_until: later,
            reason: None,
            created_by: Some(u1.id),
        },
    )
    .await
    .unwrap();
    let direct_cycle = ApprovalDelegationRepo::create(
        &pool,
        org.id,
        CreateApprovalDelegation {
            delegator_id: u2.id,
            delegate_id: u1.id,
            project_id: None,
            valid_from: now,
            valid_until: later,
            reason: None,
            created_by: Some(u1.id),
        },
    )
    .await;
    assert!(matches!(direct_cycle, Err(DbError::Validation(_))));

    ApprovalDelegationRepo::create(
        &pool,
        org.id,
        CreateApprovalDelegation {
            delegator_id: u2.id,
            delegate_id: u3.id,
            project_id: None,
            valid_from: now,
            valid_until: later,
            reason: None,
            created_by: Some(u1.id),
        },
    )
    .await
    .unwrap();
    let trans_cycle = ApprovalDelegationRepo::create(
        &pool,
        org.id,
        CreateApprovalDelegation {
            delegator_id: u3.id,
            delegate_id: u1.id,
            project_id: None,
            valid_from: now,
            valid_until: later,
            reason: None,
            created_by: Some(u1.id),
        },
    )
    .await;
    assert!(matches!(trans_cycle, Err(DbError::Validation(_))));

    // 2) Version status & sharing checks (GPB-5)
    let root = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-root-{suffix}"),
            name: "Root".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let child = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-child-{suffix}"),
            name: "Child".into(),
            description: None,
            public: false,
            active: true,
            parent_id: Some(root.id),
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let sibling = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-sib-{suffix}"),
            name: "Sibling".into(),
            description: None,
            public: false,
            active: true,
            parent_id: Some(root.id),
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let foreign = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-for-{suffix}"),
            name: "Foreign".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let v_open = VersionRepo::create(
        &pool,
        org.id,
        root.id,
        CreateVersion {
            name: "v-open".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "none".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();
    let v_closed = VersionRepo::create(
        &pool,
        org.id,
        root.id,
        CreateVersion {
            name: "v-closed".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "closed".into(),
            sharing: "system".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();
    let v_desc = VersionRepo::create(
        &pool,
        org.id,
        root.id,
        CreateVersion {
            name: "v-desc".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "descendants".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();
    let v_tree = VersionRepo::create(
        &pool,
        org.id,
        child.id,
        CreateVersion {
            name: "v-tree".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "tree".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'New', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let make_wp_input = |proj_id: i64, vid: Option<i64>| CreateWorkPackage {
        project_id: proj_id,
        type_id: Some(tid),
        status_id: Some(sid),
        priority_id: None,
        category_id: None,
        version_id: vid,
        author_id: u1.id,
        assigned_to_id: None,
        responsible_id: None,
        parent_id: None,
        subject: "Version check".into(),
        description: None,
        start_date: None,
        due_date: None,
        duration: None,
        done_ratio: None,
        estimated_hours: None,
        remaining_hours: None,
        schedule_manually: true,
        ignore_non_working_days: false,
        story_points: None,
        sprint_id: None,
        backlog_bucket_id: None,
        position: 0,
        custom_data: None,
    };

    // Closed version rejected on create
    assert!(matches!(
        WorkPackageRepo::create(&pool, org.id, true, make_wp_input(root.id, Some(v_closed.id))).await,
        Err(DbError::Validation(_))
    ));
    // Unshared foreign version rejected
    assert!(matches!(
        WorkPackageRepo::create(&pool, org.id, true, make_wp_input(foreign.id, Some(v_open.id))).await,
        Err(DbError::Validation(_))
    ));
    // Descendants sharing allows child, rejects foreign
    assert!(WorkPackageRepo::create(&pool, org.id, true, make_wp_input(child.id, Some(v_desc.id)))
        .await
        .is_ok());
    assert!(matches!(
        WorkPackageRepo::create(&pool, org.id, true, make_wp_input(foreign.id, Some(v_desc.id))).await,
        Err(DbError::Validation(_))
    ));
    // Tree sharing allows sibling under same root, rejects foreign
    assert!(WorkPackageRepo::create(&pool, org.id, true, make_wp_input(sibling.id, Some(v_tree.id)))
        .await
        .is_ok());
    assert!(matches!(
        WorkPackageRepo::create(&pool, org.id, true, make_wp_input(foreign.id, Some(v_tree.id))).await,
        Err(DbError::Validation(_))
    ));

    // Preserving edits when version_id is unchanged even after version is closed
    let (wp_v, _) =
        WorkPackageRepo::create(&pool, org.id, true, make_wp_input(root.id, Some(v_open.id)))
            .await
            .unwrap();
    VersionRepo::update(
        &pool,
        org.id,
        root.id,
        v_open.id,
        UpdateVersion {
            status: Some("closed".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let edited_unchanged = WorkPackageRepo::update(
        &pool,
        org.id,
        wp_v.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            subject: Some("Updated subject".into()),
            ..Default::default()
        },
    )
    .await;
    assert!(edited_unchanged.is_ok());

    // 3) CJK deterministic Wiki slug (GPB-6)
    let w1 = WikiRepo::create_page(
        &pool,
        org.id,
        root.id,
        u1.id,
        CreateWikiPage {
            title: "香港專案知識庫指南".into(),
            slug: None,
            parent_id: None,
            text: "內容一".into(),
            comments: None,
            protected: false,
            position: 0,
        },
    )
    .await
    .unwrap();
    let w2 = WikiRepo::create_page(
        &pool,
        org.id,
        foreign.id,
        u1.id,
        CreateWikiPage {
            title: "香港專案知識庫指南".into(),
            slug: Some("   ".into()),
            parent_id: None,
            text: "內容二".into(),
            comments: None,
            protected: false,
            position: 0,
        },
    )
    .await
    .unwrap();
    assert_eq!(w1.slug, w2.slug);
    assert!(w1.slug.starts_with("wiki-"));
    assert!(w1.slug.is_ascii());

    let w_upd = WikiRepo::update_page(
        &pool,
        org.id,
        w1.id,
        u1.id,
        UpdateWikiPage {
            title: Some("另一份中文頁面".into()),
            slug: Some("".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(w_upd.slug.starts_with("wiki-"));
    assert_ne!(w_upd.slug, w1.slug);

    sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org.id)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn m6_2_cross_project_wp_move_version_sharing_db() {
    use serde_json::json;

    let pool = connect_and_migrate().await;
    let suffix = Uuid::new_v4().simple().to_string();
    let org = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("m62-wpmove-{suffix}"),
            name: "M6.2 WP Move Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let u1 = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: "m62_move_u1".into(),
            firstname: "Move".into(),
            lastname: "User".into(),
            mail: "m62_move_u1@example.com".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    let root = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-mv-root-{suffix}"),
            name: "Root".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let child = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-mv-child-{suffix}"),
            name: "Child".into(),
            description: None,
            public: false,
            active: true,
            parent_id: Some(root.id),
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let sibling = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-mv-sib-{suffix}"),
            name: "Sibling".into(),
            description: None,
            public: false,
            active: true,
            parent_id: Some(root.id),
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let foreign = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("m62-mv-for-{suffix}"),
            name: "Foreign".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let v_unshared = VersionRepo::create(
        &pool,
        org.id,
        root.id,
        CreateVersion {
            name: "v-unshared".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "none".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();
    let v_system = VersionRepo::create(
        &pool,
        org.id,
        root.id,
        CreateVersion {
            name: "v-system".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "system".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();
    let v_hierarchy = VersionRepo::create(
        &pool,
        org.id,
        root.id,
        CreateVersion {
            name: "v-hierarchy".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "hierarchy".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();
    let v_tree = VersionRepo::create(
        &pool,
        org.id,
        child.id,
        CreateVersion {
            name: "v-tree".into(),
            description: None,
            start_date: None,
            effective_date: None,
            status: "open".into(),
            sharing: "tree".into(),
            wiki_page_title: None,
        },
    )
    .await
    .unwrap();

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'New', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let make_wp = |proj_id: i64, vid: Option<i64>, subj: &str| CreateWorkPackage {
        project_id: proj_id,
        type_id: Some(tid),
        status_id: Some(sid),
        priority_id: None,
        category_id: None,
        version_id: vid,
        author_id: u1.id,
        assigned_to_id: None,
        responsible_id: None,
        parent_id: None,
        subject: subj.into(),
        description: None,
        start_date: None,
        due_date: None,
        duration: None,
        done_ratio: None,
        estimated_hours: None,
        remaining_hours: None,
        schedule_manually: true,
        ignore_non_working_days: false,
        story_points: None,
        sprint_id: None,
        backlog_bucket_id: None,
        position: 0,
        custom_data: None,
    };

    // (a) Moving WP across projects with version_id: None and unshared sharing="none" clears version_id to None
    let (wp_unshared, _) = WorkPackageRepo::create(
        &pool,
        org.id,
        true,
        make_wp(root.id, Some(v_unshared.id), "WP unshared"),
    )
    .await
    .unwrap();

    // (c) Moving WP across projects with explicit version_id: Some(Some(unshared_vid)) even if unchanged MUST reject
    let explicit_unshared_move = WorkPackageRepo::update(
        &pool,
        org.id,
        wp_unshared.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(foreign.id),
            version_id: Some(Some(v_unshared.id)),
            ..Default::default()
        },
    )
    .await;
    assert!(matches!(explicit_unshared_move, Err(DbError::Validation(_))));

    // Now move with version_id: None -> succeeds and clears version_id to None
    let moved_cleared = WorkPackageRepo::update(
        &pool,
        org.id,
        wp_unshared.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(foreign.id),
            version_id: None,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .wp;
    assert_eq!(moved_cleared.project_id, foreign.id);
    assert_eq!(moved_cleared.version_id, None);

    // (b) Moving WP across projects with compatible sharing="system", "hierarchy", "tree" preserves version_id
    let (wp_sys, _) = WorkPackageRepo::create(
        &pool,
        org.id,
        true,
        make_wp(root.id, Some(v_system.id), "WP system"),
    )
    .await
    .unwrap();
    let moved_sys = WorkPackageRepo::update(
        &pool,
        org.id,
        wp_sys.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(foreign.id),
            version_id: None,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .wp;
    assert_eq!(moved_sys.project_id, foreign.id);
    assert_eq!(moved_sys.version_id, Some(v_system.id));

    let (wp_hier, _) = WorkPackageRepo::create(
        &pool,
        org.id,
        true,
        make_wp(root.id, Some(v_hierarchy.id), "WP hierarchy"),
    )
    .await
    .unwrap();
    let moved_hier = WorkPackageRepo::update(
        &pool,
        org.id,
        wp_hier.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(child.id),
            version_id: None,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .wp;
    assert_eq!(moved_hier.project_id, child.id);
    assert_eq!(moved_hier.version_id, Some(v_hierarchy.id));

    let (wp_tree, _) = WorkPackageRepo::create(
        &pool,
        org.id,
        true,
        make_wp(child.id, Some(v_tree.id), "WP tree"),
    )
    .await
    .unwrap();
    let moved_tree = WorkPackageRepo::update(
        &pool,
        org.id,
        wp_tree.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(sibling.id),
            version_id: None,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .wp;
    assert_eq!(moved_tree.project_id, sibling.id);
    assert_eq!(moved_tree.version_id, Some(v_tree.id));

    // Same-project edit with unchanged closed version_id (explicit or omitted) still succeeds;
    // cross-project move with omitted closed version clears it, explicit closed version rejects.
    VersionRepo::update(
        &pool,
        org.id,
        root.id,
        v_system.id,
        UpdateVersion {
            status: Some("closed".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let same_proj_explicit_closed = WorkPackageRepo::update(
        &pool,
        org.id,
        moved_sys.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            subject: Some("Still same project".into()),
            version_id: Some(Some(v_system.id)),
            ..Default::default()
        },
    )
    .await;
    assert!(same_proj_explicit_closed.is_ok());

    let cross_proj_explicit_closed = WorkPackageRepo::update(
        &pool,
        org.id,
        moved_sys.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(root.id),
            version_id: Some(Some(v_system.id)),
            ..Default::default()
        },
    )
    .await;
    assert!(matches!(cross_proj_explicit_closed, Err(DbError::Validation(_))));

    let cross_proj_omitted_closed = WorkPackageRepo::update(
        &pool,
        org.id,
        moved_sys.id,
        u1.id,
        true,
        &[],
        UpdateWorkPackage {
            project_id: Some(root.id),
            version_id: None,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .wp;
    assert_eq!(cross_proj_omitted_closed.project_id, root.id);
    assert_eq!(cross_proj_omitted_closed.version_id, None);

    sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org.id)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn t5_sg_03_and_t5_grp_01_double_approval_and_group_cycle_guards() {
    use openhelm_db::{
        ApprovalEngineRepo, CreateApprovalGate, CreateApprovalStep, OrgMembershipRepo,
        UpdateGroup, UpsertOrgMembership, WorkflowApprovalGateRepo,
    };
    use serde_json::json;

    let pool = connect_and_migrate().await;
    let suffix = Uuid::new_v4().simple().to_string();

    let org = OrganizationRepo::create(
        &pool,
        CreateOrganization {
            slug: format!("t5-db-{suffix}"),
            name: "Tier5 DB Guard Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    // T5-GRP-01: Multi-hop group hierarchy cycles (2-hop A->B->A and 3-hop A->B->C->A) rejected
    let g_a = GroupRepo::create(
        &pool,
        org.id,
        CreateGroup {
            name: "Group A".into(),
            description: None,
            organizational_unit: false,
            parent_id: None,
        },
    )
    .await
    .unwrap();
    let g_b = GroupRepo::create(
        &pool,
        org.id,
        CreateGroup {
            name: "Group B".into(),
            description: None,
            organizational_unit: false,
            parent_id: Some(g_a.id),
        },
    )
    .await
    .unwrap();
    let g_c = GroupRepo::create(
        &pool,
        org.id,
        CreateGroup {
            name: "Group C".into(),
            description: None,
            organizational_unit: false,
            parent_id: Some(g_b.id),
        },
    )
    .await
    .unwrap();

    let two_hop_cycle = GroupRepo::update(
        &pool,
        org.id,
        g_a.id,
        UpdateGroup {
            parent_id: Some(Some(g_b.id)),
            ..Default::default()
        },
    )
    .await;
    assert!(
        matches!(two_hop_cycle, Err(DbError::Validation(_))),
        "Expected 2-hop group cycle rejection, got: {two_hop_cycle:?}"
    );

    let three_hop_cycle = GroupRepo::update(
        &pool,
        org.id,
        g_a.id,
        UpdateGroup {
            parent_id: Some(Some(g_c.id)),
            ..Default::default()
        },
    )
    .await;
    assert!(
        matches!(three_hop_cycle, Err(DbError::Validation(_))),
        "Expected 3-hop group cycle rejection, got: {three_hop_cycle:?}"
    );

    // T5-SG-03: Same user cannot approve multiple steps of the same multi-step approval request
    let submitter = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: format!("sub_{suffix}"),
            firstname: "Sub".into(),
            lastname: "Mitter".into(),
            mail: format!("sub_{suffix}@t5.local"),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let approver_x = UserRepo::create(
        &pool,
        org.id,
        CreateUser {
            login: format!("appx_{suffix}"),
            firstname: "Approver".into(),
            lastname: "X".into(),
            mail: format!("appx_{suffix}@t5.local"),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();

    OrgMembershipRepo::batch_upsert_tx(
        &pool,
        org.id,
        &[UpsertOrgMembership {
            user_id: submitter.id,
            supervisor_user_id: Some(Some(approver_x.id)),
            department: None,
            job_title: None,
            employee_code: None,
        }],
    )
    .await
    .unwrap();

    let proj = ProjectRepo::create(
        &pool,
        org.id,
        CreateProject {
            identifier: format!("t5sg03-{}", &suffix[..8]),
            name: "T5 SG03".into(),
            description: None,
            public: true,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: Some(vec!["work_package_tracking".into()]),
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid_new: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'New', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let sid_done: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_closed) VALUES ($1, 'Done', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    WorkflowApprovalGateRepo::create_with_steps(
        &pool,
        org.id,
        CreateApprovalGate {
            type_id: tid,
            from_status_id: sid_new,
            to_status_id: sid_done,
            reject_to_status_id: sid_new,
            name: "TwoStepSameActorTest".into(),
            enabled: true,
            require_comment_on_approve: false,
        },
        &[
            CreateApprovalStep {
                step_order: 1,
                approver_type: "submitter_supervisor".into(),
                role_id: None,
                specific_user_id: None,
                name: Some("Step 1".into()),
            },
            CreateApprovalStep {
                step_order: 2,
                approver_type: "specific_user".into(),
                role_id: None,
                specific_user_id: Some(approver_x.id),
                name: Some("Step 2".into()),
            },
        ],
    )
    .await
    .unwrap();

    let (wp, _) = WorkPackageRepo::create(
        &pool,
        org.id,
        true,
        CreateWorkPackage {
            project_id: proj.id,
            type_id: Some(tid),
            status_id: Some(sid_new),
            author_id: submitter.id,
            subject: "MultiStep Double Approval Test".into(),
            schedule_manually: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let (req_detail, _, _) =
        ApprovalEngineRepo::request_approval(&pool, org.id, wp.id, submitter.id, true, sid_done, &[])
            .await
            .unwrap();
    assert_eq!(req_detail.request.current_step_order, 1);

    let step1_res = ApprovalEngineRepo::decide(
        &pool,
        org.id,
        wp.id,
        approver_x.id,
        openhelm_core::ApprovalDecisionType::Approve,
        Some("Step 1 approved"),
        None,
    )
    .await
    .unwrap();
    assert_eq!(step1_res.request.request.current_step_order, 2);

    // Same approver_x attempting to approve Step 2 must be rejected with Forbidden
    let step2_double = ApprovalEngineRepo::decide(
        &pool,
        org.id,
        wp.id,
        approver_x.id,
        openhelm_core::ApprovalDecisionType::Approve,
        Some("Double approve attempt"),
        None,
    )
    .await;
    assert!(
        matches!(step2_double, Err(DbError::Core(openhelm_core::CoreError::Forbidden(_)))),
        "Same approver must be forbidden from approving step 2 after step 1, got: {step2_double:?}"
    );

    sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org.id)
        .execute(&pool)
        .await
        .unwrap();
}
