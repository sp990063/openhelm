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
