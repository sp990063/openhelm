use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{Duration, Utc};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, CreateOrganization, CreateUser, DbConfig,
    OrganizationRepo, UserCredentialRepo, UserRepo,
};
use openhelm_server::build_router;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tower::ServiceExt;
use uuid::Uuid;

fn test_db_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
    })
}

struct M12TestCtx {
    pool: PgPool,
    state: AppState,
    files_dir: PathBuf,
}

async fn setup_ctx() -> M12TestCtx {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info,openhelm_db=debug,openhelm_server=debug")
        .try_init();
    let db_url = test_db_url();
    let pool = create_pool(&DbConfig::from_url(db_url.clone()))
        .await
        .expect("connect PG17");
    run_migrations(&pool).await.expect("run migrations");
    ensure_admin_bootstrap(&pool)
        .await
        .expect("admin bootstrap");

    let files_dir =
        std::env::temp_dir().join(format!("openhelm-m12-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-m12-test".to_string(),
        jwt_ttl_secs: 3600,
        base_url: "http://localhost:8080".to_string(),
        default_org_id: 1,
        files_dir: files_dir.clone(),
        max_attachment_bytes: 5 * 1024 * 1024,
        ..Default::default()
    };
    let state = AppState::new(pool.clone(), cfg).expect("AppState");
    M12TestCtx {
        pool,
        state,
        files_dir,
    }
}

struct SeededOrg {
    org_id: i64,
    admin_token: String,
    #[allow(dead_code)]
    admin_id: i64,
    type_id: i64,
    status_new_id: i64,
    status_in_progress_id: i64,
    status_closed_id: i64,
    status_excluded_id: i64,
    #[allow(dead_code)]
    priority_normal_id: i64,
    role_admin_id: i64,
    role_member_id: i64,
    role_reader_id: i64,
}

async fn seed_isolated_org(ctx: &M12TestCtx, app: &axum::Router) -> SeededOrg {
    let suffix = Uuid::new_v4().simple().to_string();
    let slug = format!("m12-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: slug.clone(),
            name: format!("M12 Org {suffix}"),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw = "AdminPass123!";
    let hash = openhelm_auth::hash_password_argon2(pw.into())
        .await
        .unwrap();
    let admin = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "orgadmin".into(),
            firstname: "Org".into(),
            lastname: "Admin".into(),
            mail: format!("admin@{slug}.local"),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, admin.id, "argon2id", &hash)
        .await
        .unwrap();

    let (st, login_res) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": pw, "org_slug": slug })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "admin login: {login_res}");
    let admin_token = login_res["access_token"].as_str().unwrap().to_string();

    // Create Roles: ProjectAdmin (all perms), Member (WP + internal comments + attachments + watchers), Reader (view only), Non-member (builtin=1)
    let (_, r_admin) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_token),
        Some(json!({
            "name": "Project Admin",
            "permissions": [
                "view_project", "edit_project", "select_project_modules", "manage_members",
                "manage_project_supervisors", "manage_versions", "manage_categories",
                "view_work_packages", "add_work_packages", "edit_work_packages", "delete_work_packages",
                "assign_work_packages", "add_work_package_notes", "view_internal_comments",
                "add_internal_comments", "manage_work_package_relations", "view_work_package_watchers",
                "manage_work_package_watchers", "add_attachments", "delete_attachments",
                "view_queries", "save_queries", "manage_public_queries", "approve_work_packages"
            ]
        })),
    )
    .await;
    let role_admin_id = r_admin["id"].as_i64().unwrap();

    let (_, r_member) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_token),
        Some(json!({
            "name": "Member",
            "permissions": [
                "view_project", "view_work_packages", "add_work_packages", "edit_work_packages",
                "assign_work_packages", "add_work_package_notes", "view_internal_comments",
                "add_internal_comments", "manage_work_package_relations", "view_work_package_watchers",
                "manage_work_package_watchers", "add_attachments", "view_queries", "save_queries",
                "approve_work_packages"
            ]
        })),
    )
    .await;
    let role_member_id = r_member["id"].as_i64().unwrap();

    let (_, r_reader) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_token),
        Some(json!({
            "name": "Reader",
            "permissions": ["view_project", "view_work_packages", "view_queries"]
        })),
    )
    .await;
    let role_reader_id = r_reader["id"].as_i64().unwrap();

    // Seed Non-member builtin=1 role for public project fallback
    let non_member_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (org_id, name, role_type, builtin, position)
         VALUES ($1, 'Non-member', 'project', 1, 99) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    for p in ["view_project", "view_work_packages", "view_queries"] {
        sqlx::query("INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, $3)")
            .bind(org.id)
            .bind(non_member_id)
            .bind(p)
            .execute(&ctx.pool)
            .await
            .unwrap();
    }

    // Create Types, Statuses, Priorities, Workflows
    let (_, t_task) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/types",
        Some(&admin_token),
        Some(json!({ "name": "Task", "is_default": true })),
    )
    .await;
    let type_id = t_task["id"].as_i64().unwrap();

    let (_, s_new) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "New", "is_default": true, "category": "to_do" })),
    )
    .await;
    let status_new_id = s_new["id"].as_i64().unwrap();

    let (_, s_prog) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "In progress", "category": "in_progress", "default_done_ratio": 50 })),
    )
    .await;
    let status_in_progress_id = s_prog["id"].as_i64().unwrap();

    let (_, s_closed) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "Closed", "is_closed": true, "category": "closed", "default_done_ratio": 100 })),
    )
    .await;
    let status_closed_id = s_closed["id"].as_i64().unwrap();

    let (_, s_excl) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "Rejected", "is_closed": true, "excluded_from_totals": true, "category": "closed" })),
    )
    .await;
    let status_excluded_id = s_excl["id"].as_i64().unwrap();

    let (_, p_norm) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/priorities",
        Some(&admin_token),
        Some(json!({ "name": "Normal", "is_default": true })),
    )
    .await;
    let priority_normal_id = p_norm["id"].as_i64().unwrap();

    // Seed workflows for Member role (New -> In progress, In progress -> Closed, In progress -> Rejected)
    for role_id in [role_admin_id, role_member_id] {
        let (wst, _) = send_json(
            app,
            Method::POST,
            "/api/v1/admin/workflows",
            Some(&admin_token),
            Some(json!({
                "type_id": type_id,
                "role_id": role_id,
                "transitions": [
                    { "old_status_id": status_new_id, "new_status_id": status_in_progress_id },
                    { "old_status_id": status_in_progress_id, "new_status_id": status_closed_id },
                    { "old_status_id": status_in_progress_id, "new_status_id": status_excluded_id },
                    { "old_status_id": status_new_id, "new_status_id": status_closed_id }
                ]
            })),
        )
        .await;
        assert_eq!(wst, StatusCode::CREATED);
    }

    SeededOrg {
        org_id: org.id,
        admin_token,
        admin_id: admin.id,
        type_id,
        status_new_id,
        status_in_progress_id,
        status_closed_id,
        status_excluded_id,
        priority_normal_id,
        role_admin_id,
        role_member_id,
        role_reader_id,
    }
}

async fn create_and_login_user(
    app: &axum::Router,
    pool: &PgPool,
    org_id: i64,
    admin_token: &str,
    login: &str,
    language: &str,
) -> (i64, String) {
    let pw = "UserPass123!";
    let (st, created) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/users",
        Some(admin_token),
        Some(json!({
            "login": login,
            "firstname": login,
            "lastname": "User",
            "email": format!("{login}@m12.local"),
            "password": pw,
            "language": language
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "create user {login}: {created}");
    let uid = created["id"].as_i64().unwrap();
    let slug: String = sqlx::query_scalar("SELECT slug FROM organizations WHERE id = $1")
        .bind(org_id)
        .fetch_one(pool)
        .await
        .unwrap();

    let (lst, lres) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": login, "password": pw, "org_slug": slug })),
    )
    .await;
    assert_eq!(lst, StatusCode::OK, "login {login}: {lres}");
    (uid, lres["access_token"].as_str().unwrap().to_string())
}

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(tok) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    let req = if let Some(b) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, val)
}

async fn send_json_with_lang(
    app: &axum::Router,
    method: Method,
    uri: &str,
    bearer: &str,
    lang: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
        .header(header::ACCEPT_LANGUAGE, lang);
    let req = if let Some(b) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, val)
}

async fn cleanup_ctx(ctx: &M12TestCtx, org_ids: &[i64]) {
    for &oid in org_ids {
        let _ = sqlx::query("DELETE FROM organizations WHERE id = $1")
            .bind(oid)
            .execute(&ctx.pool)
            .await;
    }
    let _ = tokio::fs::remove_dir_all(&ctx.files_dir).await;
}

#[tokio::test]
async fn t_m12_projects_ltree_modules_rbac_overrides_versions_categories() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_isolated_org(&ctx, &app).await;
    let org2 = seed_isolated_org(&ctx, &app).await;

    let (alice_id, alice_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "alice", "en").await;
    let (bob_id, bob_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "bob", "en").await;
    let (_carol_id, carol_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "carol", "en").await;

    // 1. Create root, child, grandchild projects
    let (st, p_root) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "eng-root", "name": "Engineering Root", "status_code": "on_track" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let root_id = p_root["id"].as_i64().unwrap();

    let (st, p_child) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "eng-child", "name": "Engineering Child", "parent_id": root_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let child_id = p_child["id"].as_i64().unwrap();

    let (st, p_grand) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "eng-grand", "name": "Grandchild", "parent_id": child_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let grand_id = p_grand["id"].as_i64().unwrap();
    assert_eq!(
        p_grand["path"],
        format!("{root_id}.{child_id}.{grand_id}")
    );

    let (st, p_alt) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "alt-root", "name": "Alt Root", "public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let alt_id = p_alt["id"].as_i64().unwrap();

    // Cycle detection: re-parenting root under grandchild must fail 422
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/projects/{root_id}"),
        Some(&org.admin_token),
        Some(json!({ "parent_id": grand_id })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // Re-parent child under alt_id -> updates grandchild path atomically
    let (st, moved_child) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/projects/{child_id}"),
        Some(&org.admin_token),
        Some(json!({ "parent_id": alt_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_child["path"], format!("{alt_id}.{child_id}"));

    let (st, moved_grand) = send_json(
        &app,
        Method::GET,
        "/api/v1/projects/eng-grand",
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        moved_grand["path"],
        format!("{alt_id}.{child_id}.{grand_id}")
    );

    // 2. Out-of-scope modules must be rejected 422
    for bad_mod in [
        "meetings",
        "news",
        "forums",
        "documents",
        "budgets",
        "storages",
        "github",
        "gitlab",
        "bim",
        "repositories",
    ] {
        let (st, _) = send_json(
            &app,
            Method::PUT,
            &format!("/api/v1/projects/{root_id}/modules"),
            Some(&org.admin_token),
            Some(json!({ "enabled_modules": ["work_package_tracking", bad_mod] })),
        )
        .await;
        assert_eq!(
            st,
            StatusCode::UNPROCESSABLE_ENTITY,
            "Module {bad_mod} must be rejected"
        );
    }

    let (st, mod_res) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{root_id}/modules"),
        Some(&org.admin_token),
        Some(json!({ "enabled_modules": ["work_package_tracking", "gantt", "wiki"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mod_res["enabled_modules"].as_array().unwrap().len(), 3);

    // 3. Memberships (user + group) & RBAC + public Non-member fallback
    let (st, grp) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&org.admin_token),
        Some(json!({ "name": "Platform Group" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let grp_id = grp["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/admin/groups/{grp_id}/members"),
        Some(&org.admin_token),
        Some(json!({ "user_ids": [bob_id] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Add Alice directly as Reader on root, Group (Bob) as Project Admin on root
    let (st, m_alice) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{root_id}/memberships"),
        Some(&org.admin_token),
        Some(json!({ "user_id": alice_id, "role_ids": [org.role_reader_id] })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let m_alice_id = m_alice["id"].as_i64().unwrap();

    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{root_id}/memberships"),
        Some(&org.admin_token),
        Some(json!({ "group_id": grp_id, "role_ids": [org.role_admin_id] })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Alice (Reader) can view root, cannot manage versions (403); Carol (no membership) gets 403 on private root, 200 on public alt_id
    assert_eq!(
        send_json(&app, Method::GET, &format!("/api/v1/projects/{root_id}"), Some(&alice_tok), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{root_id}/versions"),
            Some(&alice_tok),
            Some(json!({ "name": "v1.0" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_json(&app, Method::GET, &format!("/api/v1/projects/{root_id}"), Some(&carol_tok), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_json(&app, Method::GET, &format!("/api/v1/projects/{alt_id}"), Some(&carol_tok), None)
            .await
            .0,
        StatusCode::OK
    );

    // Bob (via group Project Admin) CAN create versions, categories, supervisor overrides
    let (st, ver_bad) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{root_id}/versions"),
        Some(&bob_tok),
        Some(json!({ "name": "Bad", "start_date": "2026-06-10", "effective_date": "2026-06-01" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "bad dates: {ver_bad}");

    let (st, ver_ok) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{root_id}/versions"),
        Some(&bob_tok),
        Some(json!({ "name": "v1.0", "start_date": "2026-06-01", "effective_date": "2026-06-30" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ver_id = ver_ok["id"].as_i64().unwrap();

    let (st, cat_ok) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{root_id}/categories"),
        Some(&bob_tok),
        Some(json!({ "name": "Backend", "assigned_to_id": bob_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cat_id = cat_ok["id"].as_i64().unwrap();

    let (st, ov) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{root_id}/supervisor-overrides"),
        Some(&bob_tok),
        Some(json!({ "user_id": alice_id, "supervisor_user_id": bob_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ov["supervisor_user_id"], bob_id);

    // Cross-org isolation: org2 admin cannot access org1 project
    assert_eq!(
        send_json(&app, Method::GET, &format!("/api/v1/projects/{root_id}"), Some(&org2.admin_token), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // Update & delete membership, version, category
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/projects/{root_id}/memberships/{m_alice_id}"),
            Some(&bob_tok),
            Some(json!({ "role_ids": [org.role_member_id] })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/projects/{root_id}/versions/{ver_id}"),
            Some(&bob_tok),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/projects/{root_id}/categories/{cat_id}"),
            Some(&bob_tok),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    cleanup_ctx(&ctx, &[org.org_id, org2.org_id]).await;
}

#[tokio::test]
async fn t_m12_work_packages_relations_custom_fields_journals_attachments_watchers() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_isolated_org(&ctx, &app).await;
    let (member_id, member_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "dev1", "en").await;
    let (reader_id, reader_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "viewer1", "en").await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "wp-proj", "name": "WP Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/memberships"),
        Some(&org.admin_token),
        Some(json!({ "user_id": member_id, "role_ids": [org.role_member_id] })),
    )
    .await;
    send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/memberships"),
        Some(&org.admin_token),
        Some(json!({ "user_id": reader_id, "role_ids": [org.role_reader_id] })),
    )
    .await;

    // Create project/type scoped Custom Fields (required string w/ regexp + list w/ options + admin_only)
    let (st, cf_code) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&org.admin_token),
        Some(json!({
            "name": "Ref Code",
            "field_key": "ref_code",
            "field_format": "string",
            "is_required": true,
            "is_for_all": false,
            "project_ids": [pid],
            "type_ids": [org.type_id],
            "settings": { "min_length": 3, "max_length": 12, "regexp": "^[A-Z]+-[0-9]+$" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "cf_code: {cf_code}");
    assert_eq!(cf_code["project_ids"], json!([pid]));
    assert_eq!(cf_code["type_ids"], json!([org.type_id]));

    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&org.admin_token),
        Some(json!({
            "name": "Severity",
            "field_key": "severity",
            "field_format": "list",
            "is_for_all": true,
            "options": [{ "value": "low" }, { "value": "high" }]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Custom field validation failures (missing required, bad regexp, bad list option)
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&member_tok),
            Some(json!({ "project_id": pid, "subject": "Missing CF" })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&member_tok),
            Some(json!({
                "project_id": pid,
                "subject": "Bad dates",
                "start_date": "2026-07-10",
                "due_date": "2026-07-01",
                "custom_data": { "ref_code": "OK-1" }
            })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Create 3 WPs (wp1 parent, wp2 child, wp3 sibling)
    let (st, wp1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/work-packages"),
        Some(&member_tok),
        Some(json!({
            "subject": "Parent WP",
            "assigned_to_id": member_id,
            "custom_data": { "ref_code": "PRJ-1", "severity": "high" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "wp1: {wp1}");
    let wp1_id = wp1["id"].as_i64().unwrap();

    let (st, wp2) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": pid,
            "parent_id": wp1_id,
            "subject": "Child WP",
            "custom_data": { "ref_code": "PRJ-2", "severity": "low" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp2_id = wp2["id"].as_i64().unwrap();
    assert_eq!(wp2["hierarchy_path"], format!("{wp1_id}.{wp2_id}"));

    let (st, wp3) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": pid,
            "subject": "Sibling WP",
            "custom_data": { "ref_code": "PRJ-3" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp3_id = wp3["id"].as_i64().unwrap();

    // Optimistic lock_version conflict -> 409
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp1_id}"),
        Some(&member_tok),
        Some(json!({ "lock_version": 999, "subject": "Stale" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Denied workflow transition (Reader cannot edit; Member cannot transition Closed -> New)
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp1_id}"),
            Some(&member_tok),
            Some(json!({ "status_id": org.status_in_progress_id })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp1_id}"),
            Some(&member_tok),
            Some(json!({ "status_id": org.status_new_id })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // 8 Relations: valid + self + duplicate + inverse + DAG cycle + ancestor/descendant precedes
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp2_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp2_id, "relation_type": "blocks" })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp1_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp2_id, "relation_type": "precedes" })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (st, rel1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp2_id}/relations"),
        Some(&member_tok),
        Some(json!({ "to_id": wp3_id, "relation_type": "precedes", "lag": 2 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "rel1: {rel1}");
    let rel1_id = rel1["id"].as_i64().unwrap();

    // Duplicate -> 409; Inverse follows -> 409; Cycle blocks wp3 -> wp2 -> 422
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp2_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp3_id, "relation_type": "precedes" })),
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp3_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp2_id, "relation_type": "follows" })),
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp3_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp2_id, "relation_type": "blocks" })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Symmetric relates + other types
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp1_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp3_id, "relation_type": "relates" })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp3_id}/relations"),
            Some(&member_tok),
            Some(json!({ "to_id": wp1_id, "relation_type": "relates" })),
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/work-packages/{wp2_id}/relations/{rel1_id}"),
            Some(&member_tok),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    // Journals + Internal Comments RBAC visibility
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp1_id}/journals"),
            Some(&member_tok),
            Some(json!({ "notes": "Public note", "is_internal": false })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp1_id}/journals"),
            Some(&member_tok),
            Some(json!({ "notes": "Secret internal comment", "is_internal": true })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp1_id}/journals"),
            Some(&reader_tok),
            Some(json!({ "notes": "Forbidden", "is_internal": true })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    let (_, reader_journals) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp1_id}/journals"),
        Some(&reader_tok),
        None,
    )
    .await;
    assert!(
        !reader_journals
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["is_internal"] == true),
        "Reader must NOT see internal comments"
    );

    let (_, member_journals) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp1_id}/journals"),
        Some(&member_tok),
        None,
    )
    .await;
    assert!(
        member_journals
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["is_internal"] == true && j["notes"] == "Secret internal comment"),
        "Member with ViewInternalComments must see internal comments"
    );

    // Multipart Attachment upload + SHA-256 + download + delete
    let file_bytes = b"OpenHelm clean-room attachment payload bytes 12345";
    let expected_sha = hex::encode(Sha256::digest(file_bytes));
    let boundary = "OPENHELMBOUNDARY123";
    let mut mp_body = Vec::new();
    mp_body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"spec.txt\"\r\nContent-Type: text/plain\r\n\r\n").as_bytes(),
    );
    mp_body.extend_from_slice(file_bytes);
    mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let up_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/work-packages/{wp1_id}/attachments"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(mp_body))
        .unwrap();
    let up_resp = app.clone().oneshot(up_req).await.unwrap();
    assert_eq!(up_resp.status(), StatusCode::CREATED);
    let up_val: Value =
        serde_json::from_slice(&up_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(up_val["sha256"], expected_sha);
    assert_eq!(up_val["filesize"], file_bytes.len() as i64);
    let att_id = up_val["id"].as_i64().unwrap();

    let dl_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/attachments/{att_id}/download"))
        .header(header::AUTHORIZATION, format!("Bearer {reader_tok}"))
        .body(Body::empty())
        .unwrap();
    let dl_resp = app.clone().oneshot(dl_req).await.unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let dl_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&dl_bytes[..], file_bytes);

    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/work-packages/{wp1_id}/attachments/{att_id}"),
            Some(&org.admin_token),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    // Watchers
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp1_id}/watchers"),
            Some(&member_tok),
            Some(json!({ "user_id": reader_id })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (st, watchers) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp1_id}/watchers"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(watchers.as_array().unwrap().len(), 1);
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/work-packages/{wp1_id}/watchers/{reader_id}"),
            Some(&member_tok),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    // Delete parent promotes child without stale hierarchy_path
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/work-packages/{wp1_id}"),
            Some(&org.admin_token),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (st, wp2_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp2_id}"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wp2_after["hierarchy_path"], wp2_id.to_string());
    assert!(wp2_after["parent_id"].is_null());

    // Disabled work_package_tracking module -> 403
    send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{pid}/modules"),
        Some(&org.admin_token),
        Some(json!({ "enabled_modules": ["wiki"] })),
    )
    .await;
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&member_tok),
            Some(json!({ "project_id": pid, "subject": "Blocked", "custom_data": { "ref_code": "PRJ-9" } })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    cleanup_ctx(&ctx, &[org.org_id]).await;
}

#[tokio::test]
async fn t_m12_saved_queries_hierarchy_sums_cursor_and_baseline() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_isolated_org(&ctx, &app).await;
    let (member_id, member_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "qdev", "en").await;
    let (other_id, other_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "qother", "en").await;

    let (_, p_parent) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "q-parent", "name": "Query Parent" })),
    )
    .await;
    let ppid = p_parent["id"].as_i64().unwrap();
    let (_, p_sub) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "q-sub", "name": "Query Sub", "parent_id": ppid })),
    )
    .await;
    let spid = p_sub["id"].as_i64().unwrap();

    for uid in [member_id, other_id] {
        for pid in [ppid, spid] {
            send_json(
                &app,
                Method::POST,
                &format!("/api/v1/projects/{pid}/memberships"),
                Some(&org.admin_token),
                Some(json!({ "user_id": uid, "role_ids": [org.role_member_id] })),
            )
            .await;
        }
    }

    let (_, cf_tag) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&org.admin_token),
        Some(json!({
            "name": "Team Tag",
            "field_key": "team_tag",
            "field_format": "string",
            "is_for_all": true,
            "is_filter": true
        })),
    )
    .await;
    let cf_tag_id = cf_tag["id"].as_i64().unwrap();

    // Create parent WP and 10 child WPs (testing numeric ltree sorting 1.2 < 1.10), plus 1 excluded_from_totals WP in subproject
    let (_, wp_root) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": ppid,
            "subject": "Root Epic",
            "assigned_to_id": member_id,
            "estimated_hours": 10.0,
            "story_points": 5,
            "custom_data": { "team_tag": "alpha" }
        })),
    )
    .await;
    let wp_root_id = wp_root["id"].as_i64().unwrap();

    let mut child_ids = Vec::new();
    for idx in 1..=10 {
        let (_, c) = send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&member_tok),
            Some(json!({
                "project_id": ppid,
                "parent_id": wp_root_id,
                "subject": format!("Child Task {idx}"),
                "assigned_to_id": member_id,
                "estimated_hours": 2.0,
                "story_points": 1,
                "custom_data": { "team_tag": if idx <= 5 { "alpha" } else { "beta" } }
            })),
        )
        .await;
        child_ids.push(c["id"].as_i64().unwrap());
    }

    // Create a WP in subproject with excluded_from_totals status
    let (_, wp_excl) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": spid,
            "status_id": org.status_excluded_id,
            "subject": "Excluded Subproject Task",
            "estimated_hours": 999.0,
            "story_points": 99
        })),
    )
    .await;
    let wp_excl_id = wp_excl["id"].as_i64().unwrap();

    // Record baseline timestamp T1 BEFORE mutating wp_root
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let t1 = Utc::now();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp_root_id}"),
            Some(&member_tok),
            Some(json!({
                "subject": "Root Epic Renamed",
                "status_id": org.status_in_progress_id,
                "estimated_hours": 25.0,
                "custom_data": { "team_tag": "omega" }
            })),
        )
        .await
        .0,
        StatusCode::OK
    );

    // 1. Saved Queries private vs public
    let (st, priv_q) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&member_tok),
        Some(json!({ "project_id": ppid, "name": "My Private Alpha", "is_public": false, "starred": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let priv_q_id = priv_q["id"].as_i64().unwrap();
    assert_eq!(
        send_json(&app, Method::GET, &format!("/api/v1/queries/{priv_q_id}"), Some(&other_tok), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );

    // 2. Numeric ltree hierarchy order (`1.2` before `1.10`) + sums (excluding excluded_from_totals)
    let (st, hier_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages?project_id={ppid}&include_subprojects=true&show_hierarchies=true&show_sums=true&group_by=status_id&limit=50"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "hier_res: {hier_res}");
    let items = hier_res["items"].as_array().unwrap();
    assert_eq!(items.len(), 12);
    // Verify root comes first, then children in strict ascending numeric order
    assert_eq!(items[0]["id"], wp_root_id);
    for (idx, cid) in child_ids.iter().enumerate() {
        assert_eq!(items[idx + 1]["id"], *cid);
    }
    assert_eq!(items[11]["id"], wp_excl_id);

    // Sums must exclude wp_excl (999.0 hours, 99 points): 25.0 + 10*2.0 = 45.0 hours, 5 + 10*1 = 15 points
    let est_sum = hier_res["sums"]["estimated_hours"].as_f64().unwrap();
    assert!((est_sum - 45.0).abs() < 0.01, "expected 45.0, got {est_sum}");
    assert_eq!(hier_res["sums"]["story_points"], 15);
    assert!(!hier_res["group_sums"].as_array().unwrap().is_empty());

    // 3. Multi-condition filters: status=o, assigned_to_id=me, custom_field_<id>=alpha
    let filter_json = serde_json::json!([
        { "field": "status", "operator": "o", "values": [] },
        { "field": "assigned_to_id", "operator": "=", "values": ["me"] },
        { "field": format!("custom_field_{cf_tag_id}"), "operator": "=", "values": ["alpha"] }
    ]);
    let encoded_filters = filter_json.to_string().replace('"', "%22").replace(' ', "%20");
    let (st, f_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages?project_id={ppid}&filters={encoded_filters}"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "f_res: {f_res}");
    assert_eq!(f_res["items"].as_array().unwrap().len(), 5);

    // 4. Keyset cursor pagination (limit=4 across 12 items -> 3 pages, zero duplicates)
    let mut seen_ids = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let url = match &cursor {
            Some(c) => format!("/api/v1/work-packages?project_id={ppid}&include_subprojects=true&sort_by=id:asc&limit=4&cursor={c}"),
            None => format!("/api/v1/work-packages?project_id={ppid}&include_subprojects=true&sort_by=id:asc&limit=4"),
        };
        let (st, page) = send_json(&app, Method::GET, &url, Some(&member_tok), None).await;
        assert_eq!(st, StatusCode::OK);
        for item in page["items"].as_array().unwrap() {
            seen_ids.push(item["id"].as_i64().unwrap());
        }
        if page["has_more"] == true {
            cursor = Some(page["next_cursor"].as_str().unwrap().to_string());
        } else {
            break;
        }
    }
    assert_eq!(seen_ids.len(), 12);
    let mut dedup = seen_ids.clone();
    dedup.sort_unstable();
    dedup.dedup();
    assert_eq!(dedup.len(), 12);

    // 5. Baseline historical snapshot at T1 (must show original subject, status_new_id, estimated_hours=10.0, team_tag="alpha")
    let t1_iso = t1.to_rfc3339().replace('+', "%2B");
    let (st, base_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages?project_id={ppid}&timestamps={t1_iso}"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "base_res: {base_res}");
    let root_snaps = &base_res["baselines_by_wp"][wp_root_id.to_string()];
    assert_eq!(root_snaps[0]["existed"], true);
    assert_eq!(root_snaps[0]["subject"], "Root Epic");
    assert_eq!(root_snaps[0]["status_id"], org.status_new_id);
    assert_eq!(root_snaps[0]["estimated_hours"], 10.0);
    assert_eq!(root_snaps[0]["custom_data"]["team_tag"], "alpha");

    cleanup_ctx(&ctx, &[org.org_id]).await;
}

#[tokio::test]
async fn t_m12_status_gate_multistep_delegation_reject_ws_and_dashboards() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_isolated_org(&ctx, &app).await;

    let (submitter_id, submitter_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "sub1", "en").await;
    let (org_sup_id, org_sup_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "orgsup", "en").await;
    let (proj_sup_id, proj_sup_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "projsup", "en").await;
    let (step2_sup_id, _step2_sup_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "vp_mgr", "en").await;
    let (delegate_id, delegate_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "acting_vp", "zh-HK").await;
    let (expired_del_id, expired_del_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "expired_vp", "en").await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "gate-proj", "name": "Gate Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    for uid in [
        submitter_id,
        org_sup_id,
        proj_sup_id,
        step2_sup_id,
        delegate_id,
        expired_del_id,
    ] {
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{pid}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": uid, "role_ids": [org.role_member_id] })),
        )
        .await;
    }

    // Org supervisors: submitter -> org_sup; step2_assignee -> step2_sup
    // Project override: submitter -> proj_sup (MUST take precedence over org_sup!)
    send_json(
        &app,
        Method::PUT,
        "/api/v1/admin/org-memberships",
        Some(&org.admin_token),
        Some(json!({
            "items": [
                { "user_id": submitter_id, "supervisor_user_id": org_sup_id },
                { "user_id": proj_sup_id, "supervisor_user_id": step2_sup_id }
            ]
        })),
    )
    .await;
    send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{pid}/supervisor-overrides"),
        Some(&org.admin_token),
        Some(json!({ "user_id": submitter_id, "supervisor_user_id": proj_sup_id })),
    )
    .await;

    // Active delegation: step2_sup -> delegate_id; Expired delegation: step2_sup -> expired_del_id
    let now = Utc::now();
    send_json(
        &app,
        Method::POST,
        "/api/v1/admin/approval-delegations",
        Some(&org.admin_token),
        Some(json!({
            "delegator_id": step2_sup_id,
            "delegate_id": delegate_id,
            "project_id": pid,
            "valid_from": (now - Duration::hours(1)).to_rfc3339(),
            "valid_until": (now + Duration::hours(4)).to_rfc3339(),
            "reason": "Annual leave"
        })),
    )
    .await;
    send_json(
        &app,
        Method::POST,
        "/api/v1/admin/approval-delegations",
        Some(&org.admin_token),
        Some(json!({
            "delegator_id": step2_sup_id,
            "delegate_id": expired_del_id,
            "project_id": pid,
            "valid_from": (now - Duration::days(10)).to_rfc3339(),
            "valid_until": (now - Duration::days(1)).to_rfc3339(),
            "reason": "Old leave"
        })),
    )
    .await;

    // Create 2-step gate: In progress -> Closed (reject -> New), require_comment_on_approve = true
    let (st, gate_res) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflow-approval-gates",
        Some(&org.admin_token),
        Some(json!({
            "type_id": org.type_id,
            "from_status_id": org.status_in_progress_id,
            "to_status_id": org.status_closed_id,
            "reject_to_status_id": org.status_new_id,
            "name": "Dual Signoff Gate",
            "enabled": true,
            "require_comment_on_approve": true,
            "steps": [
                { "step_order": 1, "approver_type": "submitter_supervisor", "name": "Direct Manager" },
                { "step_order": 2, "approver_type": "assignee_supervisor", "name": "VP Signoff" }
            ]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "gate_res: {gate_res}");

    // Spawn ephemeral TCP listener for live WebSocket notification test!
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_app = app.clone();
    let srv_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, srv_app).await;
    });

    // Reject unauthenticated WS upgrade
    let bad_ws = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{}/api/v1/ws/notifications?token=invalid_jwt",
        addr.port()
    ))
    .await;
    assert!(bad_ws.is_err());

    // Connect proj_sup via ?token= and delegate via Authorization: Bearer header
    let (mut ws_proj_sup, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{}/api/v1/ws/notifications?token={proj_sup_tok}",
        addr.port()
    ))
    .await
    .expect("proj_sup WS connect");

    let mut del_ws_req = format!("ws://127.0.0.1:{}/api/v1/ws/notifications", addr.port())
        .into_client_request()
        .unwrap();
    del_ws_req.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {delegate_tok}").parse().unwrap(),
    );
    let (mut ws_delegate, _) = tokio_tungstenite::connect_async(del_ws_req)
        .await
        .expect("delegate WS connect");

    // Create WP in In progress, assigned to proj_sup (whose org supervisor is step2_sup)
    let (_, wp) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&submitter_tok),
        Some(json!({
            "project_id": pid,
            "status_id": org.status_in_progress_id,
            "assigned_to_id": proj_sup_id,
            "subject": "Gate Controlled Release"
        })),
    )
    .await;
    let wp_id = wp["id"].as_i64().unwrap();

    // Illegal bypass with initiate_approval = false -> 403 APPROVAL_GATE_LOCKED
    let (st, err_bypass) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&submitter_tok),
        Some(json!({ "status_id": org.status_closed_id, "initiate_approval": false })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err_bypass["code"], "APPROVAL_GATE_LOCKED");

    // Initiate gate via PATCH status_id = Closed -> keeps status_id locked at In progress!
    let (st, mut_res) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&submitter_tok),
        Some(json!({ "status_id": org.status_closed_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "gate init: {mut_res}");
    assert_eq!(mut_res["status_id"], org.status_in_progress_id);
    assert_eq!(mut_res["approval_locked_initiated"], true);
    assert_eq!(mut_res["pending_approval"]["status"], "pending");
    assert_eq!(mut_res["pending_approval"]["current_step_order"], 1);
    assert_eq!(
        mut_res["pending_approval"]["decisions"][0]["expected_approver_id"],
        proj_sup_id
    );

    // Subsequent PATCH attempting status jump while pending -> 403 APPROVAL_GATE_LOCKED
    let (st, err_locked) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&submitter_tok),
        Some(json!({ "status_id": org.status_closed_id })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err_locked["code"], "APPROVAL_GATE_LOCKED");

    // Receive live WS notifications on proj_sup socket (assigned on creation, then approval_requested on gate init)
    let mut saw_approval_req = false;
    for _ in 0..3 {
        let ws_frame = tokio::time::timeout(std::time::Duration::from_secs(3), ws_proj_sup.next())
            .await
            .expect("WS timeout")
            .expect("WS stream item")
            .expect("WS message");
        if let WsMessage::Text(txt) = ws_frame {
            let notif_json: Value = serde_json::from_str(&txt).unwrap();
            if notif_json["reason"] == "approval_requested" && notif_json["resource_id"] == wp_id {
                saw_approval_req = true;
                break;
            }
        }
    }
    assert!(saw_approval_req, "proj_sup must receive approval_requested over WebSocket");

    // Org sup (overridden by project override) cannot approve step 1 (403); proj_sup CAN
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
            Some(&org_sup_tok),
            Some(json!({ "reason": "Not my override" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // Empty comment rejected because require_comment_on_approve = true
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
            Some(&proj_sup_tok),
            Some(json!({ "reason": "   " })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Step 1 pending approvals check + approve
    let (st, p1_list) = send_json(
        &app,
        Method::GET,
        "/api/v1/approvals/pending",
        Some(&proj_sup_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(p1_list.as_array().unwrap().len(), 1);

    let (st, step1_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
        Some(&proj_sup_tok),
        Some(json!({ "reason": "Step 1 OK" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "step1_res: {step1_res}");
    assert_eq!(step1_res["new_wp_status_id"], org.status_in_progress_id);
    assert_eq!(step1_res["approval"]["current_step_order"], 2);

    // Step 2: delegate receives live WS notification and sees pending approval with delegated_for_user_id
    let ws_frame2 = tokio::time::timeout(std::time::Duration::from_secs(3), ws_delegate.next())
        .await
        .expect("WS timeout step2")
        .expect("WS stream item")
        .expect("WS message");
    let WsMessage::Text(txt2) = ws_frame2 else {
        panic!("Expected text WS message");
    };
    let notif2: Value = serde_json::from_str(&txt2).unwrap();
    assert_eq!(notif2["reason"], "approval_requested");

    let (_, del_pending) = send_json(
        &app,
        Method::GET,
        "/api/v1/approvals/pending",
        Some(&delegate_tok),
        None,
    )
    .await;
    assert_eq!(del_pending.as_array().unwrap().len(), 1);
    assert_eq!(del_pending[0]["delegated_for_user_id"], step2_sup_id);

    // Expired delegate MUST be rejected 403
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
            Some(&expired_del_tok),
            Some(json!({ "reason": "Expired attempt" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Active delegate approves step 2 in zh-HK -> unlocks Closed + records "由 ... 代 ... 批核"
    let (st, step2_res) = send_json_with_lang(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
        &delegate_tok,
        "zh-HK",
        Some(json!({ "reason": "同意放行" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "step2_res: {step2_res}");
    assert_eq!(step2_res["new_wp_status_id"], org.status_closed_id);
    assert_eq!(step2_res["approval"]["status"], "approved");
    let del_note = step2_res["approval"]["decisions"][1]["delegation_note"]
        .as_str()
        .unwrap();
    assert!(del_note.contains("由") && del_note.contains("代") && del_note.contains("批核"));

    let (_, wp_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&submitter_tok),
        None,
    )
    .await;
    assert_eq!(wp_after["status_id"], org.status_closed_id);

    // Rejection flow on a second WP: empty reason -> 422; valid reason -> reject_to_status_id (New)
    let (_, wp_rej) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&submitter_tok),
        Some(json!({
            "project_id": pid,
            "status_id": org.status_in_progress_id,
            "subject": "Will Reject"
        })),
    )
    .await;
    let wp_rej_id = wp_rej["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_rej_id}/approvals/request"),
        Some(&submitter_tok),
        Some(json!({ "target_status_id": org.status_closed_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, err_rej) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_rej_id}/approvals/reject"),
        Some(&proj_sup_tok),
        Some(json!({ "reason": "   " })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err_rej["code"], "APPROVAL_REASON_REQUIRED");

    let (st, rej_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_rej_id}/approvals/reject"),
        Some(&proj_sup_tok),
        Some(json!({ "reason": "Missing QA evidence" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rej_res["new_wp_status_id"], org.status_new_id);
    assert_eq!(rej_res["approval"]["status"], "rejected");

    // Delegated rejection wording in both zh-HK and en across decision, journal.cause, and notification.payload
    for (lang, reason_txt, expected_del_note) in [
        ("zh-HK", "資料不足", "由 acting_vp User 代 vp_mgr User 退回"),
        ("en", "Missing security review", "Rejected by acting_vp User on behalf of vp_mgr User"),
    ] {
        let (_, wp_del_rej) = send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&submitter_tok),
            Some(json!({
                "project_id": pid,
                "status_id": org.status_in_progress_id,
                "assigned_to_id": proj_sup_id,
                "subject": format!("Delegated Reject {lang}")
            })),
        )
        .await;
        let wp_del_rej_id = wp_del_rej["id"].as_i64().unwrap();

        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_del_rej_id}/approvals/request"),
            Some(&submitter_tok),
            Some(json!({ "target_status_id": org.status_closed_id })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        let (st, s1) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_del_rej_id}/approvals/approve"),
            Some(&proj_sup_tok),
            Some(json!({ "reason": "Step 1 OK" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "step 1 before delegated reject ({lang}): {s1}");

        let (st, del_rej_res) = send_json_with_lang(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_del_rej_id}/approvals/reject"),
            &delegate_tok,
            lang,
            Some(json!({ "reason": reason_txt })),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "delegated reject ({lang}): {del_rej_res}");
        assert_eq!(del_rej_res["new_wp_status_id"], org.status_new_id);
        assert_eq!(del_rej_res["approval"]["status"], "rejected");

        let decision_del_note = del_rej_res["approval"]["decisions"][1]["delegation_note"]
            .as_str()
            .expect("delegation_note on rejected decision");
        assert_eq!(decision_del_note, expected_del_note);
        assert!(
            !decision_del_note.contains("Approved by") && !decision_del_note.contains("批核"),
            "rejected decision.delegation_note must not contain approval wording: {decision_del_note}"
        );

        let rej_journal_id = del_rej_res["journal_id"].as_i64().unwrap();
        let (st, journals_val) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages/{wp_del_rej_id}/journals"),
            Some(&submitter_tok),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let rej_journal = journals_val
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["id"].as_i64() == Some(rej_journal_id))
            .expect("rejection journal entry");
        assert_eq!(rej_journal["cause"]["type"], "approval_rejected");
        let j_del_note = rej_journal["cause"]["delegation_note"]
            .as_str()
            .expect("journal.cause.delegation_note");
        assert_eq!(j_del_note, expected_del_note);
        assert!(!j_del_note.contains("Approved by") && !j_del_note.contains("批核"));
        let j_notes = rej_journal["notes"].as_str().unwrap();
        assert!(j_notes.contains(expected_del_note));
        assert!(!j_notes.contains("Approved by") && !j_notes.contains("批核"));

        let (st, sub_notifs) = send_json(
            &app,
            Method::GET,
            "/api/v1/notifications?limit=50",
            Some(&submitter_tok),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let rej_notif = sub_notifs["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| {
                n["journal_id"].as_i64() == Some(rej_journal_id)
                    && n["reason"] == "approval_rejected"
            })
            .expect("approval_rejected notification for requester");
        let n_del_note = rej_notif["payload"]["delegation_note"]
            .as_str()
            .expect("notification.payload.delegation_note");
        assert_eq!(n_del_note, expected_del_note);
        assert!(!n_del_note.contains("Approved by") && !n_del_note.contains("批核"));
    }

    // Notifications read & read-all
    let (st, notif_list) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&proj_sup_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let first_nid = notif_list["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/notifications/{first_nid}/read"),
            Some(&proj_sup_tok),
            None,
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/notifications/read-all",
            Some(&proj_sup_tok),
            None,
        )
        .await
        .0,
        StatusCode::OK
    );

    // Minimal Dashboards (My Page & Project Overview)
    let (st, my_page) = send_json(
        &app,
        Method::GET,
        "/api/v1/dashboards/my-page",
        Some(&delegate_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let widgets_str = my_page["widgets"].to_string();
    assert!(widgets_str.contains("pending_my_approval"));
    assert!(widgets_str.contains("my_work_packages"));

    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            "/api/v1/dashboards/my-page",
            Some(&delegate_tok),
            Some(json!({ "name": "Custom My Page", "widgets": [{ "id": "pending_my_approval" }] })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::GET,
            &format!("/api/v1/projects/{pid}/overview"),
            Some(&submitter_tok),
            None,
        )
        .await
        .0,
        StatusCode::OK
    );

    srv_handle.abort();
    cleanup_ctx(&ctx, &[org.org_id]).await;
}

#[tokio::test]
async fn t_m12_remediation_null_clear_global_query_rbac_and_upload_cleanup() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_isolated_org(&ctx, &app).await;
    let (member_id, member_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "rem_mem", "en")
            .await;
    let (reader_id, reader_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "rem_read", "en")
            .await;

    // 1. Project hierarchy: root -> child -> grandchild, then PATCH child parent_id: null -> ltree root
    let (st, root_p) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "rem-root", "name": "Rem Root", "public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let root_id = root_p["id"].as_i64().unwrap();

    let (st, child_p) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({
            "identifier": "rem-child",
            "name": "Rem Child",
            "parent_id": root_id,
            "public": false
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let child_id = child_p["id"].as_i64().unwrap();
    assert_eq!(child_p["path"], format!("{root_id}.{child_id}"));

    let (st, grand_p) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({
            "identifier": "rem-grand",
            "name": "Rem Grand",
            "parent_id": child_id,
            "public": false
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let grand_id = grand_p["id"].as_i64().unwrap();
    assert_eq!(grand_p["path"], format!("{root_id}.{child_id}.{grand_id}"));

    let (st, unparented_child) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/projects/{child_id}"),
        Some(&org.admin_token),
        Some(json!({ "parent_id": null })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "unparent project: {unparented_child}");
    assert!(unparented_child["parent_id"].is_null());
    assert_eq!(unparented_child["path"], format!("{child_id}"));

    let (st, grand_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{grand_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(grand_after["path"], format!("{child_id}.{grand_id}"));

    // Add member & reader to child_id project
    for (uid, rid) in [(member_id, org.role_member_id), (reader_id, org.role_reader_id)] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{child_id}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": uid, "role_ids": [rid] })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // 2. Work package PATCH explicit null clearing assigned_to_id and due_date (leaving subject intact)
    let (st, wp_created) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": child_id,
            "subject": "Nullable WP",
            "assigned_to_id": member_id,
            "start_date": "2026-01-10",
            "due_date": "2026-01-20"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "create wp: {wp_created}");
    let wp_id = wp_created["id"].as_i64().unwrap();
    assert_eq!(wp_created["assigned_to_id"], member_id);
    assert_eq!(wp_created["due_date"], "2026-01-20");

    let (st, wp_cleared) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&member_tok),
        Some(json!({ "assigned_to_id": null, "due_date": null })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "clear wp fields: {wp_cleared}");
    assert!(wp_cleared["assigned_to_id"].is_null());
    assert!(wp_cleared["due_date"].is_null());
    assert_eq!(wp_cleared["subject"], "Nullable WP");
    assert_eq!(wp_cleared["start_date"], "2026-01-10");

    // 3. Global public saved query RBAC: non-admin/reader blocked from creating or PATCHing Admin's global public query
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/queries",
            Some(&reader_tok),
            Some(json!({ "name": "Reader Global Public", "is_public": true })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    let (st, admin_gq) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&org.admin_token),
        Some(json!({ "name": "Admin Global Public", "is_public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let admin_gq_id = admin_gq["id"].as_i64().unwrap();

    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/queries/{admin_gq_id}"),
            Some(&reader_tok),
            Some(json!({ "name": "Tampered By Reader" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/queries/{admin_gq_id}"),
            Some(&member_tok),
            Some(json!({ "name": "Tampered By Member" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Non-admin creating private global query cannot elevate it to public via PATCH
    let (st, priv_gq) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&reader_tok),
        Some(json!({ "name": "Reader Private Global", "is_public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let priv_gq_id = priv_gq["id"].as_i64().unwrap();
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/queries/{priv_gq_id}"),
            Some(&reader_tok),
            Some(json!({ "is_public": true })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // 4. Multipart upload with preceding non-description field writes exactly 1 file (no orphan)
    let wp_files_dir = ctx.files_dir.join(format!("{}/wp/{wp_id}", org.org_id));
    let count_files = |dir: &PathBuf| -> usize {
        if !dir.exists() {
            return 0;
        }
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().is_file())
            .count()
    };
    assert_eq!(count_files(&wp_files_dir), 0);

    let boundary = "REMBOUNDARY999";
    let mut mp_body = Vec::new();
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"extra_meta\"\r\n\r\norphan-check\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"description\"\r\n\r\nReal note\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"clean.txt\"\r\nContent-Type: text/plain\r\n\r\nhello clean\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );

    let up_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/work-packages/{wp_id}/attachments"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(mp_body))
        .unwrap();
    let up_resp = app.clone().oneshot(up_req).await.unwrap();
    assert_eq!(up_resp.status(), StatusCode::CREATED);
    let up_val: Value =
        serde_json::from_slice(&up_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(up_val["filename"], "clean.txt");
    assert_eq!(up_val["description"], "Real note");
    assert_eq!(count_files(&wp_files_dir), 1, "must leak zero orphan files");

    // Duplicate 'file' parts must reject 422 and leave no orphan on disk
    let mut dup_body = Vec::new();
    dup_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"first.txt\"\r\nContent-Type: text/plain\r\n\r\nfirst\r\n"
        )
        .as_bytes(),
    );
    dup_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"second.txt\"\r\nContent-Type: text/plain\r\n\r\nsecond\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );
    let dup_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/work-packages/{wp_id}/attachments"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(dup_body))
        .unwrap();
    let dup_resp = app.clone().oneshot(dup_req).await.unwrap();
    assert_eq!(dup_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(count_files(&wp_files_dir), 1, "duplicate file part must not leak");

    // 5. Readonly status blocks attribute edits even when changing status in same PATCH
    let (st, ro_status) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&org.admin_token),
        Some(json!({ "name": "LockedRO", "is_readonly": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ro_status_id = ro_status["id"].as_i64().unwrap();
    for (old_s, new_s) in [
        (org.status_new_id, ro_status_id),
        (ro_status_id, org.status_in_progress_id),
    ] {
        assert_eq!(
            send_json(
                &app,
                Method::POST,
                "/api/v1/admin/workflows",
                Some(&org.admin_token),
                Some(json!({
                    "type_id": org.type_id,
                    "role_id": org.role_member_id,
                    "old_status_id": old_s,
                    "new_status_id": new_s
                })),
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp_id}"),
            Some(&member_tok),
            Some(json!({ "status_id": ro_status_id })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp_id}"),
            Some(&member_tok),
            Some(json!({ "status_id": org.status_in_progress_id, "subject": "Sneaky Edit" })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // 6. Custom field '=' with empty values returns 0 rows
    let (st, cf) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&org.admin_token),
        Some(json!({ "name": "Tag", "field_format": "string", "is_for_all": true, "is_filter": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cf_id = cf["id"].as_i64().unwrap();
    let filter_str = serde_json::to_string(&json!([{
        "field": format!("custom_field_{cf_id}"),
        "operator": "=",
        "values": []
    }]))
    .unwrap();
    let encoded_filter = filter_str
        .replace('[', "%5B")
        .replace(']', "%5D")
        .replace('{', "%7B")
        .replace('}', "%7D")
        .replace('"', "%22")
        .replace(':', "%3A")
        .replace(',', "%2C");
    let (st, empty_cf_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages?project_id={child_id}&filters={encoded_filter}"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "empty cf res: {empty_cf_res}");
    assert_eq!(empty_cf_res["total"], 0);

    // 6b. Private project pending approval consistency: non-member supervisor cannot see or approve private project item
    let (sup_id, sup_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "rem_sup", "en")
            .await;
    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            "/api/v1/admin/org-memberships",
            Some(&org.admin_token),
            Some(json!({ "user_id": member_id, "supervisor_user_id": sup_id })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/admin/workflows",
            Some(&org.admin_token),
            Some(json!({
                "type_id": org.type_id,
                "role_id": org.role_member_id,
                "old_status_id": ro_status_id,
                "new_status_id": org.status_closed_id
            })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/admin/workflow-approval-gates",
            Some(&org.admin_token),
            Some(json!({
                "type_id": org.type_id,
                "from_status_id": ro_status_id,
                "to_status_id": org.status_closed_id,
                "reject_to_status_id": org.status_new_id,
                "name": "Priv Gate",
                "enabled": true,
                "steps": [{ "step_order": 1, "approver_type": "submitter_supervisor" }]
            })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_id}/approvals/request"),
            Some(&member_tok),
            Some(json!({ "target_status_id": org.status_closed_id })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (st, sup_pending) = send_json(
        &app,
        Method::GET,
        "/api/v1/approvals/pending",
        Some(&sup_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sup_pending.as_array().unwrap().len(), 0);
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
            Some(&sup_tok),
            Some(json!({ "reason": "Not a member" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // 7. Disabled work_package_tracking module blocks WP sub-resources & approvals
    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            &format!("/api/v1/projects/{child_id}/modules"),
            Some(&org.admin_token),
            Some(json!({ "enabled_modules": ["wiki"] })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages/{wp_id}/relations"),
            Some(&member_tok),
            None,
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages/{wp_id}/approvals"),
            Some(&member_tok),
            None,
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    cleanup_ctx(&ctx, &[org.org_id]).await;
}

#[tokio::test]
async fn t_m12_polish_queries_rbac_and_attachment_streaming_and_dir_prune() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_isolated_org(&ctx, &app).await;

    let (member_id, member_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "q_member", "en")
            .await;
    let (limited_id, limited_tok) =
        create_and_login_user(&app, &ctx.pool, org.org_id, &org.admin_token, "q_limited", "en")
            .await;
    let (_outsider_id, outsider_tok) = create_and_login_user(
        &app,
        &ctx.pool,
        org.org_id,
        &org.admin_token,
        "q_outsider",
        "en",
    )
    .await;

    // Role lacking ViewQueries
    let (st, no_q_role) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&org.admin_token),
        Some(json!({ "name": "No Queries Role", "permissions": ["view_project", "view_work_packages"] })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let no_q_role_id = no_q_role["id"].as_i64().unwrap();

    // 1. Private project, public project, and public project whose work_package_tracking gets disabled
    let (st, priv_proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "q-priv", "name": "Private Q Project", "public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let priv_pid = priv_proj["id"].as_i64().unwrap();

    let (st, pub_proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "q-pub", "name": "Public Q Project", "public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pub_pid = pub_proj["id"].as_i64().unwrap();

    let (st, dis_proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "q-dis", "name": "Disabled Module Q Project", "public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let dis_pid = dis_proj["id"].as_i64().unwrap();

    // Assign member (ViewQueries + AddAttachments) and limited_member (no ViewQueries) to priv_proj
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{priv_pid}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": member_id, "role_ids": [org.role_member_id] })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{priv_pid}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": limited_id, "role_ids": [no_q_role_id] })),
        )
        .await
        .0,
        StatusCode::CREATED
    );

    // Create public queries across priv_proj, pub_proj, dis_proj, and global
    let (st, q_priv) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&org.admin_token),
        Some(json!({ "project_id": priv_pid, "name": "Private Project Public Query", "is_public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let q_priv_id = q_priv["id"].as_i64().unwrap();

    let (st, q_pub) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&org.admin_token),
        Some(json!({ "project_id": pub_pid, "name": "Public Project Public Query", "is_public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let q_pub_id = q_pub["id"].as_i64().unwrap();

    let (st, q_dis) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&org.admin_token),
        Some(json!({ "project_id": dis_pid, "name": "Disabled Module Public Query", "is_public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let q_dis_id = q_dis["id"].as_i64().unwrap();

    let (st, q_glob) = send_json(
        &app,
        Method::POST,
        "/api/v1/queries",
        Some(&org.admin_token),
        Some(json!({ "name": "Global Public Query", "is_public": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let q_glob_id = q_glob["id"].as_i64().unwrap();

    // Disable work_package_tracking on dis_proj
    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            &format!("/api/v1/projects/{dis_pid}/modules"),
            Some(&org.admin_token),
            Some(json!({ "enabled_modules": ["wiki"] })),
        )
        .await
        .0,
        StatusCode::OK
    );

    // Project-scoped query on disabled module -> 403
    assert_eq!(
        send_json(
            &app,
            Method::GET,
            &format!("/api/v1/queries?project_id={dis_pid}"),
            Some(&org.admin_token),
            None,
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Unscoped GET /api/v1/queries visibility assertions
    let list_ids = |val: &Value| -> Vec<i64> {
        val.as_array()
            .unwrap()
            .iter()
            .map(|q| q["id"].as_i64().unwrap())
            .collect()
    };

    let (st, member_qs) =
        send_json(&app, Method::GET, "/api/v1/queries", Some(&member_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let member_ids = list_ids(&member_qs);
    assert!(member_ids.contains(&q_priv_id));
    assert!(member_ids.contains(&q_pub_id));
    assert!(member_ids.contains(&q_glob_id));
    assert!(!member_ids.contains(&q_dis_id));

    let (st, limited_qs) =
        send_json(&app, Method::GET, "/api/v1/queries", Some(&limited_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let limited_ids = list_ids(&limited_qs);
    assert!(!limited_ids.contains(&q_priv_id), "lacks ViewQueries on priv_proj");
    assert!(limited_ids.contains(&q_pub_id));
    assert!(limited_ids.contains(&q_glob_id));
    assert!(!limited_ids.contains(&q_dis_id));

    let (st, outsider_qs) =
        send_json(&app, Method::GET, "/api/v1/queries", Some(&outsider_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let outsider_ids = list_ids(&outsider_qs);
    assert!(!outsider_ids.contains(&q_priv_id), "non-member must not see priv_proj public query");
    assert!(outsider_ids.contains(&q_pub_id));
    assert!(outsider_ids.contains(&q_glob_id));
    assert!(!outsider_ids.contains(&q_dis_id));

    // 2. Attachment failed-upload directory pruning + ReaderStream download + delete pruning
    let (st, wp) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": priv_pid,
            "type_id": org.type_id,
            "subject": "Attachment Polish WP"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp_id = wp["id"].as_i64().unwrap();
    let wp_dir = ctx.files_dir.join(format!("{}/wp/{wp_id}", org.org_id));
    assert!(!wp_dir.exists());

    // Oversized upload (> 5 MiB max_attachment_bytes) leaves zero empty directories behind
    let boundary = "POLISHBOUNDARY";
    let too_big = vec![b'X'; (5 * 1024 * 1024) + 1024];
    let mut big_body = Vec::new();
    big_body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"huge.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    big_body.extend_from_slice(&too_big);
    big_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let big_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/work-packages/{wp_id}/attachments"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(big_body))
        .unwrap();
    let big_resp = app.clone().oneshot(big_req).await.unwrap();
    assert_eq!(big_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!wp_dir.exists(), "empty wp upload dir must be pruned on failed oversized upload");
    assert!(
        !ctx.files_dir.join(format!("{}", org.org_id)).exists(),
        "empty parent org upload dir must be pruned"
    );

    // Duplicate 'file' upload on empty WP also prunes empty directory
    let mut dup_body = Vec::new();
    dup_body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\naaa\r\n").as_bytes(),
    );
    dup_body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"b.txt\"\r\nContent-Type: text/plain\r\n\r\nbbb\r\n--{boundary}--\r\n").as_bytes(),
    );
    let dup_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/work-packages/{wp_id}/attachments"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(dup_body))
        .unwrap();
    let dup_resp = app.clone().oneshot(dup_req).await.unwrap();
    assert_eq!(dup_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!wp_dir.exists(), "empty wp upload dir must be pruned on duplicate file error");

    // Multi-chunk (>128 KiB) valid upload + ReaderStream download parity
    let payload: Vec<u8> = (0..(200 * 1024)).map(|i| (i % 251) as u8).collect();
    let expected_sha = hex::encode(Sha256::digest(&payload));
    let mut ok_body = Vec::new();
    ok_body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"stream-test.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    ok_body.extend_from_slice(&payload);
    ok_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let ok_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/work-packages/{wp_id}/attachments"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(ok_body))
        .unwrap();
    let ok_resp = app.clone().oneshot(ok_req).await.unwrap();
    assert_eq!(ok_resp.status(), StatusCode::CREATED);
    let att_val: Value =
        serde_json::from_slice(&ok_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let att_id = att_val["id"].as_i64().unwrap();
    assert_eq!(att_val["sha256"], expected_sha);

    let dl_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/attachments/{att_id}/download"))
        .header(header::AUTHORIZATION, format!("Bearer {member_tok}"))
        .body(Body::empty())
        .unwrap();
    let dl_resp = app.clone().oneshot(dl_req).await.unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let clen = dl_resp
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok());
    assert_eq!(clen, Some(payload.len()));
    let dl_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(dl_bytes.as_ref(), payload.as_slice());

    // Delete attachment prunes empty upload directory
    let (st, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/work-packages/{wp_id}/attachments/{att_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert!(!wp_dir.exists(), "delete_attachment must prune empty wp dir");

    cleanup_ctx(&ctx, &[org.org_id]).await;
}
