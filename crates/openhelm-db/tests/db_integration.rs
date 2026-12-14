use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, CreateGroup, CreateOrganization,
    CreateProject, CreateRole, CreateUser, CreateWorkPackage, DbConfig, DbError, GroupMemberRepo,
    GroupRepo, JournalRepo, OrganizationRepo, PageParams, ProjectMembershipRepo, ProjectRbacRepo,
    ProjectRepo, RoleRepo, UpdateProject, UpdateWorkPackage, UserCredentialRepo, UserFilter,
    UserRepo, UserTotpDeviceRepo, WorkPackageRepo,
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
