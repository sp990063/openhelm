use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use openhelm_auth::password::hash_password_argon2;
use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, CreateOrganization, CreateUser, DbConfig,
    OrganizationRepo, UserCredentialRepo, UserRepo,
};
use openhelm_server::build_router;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::path::PathBuf;
use tower::ServiceExt;
use uuid::Uuid;

fn test_db_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
    })
}

struct TestCtx {
    pool: PgPool,
    state: AppState,
    files_dir: PathBuf,
}

async fn setup_ctx() -> TestCtx {
    let db_url = test_db_url();
    let pool = create_pool(&DbConfig::from_url(db_url.clone()))
        .await
        .expect("connect PG17");
    run_migrations(&pool).await.expect("run migrations");
    ensure_admin_bootstrap(&pool)
        .await
        .expect("admin bootstrap");

    let files_dir =
        std::env::temp_dir().join(format!("openhelm-m32-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-m32-test".to_string(),
        jwt_ttl_secs: 3600,
        base_url: "http://localhost:8080".to_string(),
        default_org_id: 1,
        files_dir: files_dir.clone(),
        max_attachment_bytes: 5 * 1024 * 1024,
        ..Default::default()
    };
    let state = AppState::new(pool.clone(), cfg).expect("AppState");
    TestCtx {
        pool,
        state,
        files_dir,
    }
}

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(tok) = token {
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

async fn cleanup_org(pool: &PgPool, org_id: i64, files_dir: &PathBuf) {
    let _ = sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org_id)
        .execute(pool)
        .await;
    let _ = std::fs::remove_dir_all(files_dir);
}

async fn login_user(app: &axum::Router, org_slug: &str, login: &str, password: &str) -> String {
    let (st, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "org_slug": org_slug,
            "login": login,
            "password": password,
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "login {login} failed: {body}");
    body["access_token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn m3_2_boards_all_7_modes_rbac_workflow_and_status_gate() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_slug = format!("m32-boards-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_slug.clone(),
            name: "M3.2 Boards Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("TestPass123!".into()).await.unwrap();
    let admin = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "admin_b".into(),
            firstname: "Admin".into(),
            lastname: "Board".into(),
            mail: "admin_b@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, admin.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let member = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "member_b".into(),
            firstname: "Member".into(),
            lastname: "Board".into(),
            mail: "member_b@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, member.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let reader = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "reader_b".into(),
            firstname: "Reader".into(),
            lastname: "Board".into(),
            mail: "reader_b@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, reader.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    // Supervisor for status gate
    sqlx::query(
        "INSERT INTO org_memberships (org_id, user_id, supervisor_user_id) VALUES ($1, $2, $3)",
    )
    .bind(org.id)
    .bind(member.id)
    .bind(admin.id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    let admin_tok = login_user(&app, &org_slug, "admin_b", "TestPass123!").await;
    let member_tok = login_user(&app, &org_slug, "member_b", "TestPass123!").await;
    let reader_tok = login_user(&app, &org_slug, "reader_b", "TestPass123!").await;

    // Seed types, statuses, roles, workflows, approval gate, custom field, project + subproject
    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_new: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed, position) VALUES ($1, 'New', TRUE, FALSE, 1) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_prog: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed, position) VALUES ($1, 'In Progress', FALSE, FALSE, 2) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_done: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed, position) VALUES ($1, 'Done', FALSE, TRUE, 3) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    // Member role: view, add, edit, manage_boards (intentionally NO assign_work_packages)
    let member_role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (org_id, name, role_type, position) VALUES ($1, 'BoardMember', 'project', 1) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    for perm in [
        "view_project",
        "view_work_packages",
        "add_work_packages",
        "edit_work_packages",
        "manage_boards",
        "approve_work_packages",
    ] {
        sqlx::query("INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, $3)")
            .bind(org.id)
            .bind(member_role_id)
            .bind(perm)
            .execute(&ctx.pool)
            .await
            .unwrap();
    }
    let reader_role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (org_id, name, role_type, position) VALUES ($1, 'BoardReader', 'project', 2) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    for perm in ["view_project", "view_work_packages"] {
        sqlx::query("INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, $3)")
            .bind(org.id)
            .bind(reader_role_id)
            .bind(perm)
            .execute(&ctx.pool)
            .await
            .unwrap();
    }

    // Workflow: New -> In Progress (allowed), In Progress -> Done (allowed + gated), New -> Done (NOT allowed -> 422)
    for (old_s, new_s) in [(s_new, s_prog), (s_prog, s_done)] {
        sqlx::query(
            "INSERT INTO workflows (org_id, type_id, role_id, old_status_id, new_status_id) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(org.id)
        .bind(tid)
        .bind(member_role_id)
        .bind(old_s)
        .bind(new_s)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }

    // Status Gate on In Progress -> Done
    let gate_id: i64 = sqlx::query_scalar(
        "INSERT INTO workflow_approval_gates (org_id, type_id, from_status_id, to_status_id, reject_to_status_id, name, enabled)
         VALUES ($1, $2, $3, $4, $5, 'Lead Review Gate', TRUE) RETURNING id",
    )
    .bind(org.id)
    .bind(tid)
    .bind(s_prog)
    .bind(s_done)
    .bind(s_new)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workflow_approval_steps (org_id, gate_id, step_order, approver_type) VALUES ($1, $2, 1, 'submitter_supervisor')",
    )
    .bind(org.id)
    .bind(gate_id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    // Create root project and child subproject
    let (st, proj_root) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({ "identifier": "m32-root", "name": "M32 Root" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pid = proj_root["id"].as_i64().unwrap();

    let (st, proj_sub) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({ "identifier": "m32-sub", "name": "M32 Sub", "parent_id": pid })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let sub_pid = proj_sub["id"].as_i64().unwrap();

    // Memberships on root and subproject
    for p in [pid, sub_pid] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{p}/memberships"),
            Some(&admin_tok),
            Some(json!({ "user_id": member.id, "role_ids": [member_role_id] })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{p}/memberships"),
            Some(&admin_tok),
            Some(json!({ "user_id": reader.id, "role_ids": [reader_role_id] })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // Create a version and a list custom field
    let vid: i64 = sqlx::query_scalar(
        "INSERT INTO versions (org_id, project_id, name, status) VALUES ($1, $2, 'v1.0', 'open') RETURNING id",
    )
    .bind(org.id)
    .bind(pid)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let cf_id: i64 = sqlx::query_scalar(
        "INSERT INTO custom_fields (org_id, customized_type, field_key, name, field_format, is_for_all, editable)
         VALUES ($1, 'WorkPackage', 'severity', 'Severity', 'list', TRUE, TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    for (pos, val) in [(1, "Low"), (2, "High")] {
        sqlx::query(
            "INSERT INTO custom_field_options (org_id, custom_field_id, value, position) VALUES ($1, $2, $3, $4)",
        )
        .bind(org.id)
        .bind(cf_id)
        .bind(val)
        .bind(pos)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }

    // Create 2 WPs
    let (_, wp1) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({ "project_id": pid, "type_id": tid, "status_id": s_new, "subject": "Card 1" })),
    )
    .await;
    let wp1_id = wp1["id"].as_i64().unwrap();

    let (_, wp2) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({ "project_id": pid, "type_id": tid, "status_id": s_new, "subject": "Card 2" })),
    )
    .await;
    let wp2_id = wp2["id"].as_i64().unwrap();

    // 1. Reader cannot create board (403)
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&reader_tok),
        Some(json!({ "name": "Nope", "board_mode": "free" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 2. Free mode: create, column CRUD + reorder, card add/move/remove
    let (st, free_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&member_tok),
        Some(json!({ "name": "Free Board", "board_mode": "free" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let free_bid = free_board["id"].as_i64().unwrap();

    let (st, col_new) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/columns"),
        Some(&member_tok),
        Some(json!({ "name": "Custom Col" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let custom_col_id = col_new["id"].as_i64().unwrap();

    let (st, free_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{free_bid}"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let col0_id = free_detail["columns"][0]["id"].as_i64().unwrap();

    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/cards"),
        Some(&member_tok),
        Some(json!({ "column_id": col0_id, "work_package_id": wp1_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, moved_free) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": custom_col_id, "target_position": 0 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_free["column_id"], custom_col_id);

    // Reorder columns on free board
    let mut rev_ids: Vec<i64> = free_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_i64().unwrap())
        .collect();
    rev_ids.reverse();
    let (st, reordered) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/boards/{free_bid}/columns/reorder"),
        Some(&member_tok),
        Some(json!({ "column_ids": rev_ids })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(reordered[0]["id"], rev_ids[0]);

    // 3. Status mode: workflow rejection (422) & Status Gate lock (403 APPROVAL_GATE_LOCKED with details)
    let (st, status_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&member_tok),
        Some(json!({ "name": "Status Board", "board_mode": "status" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let status_bid = status_board["id"].as_i64().unwrap();

    let (_, s_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{status_bid}"),
        Some(&member_tok),
        None,
    )
    .await;
    let find_col = |mv: Value| {
        s_detail["columns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["match_value"] == mv)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let col_prog = find_col(json!(s_prog));
    let col_done = find_col(json!(s_done));

    // New -> Done violates workflow -> 422 INVALID_WORKFLOW_TRANSITION
    let (st, err_wf) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{status_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_done })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err_wf["code"], "INVALID_WORKFLOW_TRANSITION");
    assert_eq!(err_wf["details"]["from_status_id"], s_new);
    assert_eq!(err_wf["details"]["to_status_id"], s_done);

    // New -> In Progress succeeds
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{status_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_prog })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // In Progress -> Done hits Status Gate -> 403 APPROVAL_GATE_LOCKED with structured details
    let (st, err_gate) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{status_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_done })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err_gate["code"], "APPROVAL_GATE_LOCKED");
    assert_eq!(err_gate["details"]["gate_id"], gate_id);
    assert_eq!(err_gate["details"]["gate_name"], "Lead Review Gate");

    // 4. Assignee board: member lacks assign_work_packages -> 403 FORBIDDEN; admin succeeds
    let (st, ass_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Assignee Board", "board_mode": "assignee" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ass_bid = ass_board["id"].as_i64().unwrap();
    let (_, ass_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{ass_bid}"),
        Some(&admin_tok),
        None,
    )
    .await;
    let col_member_id = ass_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["match_value"] == json!(member.id))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{ass_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_member_id })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, ass_moved) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{ass_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_member_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ass_moved["work_package"]["assigned_to_id"], member.id);

    // 5. Version board
    let (st, ver_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Version Board", "board_mode": "version" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ver_bid = ver_board["id"].as_i64().unwrap();
    let (_, ver_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{ver_bid}"),
        Some(&admin_tok),
        None,
    )
    .await;
    let col_ver = ver_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["match_value"] == json!(vid))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, ver_moved) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{ver_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_ver })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ver_moved["work_package"]["version_id"], vid);

    // 6. Subproject board: move wp2 to sub_pid
    let (st, sub_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Subproject Board", "board_mode": "subproject" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let sub_bid = sub_board["id"].as_i64().unwrap();
    let (_, sub_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{sub_bid}"),
        Some(&admin_tok),
        None,
    )
    .await;
    let col_sub = sub_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["match_value"] == json!(sub_pid))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, sub_moved) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{sub_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp2_id, "target_column_id": col_sub })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sub_moved["work_package"]["project_id"], sub_pid);

    // 7. Parent-Child board: self-parent rejected (422), valid parent succeeds, cycle rejected (422)
    let (st, pc_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        Some(json!({
            "name": "Parent-Child Board",
            "board_mode": "parent_child",
            "options": { "include_subprojects": true }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pc_bid = pc_board["id"].as_i64().unwrap();
    let (_, pc_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{pc_bid}"),
        Some(&admin_tok),
        None,
    )
    .await;
    let col_wp1 = pc_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["match_value"] == json!(wp1_id))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pc_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_wp1 })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (st, pc_moved) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pc_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp2_id, "target_column_id": col_wp1 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pc_moved["work_package"]["parent_id"], wp1_id);

    // Add column for wp2 and try making wp1 a child of wp2 -> cycle 422
    let (st, col_wp2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pc_bid}/columns"),
        Some(&admin_tok),
        Some(json!({ "name": "Child of WP2", "match_value": wp2_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pc_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_wp2["id"] })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // 8. Custom Field board: missing custom_field_id -> 422; valid CF updates custom_data; invalid option -> 422
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Bad CF", "board_mode": "custom_field" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (st, cf_board) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Severity Board", "board_mode": "custom_field", "custom_field_id": cf_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cf_bid = cf_board["id"].as_i64().unwrap();
    let (_, cf_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{cf_bid}"),
        Some(&admin_tok),
        None,
    )
    .await;
    let col_high = cf_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["match_value"] == json!("High"))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, cf_moved) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{cf_bid}/cards/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp1_id, "target_column_id": col_high })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cf_moved["work_package"]["custom_data"]["severity"], "High");

    // Global /api/v1/boards lists all 7 boards
    let (st, global_boards) = send_json(&app, Method::GET, "/api/v1/boards", Some(&admin_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(global_boards.as_array().unwrap().len(), 7);

    // Module gating: disabling boards returns 403
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{pid}/modules"),
        Some(&admin_tok),
        Some(json!({ "enabled_modules": ["work_package_tracking"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid}/boards"),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    cleanup_org(&ctx.pool, org.id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m3_2_board_idor_cross_project_cleanup_approval_initiated_and_cf_formats() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_slug = format!("m32-remed-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_slug.clone(),
            name: "M3.2 Remediation Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("TestPass123!".into()).await.unwrap();
    let admin = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "admin_r".into(),
            firstname: "Admin".into(),
            lastname: "Rem".into(),
            mail: "admin_r@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, admin.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let member = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "member_r".into(),
            firstname: "Member".into(),
            lastname: "Rem".into(),
            mail: "member_r@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, member.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let reader_a_editor_b = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "cross_r".into(),
            firstname: "Cross".into(),
            lastname: "User".into(),
            mail: "cross_r@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(
        &ctx.pool,
        org.id,
        reader_a_editor_b.id,
        "argon2id",
        &pw_hash,
    )
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO org_memberships (org_id, user_id, supervisor_user_id) VALUES ($1, $2, $3)",
    )
    .bind(org.id)
    .bind(member.id)
    .bind(admin.id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    let admin_tok = login_user(&app, &org_slug, "admin_r", "TestPass123!").await;
    let member_tok = login_user(&app, &org_slug, "member_r", "TestPass123!").await;
    let cross_tok = login_user(&app, &org_slug, "cross_r", "TestPass123!").await;

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_new: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed, position) VALUES ($1, 'New', TRUE, FALSE, 1) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_prog: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed, position) VALUES ($1, 'In Progress', FALSE, FALSE, 2) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_done: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed, position) VALUES ($1, 'Done', FALSE, TRUE, 3) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let member_role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (org_id, name, role_type, position) VALUES ($1, 'FullMember', 'project', 1) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    for perm in [
        "view_project",
        "view_work_packages",
        "add_work_packages",
        "edit_work_packages",
        "manage_boards",
        "manage_sprints",
    ] {
        sqlx::query("INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, $3)")
            .bind(org.id)
            .bind(member_role_id)
            .bind(perm)
            .execute(&ctx.pool)
            .await
            .unwrap();
    }
    let reader_role_id: i64 = sqlx::query_scalar(
        "INSERT INTO roles (org_id, name, role_type, position) VALUES ($1, 'ReaderOnly', 'project', 2) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    for perm in ["view_project", "view_work_packages"] {
        sqlx::query("INSERT INTO role_permissions (org_id, role_id, permission) VALUES ($1, $2, $3)")
            .bind(org.id)
            .bind(reader_role_id)
            .bind(perm)
            .execute(&ctx.pool)
            .await
            .unwrap();
    }

    for (old_s, new_s) in [(s_new, s_prog), (s_prog, s_done)] {
        sqlx::query(
            "INSERT INTO workflows (org_id, type_id, role_id, old_status_id, new_status_id) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(org.id)
        .bind(tid)
        .bind(member_role_id)
        .bind(old_s)
        .bind(new_s)
        .execute(&ctx.pool)
        .await
        .unwrap();
    }
    let gate_id: i64 = sqlx::query_scalar(
        "INSERT INTO workflow_approval_gates (org_id, type_id, from_status_id, to_status_id, reject_to_status_id, name, enabled)
         VALUES ($1, $2, $3, $4, $5, 'Rem Gate', TRUE) RETURNING id",
    )
    .bind(org.id)
    .bind(tid)
    .bind(s_prog)
    .bind(s_done)
    .bind(s_new)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workflow_approval_steps (org_id, gate_id, step_order, approver_type) VALUES ($1, $2, 1, 'submitter_supervisor')",
    )
    .bind(org.id)
    .bind(gate_id)
    .execute(&ctx.pool)
    .await
    .unwrap();

    // Project A (root), Project A-Sub (child), and unrelated Private Project B
    let (st, proj_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({ "identifier": "rem-a", "name": "Rem A", "public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pid_a = proj_a["id"].as_i64().unwrap();

    let (st, proj_a_sub) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({ "identifier": "rem-a-sub", "name": "Rem A Sub", "parent_id": pid_a, "public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pid_a_sub = proj_a_sub["id"].as_i64().unwrap();

    let (st, proj_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({ "identifier": "rem-b-priv", "name": "Rem B Private", "public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let pid_b = proj_b["id"].as_i64().unwrap();

    // member has FullMember on A & A-Sub, NO role on B
    for p in [pid_a, pid_a_sub] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{p}/memberships"),
            Some(&admin_tok),
            Some(json!({ "user_id": member.id, "role_ids": [member_role_id] })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }
    // reader_a_editor_b is ReaderOnly on A, FullMember on B
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/memberships"),
        Some(&admin_tok),
        Some(json!({ "user_id": reader_a_editor_b.id, "role_ids": [reader_role_id] })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_b}/memberships"),
        Some(&admin_tok),
        Some(json!({ "user_id": reader_a_editor_b.id, "role_ids": [member_role_id] })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Create WP in A and WP in private B
    let (_, wp_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({ "project_id": pid_a, "type_id": tid, "status_id": s_prog, "subject": "WP A" })),
    )
    .await;
    let wp_a_id = wp_a["id"].as_i64().unwrap();

    let (_, wp_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({ "project_id": pid_b, "type_id": tid, "status_id": s_new, "subject": "Secret WP B" })),
    )
    .await;
    let wp_b_id = wp_b["id"].as_i64().unwrap();

    // Boards on Project A: Free + Status
    let (st, free_b) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/boards"),
        Some(&member_tok),
        Some(json!({ "name": "A Free", "board_mode": "free" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let free_bid = free_b["id"].as_i64().unwrap();
    let (_, free_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{free_bid}"),
        Some(&member_tok),
        None,
    )
    .await;
    let free_col0 = free_detail["columns"][0]["id"].as_i64().unwrap();

    let (st, status_b) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/boards"),
        Some(&member_tok),
        Some(json!({ "name": "A Status", "board_mode": "status" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let status_bid = status_b["id"].as_i64().unwrap();
    let (_, status_detail) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{status_bid}"),
        Some(&member_tok),
        None,
    )
    .await;
    let col_done = status_detail["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["match_value"] == json!(s_done))
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    // 1. IDOR: member (no access on B) cannot add_card or move_card for wp_b on Project A boards
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/cards"),
        Some(&member_tok),
        Some(json!({ "column_id": free_col0, "work_package_id": wp_b_id })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp_b_id, "target_column_id": free_col0 })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{status_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp_b_id, "target_column_id": col_done })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 2. IDOR: reader_a_editor_b (Reader on A, Editor on B) cannot move_card on Project A's Free board
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/cards/move"),
        Some(&cross_tok),
        Some(json!({ "work_package_id": wp_b_id, "target_column_id": free_col0 })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Admin also cannot attach unrelated Project B WP onto Project A board (cross-project scope)
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{free_bid}/cards"),
        Some(&admin_tok),
        Some(json!({ "column_id": free_col0, "work_package_id": wp_b_id })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // 3. Defense-in-depth: even if a board_cards row points to wp_b (e.g. post-move), GET Free board hides it from member_tok
    sqlx::query(
        "INSERT INTO board_cards (org_id, board_id, column_id, work_package_id, position)
         VALUES ($1, $2, $3, $4, 0)",
    )
    .bind(org.id)
    .bind(free_bid)
    .bind(free_col0)
    .bind(wp_b_id)
    .execute(&ctx.pool)
    .await
    .unwrap();
    let (st, free_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{free_bid}"),
        Some(&member_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let leaked = free_after["columns"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["cards"].as_array().unwrap())
        .any(|card| card["work_package_id"] == json!(wp_b_id));
    assert!(!leaked, "Free board hydration leaked out-of-scope WP");
    sqlx::query("DELETE FROM board_cards WHERE org_id = $1 AND board_id = $2 AND work_package_id = $3")
        .bind(org.id)
        .bind(free_bid)
        .bind(wp_b_id)
        .execute(&ctx.pool)
        .await
        .unwrap();

    // 4. approval_locked_initiated propagation when initiate_approval: true on gated move
    let (st, gated_move) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{status_bid}/cards/move"),
        Some(&member_tok),
        Some(json!({
            "work_package_id": wp_a_id,
            "target_column_id": col_done,
            "initiate_approval": true
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(gated_move["approval_locked_initiated"], true);
    assert_eq!(gated_move["work_package"]["status_id"], s_prog);
    // Card remains in In Progress column on board hydration
    let (_, status_hydrated) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{status_bid}"),
        Some(&member_tok),
        None,
    )
    .await;
    let in_done_col = status_hydrated["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == json!(col_done))
        .unwrap()["cards"]
        .as_array()
        .unwrap()
        .iter()
        .any(|card| card["work_package_id"] == json!(wp_a_id));
    assert!(!in_done_col, "Locked approval move must not place card into target column");

    // 5. Cross-project WP move clears stale sprint_id & backlog_bucket_id and writes journal_changes
    let (_, bucket_a) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/backlog/buckets"),
        Some(&member_tok),
        Some(json!({ "name": "Bucket A" })),
    )
    .await;
    let bucket_a_id = bucket_a["id"].as_i64().unwrap();
    let (_, sp_a) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/sprints"),
        Some(&member_tok),
        Some(json!({ "name": "Sprint A" })),
    )
    .await;
    let sp_a_id = sp_a["id"].as_i64().unwrap();

    let (st, wp_in_bucket) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": pid_a,
            "type_id": tid,
            "status_id": s_new,
            "subject": "Bucket WP",
            "backlog_bucket_id": bucket_a_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp_bucket_id = wp_in_bucket["id"].as_i64().unwrap();

    let (st, moved_bucket_wp) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_bucket_id}"),
        Some(&member_tok),
        Some(json!({ "project_id": pid_a_sub })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_bucket_wp["project_id"], pid_a_sub);
    assert!(moved_bucket_wp["backlog_bucket_id"].is_null());

    let (st, wp_in_sprint) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&member_tok),
        Some(json!({
            "project_id": pid_a,
            "type_id": tid,
            "status_id": s_new,
            "subject": "Sprint WP",
            "sprint_id": sp_a_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp_sprint_id = wp_in_sprint["id"].as_i64().unwrap();

    let (st, moved_sprint_wp) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_sprint_id}"),
        Some(&member_tok),
        Some(json!({ "project_id": pid_a_sub })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_sprint_wp["project_id"], pid_a_sub);
    assert!(moved_sprint_wp["sprint_id"].is_null());

    let sprint_cleared_journal: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM journals j
         INNER JOIN journal_changes jc ON jc.org_id = j.org_id AND jc.journal_id = j.id
         WHERE j.org_id = $1 AND j.journable_type = 'WorkPackage' AND j.journable_id = $2
           AND jc.field_name = 'sprint_id' AND jc.new_value = 'null'::jsonb",
    )
    .bind(org.id)
    .bind(wp_sprint_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    assert_eq!(sprint_cleared_journal, 1);

    // 6. custom_field boards for user, version, int, and string formats
    let vid_a: i64 = sqlx::query_scalar(
        "INSERT INTO versions (org_id, project_id, name, status) VALUES ($1, $2, 'v2.0', 'open') RETURNING id",
    )
    .bind(org.id)
    .bind(pid_a)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let cf_user: i64 = sqlx::query_scalar(
        "INSERT INTO custom_fields (org_id, customized_type, field_key, name, field_format, is_for_all, editable)
         VALUES ($1, 'WorkPackage', 'reviewer', 'Reviewer', 'user', TRUE, TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let cf_version: i64 = sqlx::query_scalar(
        "INSERT INTO custom_fields (org_id, customized_type, field_key, name, field_format, is_for_all, editable)
         VALUES ($1, 'WorkPackage', 'target_rel', 'Target Release', 'version', TRUE, TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let cf_int: i64 = sqlx::query_scalar(
        "INSERT INTO custom_fields (org_id, customized_type, field_key, name, field_format, is_for_all, editable)
         VALUES ($1, 'WorkPackage', 'rank_num', 'Rank', 'int', TRUE, TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let cf_str: i64 = sqlx::query_scalar(
        "INSERT INTO custom_fields (org_id, customized_type, field_key, name, field_format, is_for_all, editable)
         VALUES ($1, 'WorkPackage', 'stream_tag', 'Stream', 'string', TRUE, TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    // User CF board
    let (st, b_user) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Reviewer Board", "board_mode": "custom_field", "custom_field_id": cf_user })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (_, b_user_det) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{}", b_user["id"].as_i64().unwrap()),
        Some(&admin_tok),
        None,
    )
    .await;
    let u_cols = b_user_det["columns"].as_array().unwrap();
    assert!(u_cols.iter().any(|c| c["match_value"].is_null()));
    let col_u_member = u_cols
        .iter()
        .find(|c| c["match_value"] == json!(member.id))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, moved_u) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{}/cards/move", b_user["id"].as_i64().unwrap()),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp_a_id, "target_column_id": col_u_member })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_u["work_package"]["custom_data"]["reviewer"], member.id);

    // Version CF board
    let (st, b_ver) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Release Board", "board_mode": "custom_field", "custom_field_id": cf_version })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (_, b_ver_det) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{}", b_ver["id"].as_i64().unwrap()),
        Some(&admin_tok),
        None,
    )
    .await;
    let v_cols = b_ver_det["columns"].as_array().unwrap();
    assert!(v_cols.iter().any(|c| c["match_value"].is_null()));
    let col_v2 = v_cols
        .iter()
        .find(|c| c["match_value"] == json!(vid_a))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (st, moved_v) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{}/cards/move", b_ver["id"].as_i64().unwrap()),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp_a_id, "target_column_id": col_v2 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_v["work_package"]["custom_data"]["target_rel"], vid_a);

    // Int CF board + create_column canonicalization & validation
    let (st, b_int) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Rank Board", "board_mode": "custom_field", "custom_field_id": cf_int })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let b_int_id = b_int["id"].as_i64().unwrap();
    let (st, col_int_42) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{b_int_id}/columns"),
        Some(&member_tok),
        Some(json!({ "name": "Priority 42", "match_value": "42" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(col_int_42["match_value"], json!(42));
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{b_int_id}/columns"),
        Some(&member_tok),
        Some(json!({ "name": "Bad Int", "match_value": "not-an-int" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // String CF board + create_column + move_card
    let (st, b_str) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/boards"),
        Some(&admin_tok),
        Some(json!({ "name": "Stream Board", "board_mode": "custom_field", "custom_field_id": cf_str })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let b_str_id = b_str["id"].as_i64().unwrap();
    let (st, col_str_core) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{b_str_id}/columns"),
        Some(&member_tok),
        Some(json!({ "name": "Core", "match_value": "core" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, moved_str) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{b_str_id}/cards/move"),
        Some(&member_tok),
        Some(json!({ "work_package_id": wp_a_id, "target_column_id": col_str_core["id"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(moved_str["work_package"]["custom_data"]["stream_tag"], "core");

    cleanup_org(&ctx.pool, org.id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m3_2_burndown_overdue_start_and_post_start_scope() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_slug = format!("m32-bd-edge-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_slug.clone(),
            name: "M3.2 Burndown Edge Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("TestPass123!".into()).await.unwrap();
    let admin = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "admin_bd".into(),
            firstname: "Admin".into(),
            lastname: "Bd".into(),
            mail: "admin_bd@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, admin.id, "argon2id", &pw_hash)
        .await
        .unwrap();
    let tok = login_user(&app, &org_slug, "admin_bd", "TestPass123!").await;

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_open: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Open', TRUE, FALSE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&tok),
        Some(json!({ "identifier": "bd-edge", "name": "BD Edge" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    // Overdue sprint: finish_date 3 days before today, started NOW()
    let today = Utc::now().date_naive();
    let od_start = (today - Duration::days(16)).format("%Y-%m-%d").to_string();
    let od_finish = (today - Duration::days(3)).format("%Y-%m-%d").to_string();
    let (st, sp_od) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/sprints"),
        Some(&tok),
        Some(json!({ "name": "Overdue Sprint", "start_date": od_start, "finish_date": od_finish })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let sp_od_id = sp_od["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sp_od_id}/start"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Add WP after started_at
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&tok),
        Some(json!({
            "project_id": pid,
            "type_id": tid,
            "status_id": s_open,
            "subject": "Added Post-Start",
            "story_points": 13,
            "sprint_id": sp_od_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, bd) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sp_od_id}/burndown"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bd["initial_value"], 13.0);
    assert_eq!(bd["remaining_value"], 13.0);
    assert!(!bd["non_working_intervals"].as_array().unwrap().is_empty());
    let gl = bd["guideline"].as_array().unwrap();
    assert_eq!(gl.first().unwrap()["value"], 13.0);
    assert_eq!(gl.last().unwrap()["value"], 0.0);

    cleanup_org(&ctx.pool, org.id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m3_2_sprints_multi_active_backlog_xor_and_burndown() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_slug = format!("m32-sprints-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_slug.clone(),
            name: "M3.2 Sprints Org".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("TestPass123!".into()).await.unwrap();
    let admin = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "admin_s".into(),
            firstname: "Admin".into(),
            lastname: "Sprint".into(),
            mail: "admin_s@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, admin.id, "argon2id", &pw_hash)
        .await
        .unwrap();
    let tok = login_user(&app, &org_slug, "admin_s", "TestPass123!").await;

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_open: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Open', TRUE, FALSE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_closed: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Closed', FALSE, TRUE) RETURNING id",
    )
    .bind(org.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&tok),
        Some(json!({ "identifier": "m32-scrum", "name": "M32 Scrum" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    let today = Utc::now().date_naive();
    let sp1_start = today.format("%Y-%m-%d").to_string();
    let sp1_finish = (today + Duration::days(13)).format("%Y-%m-%d").to_string();
    let sp2_start = (today + Duration::days(2)).format("%Y-%m-%d").to_string();
    let sp2_finish = (today + Duration::days(16)).format("%Y-%m-%d").to_string();
    let sp3_start = (today + Duration::days(17)).format("%Y-%m-%d").to_string();
    let sp3_finish = (today + Duration::days(30)).format("%Y-%m-%d").to_string();

    // PG17 date lower bound rejected with 422
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/sprints"),
        Some(&tok),
        Some(json!({ "name": "Too Old", "start_date": "-5000-01-01", "finish_date": sp1_start })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // Create 3 sprints: start 2 concurrently (multi-active!), keep 3rd planned
    let (_, sp1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/sprints"),
        Some(&tok),
        Some(json!({ "name": "Sprint Alpha", "goal": "Goal A" })),
    )
    .await;
    let sp1_id = sp1["id"].as_i64().unwrap();

    // Cannot start without dates -> 422
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sp1_id}/start"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (st, sp1_started) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sp1_id}/start"),
        Some(&tok),
        Some(json!({ "start_date": sp1_start, "finish_date": sp1_finish })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sp1_started["status"], "active");

    let (_, sp2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/sprints"),
        Some(&tok),
        Some(json!({
            "name": "Sprint Beta",
            "goal": "Goal B",
            "start_date": sp2_start,
            "end_date": sp2_finish
        })),
    )
    .await;
    let sp2_id = sp2["id"].as_i64().unwrap();
    let (st, sp2_started) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sp2_id}/start"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sp2_started["status"], "active");

    let (_, sp3) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/sprints"),
        Some(&tok),
        Some(json!({ "name": "Sprint Next", "start_date": sp3_start, "finish_date": sp3_finish })),
    )
    .await;
    let sp3_id = sp3["id"].as_i64().unwrap();

    // Create bucket and test XOR violation
    let (st, bucket) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/backlog/buckets"),
        Some(&tok),
        Some(json!({ "name": "Icebox" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let bucket_id = bucket["id"].as_i64().unwrap();

    let (_, wp_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&tok),
        Some(json!({
            "project_id": pid,
            "type_id": tid,
            "status_id": s_open,
            "subject": "Done in Sprint 1",
            "story_points": 5,
            "sprint_id": sp1_id
        })),
    )
    .await;
    let wp_a_id = wp_a["id"].as_i64().unwrap();

    let (_, wp_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&tok),
        Some(json!({
            "project_id": pid,
            "type_id": tid,
            "status_id": s_open,
            "subject": "Carryover from Sprint 1",
            "story_points": 8,
            "sprint_id": sp1_id
        })),
    )
    .await;
    let wp_b_id = wp_b["id"].as_i64().unwrap();

    // XOR violation via backlog PUT -> 422
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{pid}/backlog"),
        Some(&tok),
        Some(json!({
            "work_package_id": wp_b_id,
            "sprint_id": sp1_id,
            "backlog_bucket_id": bucket_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // Close wp_a
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_a_id}"),
        Some(&tok),
        Some(json!({ "status_id": s_closed })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Burndown on active Sprint 1
    let (st, bd_active) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sp1_id}/burndown"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bd_active["unit"], "story_points");
    assert_eq!(bd_active["remaining_value"], 8.0);
    assert!(bd_active["initial_value"].as_f64().unwrap() > 0.0);
    assert!(!bd_active["remaining"].as_array().unwrap().is_empty());
    let gl = bd_active["guideline"].as_array().unwrap();
    assert!(!gl.is_empty());
    assert!(gl.first().unwrap()["value"].as_f64().unwrap() > 0.0);
    assert_eq!(gl.last().unwrap()["value"].as_f64().unwrap(), 0.0);
    assert!(!bd_active["non_working_intervals"].as_array().unwrap().is_empty());

    // Complete Sprint 1 moving unfinished wp_b to Sprint Next (sp3_id)
    let (st, sp1_done) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sp1_id}/complete"),
        Some(&tok),
        Some(json!({ "move_incomplete_to_sprint_id": sp3_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sp1_done["status"], "completed");

    // Verify wp_a stayed in sp1, wp_b moved to sp3
    let (_, wp_a_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_a_id}"),
        Some(&tok),
        None,
    )
    .await;
    let (_, wp_b_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_b_id}"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(wp_a_after["sprint_id"], sp1_id);
    assert_eq!(wp_b_after["sprint_id"], sp3_id);

    // Completed sprint burndown still reflects the 8 remaining points at completion time
    let (st, bd_done) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sp1_id}/burndown"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bd_done["remaining_value"], 8.0);
    assert!(bd_done["projection"].as_array().unwrap().is_empty());

    // Backlog overview shows sp2 active, sp3 planned, sp1 completed
    let (st, backlog) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid}/backlog"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(backlog["sprints"].as_array().unwrap().len(), 3);
    assert_eq!(
        backlog["sprint_items"][sp3_id.to_string()]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    cleanup_org(&ctx.pool, org.id, &ctx.files_dir).await;
}
