use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use futures_util::StreamExt;
use http_body_util::BodyExt;
use openhelm_auth::password::hash_password_argon2;
use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, CreateOrganization, CreateUser, DbConfig,
    DbError, ExternalIdentityInput, ExternalIdentityRepo, OrganizationRepo, ScimClientRepo,
    UserCredentialRepo, UserRepo,
};
use openhelm_server::build_router;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as WsMessage;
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
        std::env::temp_dir().join(format!("openhelm-t5-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-t5-test".to_string(),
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

async fn send_raw(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(tok) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    let req = builder.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, bytes)
}

async fn create_org_with_admin(pool: &PgPool, app: &axum::Router, prefix: &str) -> (i64, String, i64, String) {
    let suffix = Uuid::new_v4().simple().to_string();
    let slug = format!("{prefix}-{}", &suffix[..8]);
    let org = OrganizationRepo::create(
        pool,
        CreateOrganization {
            slug: slug.clone(),
            name: format!("Org {prefix}"),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let admin = UserRepo::create(
        pool,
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
    let pw = "AdminPass123!".to_string();
    let hash = hash_password_argon2(pw.clone()).await.unwrap();
    UserCredentialRepo::upsert_password(pool, org.id, admin.id, "argon2id", &hash)
        .await
        .unwrap();

    let (st, res) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "org_slug": slug, "login": "orgadmin", "password": pw })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "admin login failed: {res}");
    (org.id, slug, admin.id, res["access_token"].as_str().unwrap().to_string())
}

async fn create_member_and_login(
    pool: &PgPool,
    app: &axum::Router,
    org_id: i64,
    org_slug: &str,
    login: &str,
    admin: bool,
) -> (i64, String) {
    let user = UserRepo::create(
        pool,
        org_id,
        CreateUser {
            login: login.into(),
            firstname: login.into(),
            lastname: "User".into(),
            mail: format!("{login}@{org_slug}.local"),
            admin,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let pw = "MemberPass123!".to_string();
    let hash = hash_password_argon2(pw.clone()).await.unwrap();
    UserCredentialRepo::upsert_password(pool, org_id, user.id, "argon2id", &hash)
        .await
        .unwrap();
    let (st, res) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "org_slug": org_slug, "login": login, "password": pw })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "user login failed: {res}");
    (user.id, res["access_token"].as_str().unwrap().to_string())
}

async fn cleanup_orgs(pool: &PgPool, org_ids: &[i64], files_dir: &PathBuf) {
    let _ = sqlx::query("DELETE FROM organizations WHERE id = ANY($1)")
        .bind(org_ids)
        .execute(pool)
        .await;
    let _ = std::fs::remove_dir_all(files_dir);
}

#[tokio::test]
async fn t5_sg_01_02_04_status_gate_hardening_and_concurrent_race() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, _admin_id, admin_tok) =
        create_org_with_admin(&ctx.pool, &app, "t5sg").await;

    let (editor_id, editor_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "editor", false).await;
    let (sup1_id, sup1_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "sup1", false).await;
    let (sup2_id, sup2_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "sup2", false).await;
    let (ally_sup_id, _ally_sup_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "allysup", false).await;
    let (confed_id, _confed_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "confed", false).await;

    // Org supervisors: editor -> sup1, confed -> ally_sup
    send_json(
        &app,
        Method::PUT,
        "/api/v1/admin/org-memberships",
        Some(&admin_tok),
        Some(json!({
            "items": [
                { "user_id": editor_id, "supervisor_user_id": sup1_id },
                { "user_id": confed_id, "supervisor_user_id": ally_sup_id }
            ]
        })),
    )
    .await;

    let (_, role) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_tok),
        Some(json!({
            "name": "T5Editor",
            "role_type": "project",
            "permissions": [
                "view_project", "view_work_packages", "add_work_packages",
                "edit_work_packages", "assign_work_packages", "approve_work_packages",
                "add_work_package_notes", "add_internal_comments", "view_internal_comments"
            ]
        })),
    )
    .await;
    let role_id = role["id"].as_i64().unwrap();

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({
            "identifier": format!("t5sg-{}", Uuid::new_v4().simple().to_string()[..8].to_string()),
            "name": "T5 SG Project",
            "public": false,
            "enabled_modules": ["work_package_tracking"]
        })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();
    for uid in [editor_id, sup1_id, sup2_id, ally_sup_id, confed_id] {
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{pid}/memberships"),
            Some(&admin_tok),
            Some(json!({ "user_id": uid, "role_ids": [role_id] })),
        )
        .await;
    }

    let t_gated: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'GatedTask', TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let t_ungated: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'UngatedBug', FALSE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_from: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'Open', TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_to: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_closed) VALUES ($1, 'Approved', TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    // Allow Open -> Approved for both types, but gate ONLY T_gated
    for tid in [t_gated, t_ungated] {
        let (st_wf, wf_body) = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/workflows",
            Some(&admin_tok),
            Some(json!({
                "type_id": tid,
                "role_id": role_id,
                "transitions": [{ "old_status_id": s_from, "new_status_id": s_to }]
            })),
        )
        .await;
        assert_eq!(st_wf, StatusCode::CREATED, "workflow create: {wf_body}");
    }

    let (st_gate, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflow-approval-gates",
        Some(&admin_tok),
        Some(json!({
            "type_id": t_gated,
            "from_status_id": s_from,
            "to_status_id": s_to,
            "reject_to_status_id": s_from,
            "name": "GatedRelease",
            "enabled": true,
            "require_comment_on_approve": false,
            "steps": [
                { "step_order": 1, "approver_type": "specific_user", "specific_user_id": sup1_id },
                { "step_order": 2, "approver_type": "assignee_supervisor" }
            ]
        })),
    )
    .await;
    assert_eq!(st_gate, StatusCode::CREATED);

    // T5-SG-04: Non-admin cannot create WP directly in gated target status s_to (422)
    let (st_create_gated, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&editor_tok),
        Some(json!({
            "project_id": pid,
            "type_id": t_gated,
            "status_id": s_to,
            "subject": "Direct Gated Create Bypass"
        })),
    )
    .await;
    assert_eq!(st_create_gated, StatusCode::UNPROCESSABLE_ENTITY);

    // Admin create in s_to still succeeds
    let (st_admin_create, admin_wp) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({
            "project_id": pid,
            "type_id": t_gated,
            "status_id": s_to,
            "subject": "Admin Direct Gated"
        })),
    )
    .await;
    assert_eq!(st_admin_create, StatusCode::CREATED, "admin create: {admin_wp}");

    // Editor creates WP in s_from assigned to editor (whose supervisor is sup1 -> wait, let's assign to sup2's subordinate or create a 2nd subordinate)
    let (sub_for_sup2_id, _) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "sub_s2", false).await;
    send_json(
        &app,
        Method::PUT,
        "/api/v1/admin/org-memberships",
        Some(&admin_tok),
        Some(json!({
            "items": [{ "user_id": sub_for_sup2_id, "supervisor_user_id": sup2_id }]
        })),
    )
    .await;

    let (st_wp, wp) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&editor_tok),
        Some(json!({
            "project_id": pid,
            "type_id": t_gated,
            "status_id": s_from,
            "assigned_to_id": sub_for_sup2_id,
            "subject": "Gated WP"
        })),
    )
    .await;
    assert_eq!(st_wp, StatusCode::CREATED);
    let wp_id = wp["id"].as_i64().unwrap();

    // T5-SG-01: Simultaneous type_id + status_id swap in PATCH -> 403 APPROVAL_GATE_LOCKED
    let (st_swap_patch, swap_patch_body) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&editor_tok),
        Some(json!({ "type_id": t_ungated, "status_id": s_to })),
    )
    .await;
    assert_eq!(st_swap_patch, StatusCode::FORBIDDEN, "swap_patch_body: {swap_patch_body}");
    assert_eq!(swap_patch_body["code"], "APPROVAL_GATE_LOCKED");

    // T5-SG-01 via Bulk Edit -> 403 APPROVAL_GATE_LOCKED
    let (st_swap_bulk, swap_bulk_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages/bulk",
        Some(&editor_tok),
        Some(json!({
            "action": "edit",
            "work_package_ids": [wp_id],
            "updates": { "type_id": t_ungated, "status_id": s_to }
        })),
    )
    .await;
    assert_eq!(st_swap_bulk, StatusCode::FORBIDDEN);
    assert_eq!(swap_bulk_body["code"], "APPROVAL_GATE_LOCKED");

    // T5-SG-01 via Custom Action -> 403 APPROVAL_GATE_LOCKED
    let (st_ca, ca) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-actions",
        Some(&admin_tok),
        Some(json!({
            "name": "SwapTypeAndApprove",
            "actions": { "type_id": t_ungated, "status_id": s_to }
        })),
    )
    .await;
    assert_eq!(st_ca, StatusCode::CREATED);
    let ca_id = ca["id"].as_i64().unwrap();
    let (st_swap_ca, swap_ca_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_id}/custom-actions/{ca_id}/execute"),
        Some(&editor_tok),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_swap_ca, StatusCode::FORBIDDEN);
    assert_eq!(swap_ca_body["code"], "APPROVAL_GATE_LOCKED");

    // Initiate gate WITH comment + comment_is_internal=true -> preserves comment journal!
    let (st_init, init_res) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&editor_tok),
        Some(json!({
            "status_id": s_to,
            "comment": "Gate submission internal note",
            "is_internal": true
        })),
    )
    .await;
    assert_eq!(st_init, StatusCode::OK, "gate init: {init_res}");
    assert_eq!(init_res["approval_locked_initiated"], true);

    let (_, detail_after_init) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&editor_tok),
        None,
    )
    .await;
    let journals = detail_after_init["journals"].as_array().unwrap();
    assert!(
        journals.iter().any(|j| j["notes"] == "Gate submission internal note" && j["is_internal"] == true),
        "Expected internal comment preserved on gate initiation: {journals:?}"
    );

    // T5-SG-02: Non-status PATCH mutating assigned_to_id or type_id while pending -> 403 APPROVAL_GATE_LOCKED
    let (st_hijack_assignee, body_hijack) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&editor_tok),
        Some(json!({ "assigned_to_id": confed_id })),
    )
    .await;
    assert_eq!(st_hijack_assignee, StatusCode::FORBIDDEN);
    assert_eq!(body_hijack["code"], "APPROVAL_GATE_LOCKED");

    let (st_hijack_type, body_type) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&editor_tok),
        Some(json!({ "type_id": t_ungated })),
    )
    .await;
    assert_eq!(st_hijack_type, StatusCode::FORBIDDEN);
    assert_eq!(body_type["code"], "APPROVAL_GATE_LOCKED");

    // Non-routing field edit (subject) while pending still works
    let (st_subj, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&editor_tok),
        Some(json!({ "subject": "Gated WP Updated Subject" })),
    )
    .await;
    assert_eq!(st_subj, StatusCode::OK);

    // Concurrent approval race: two parallel tasks racing approve on Step 1
    let app1 = app.clone();
    let app2 = app.clone();
    let tok1 = sup1_tok.clone();
    let tok2 = sup1_tok.clone();
    let uri = format!("/api/v1/work-packages/{wp_id}/approvals/approve");
    let uri2 = uri.clone();
    let (r1, r2) = tokio::join!(
        tokio::spawn(async move {
            send_json(&app1, Method::POST, &uri, Some(&tok1), Some(json!({ "reason": "Race 1" }))).await
        }),
        tokio::spawn(async move {
            send_json(&app2, Method::POST, &uri2, Some(&tok2), Some(json!({ "reason": "Race 2" }))).await
        }),
    );
    let (st1, _) = r1.unwrap();
    let (st2, _) = r2.unwrap();
    let ok_count = [st1, st2].iter().filter(|&&s| s == StatusCode::OK).count();
    let err_count = [st1, st2]
        .iter()
        .filter(|&&s| s == StatusCode::FORBIDDEN || s == StatusCode::CONFLICT)
        .count();
    assert_eq!(ok_count, 1, "Exactly one concurrent Step 1 approval must succeed (st1={st1}, st2={st2})");
    assert_eq!(err_count, 1, "Second concurrent Step 1 approval must fail cleanly (st1={st1}, st2={st2})");

    // Step 2 still resolves to sup2 (unhijacked!) and unlocks s_to
    let (st_s2, s2_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_id}/approvals/approve"),
        Some(&sup2_tok),
        Some(json!({ "reason": "Step 2 OK" })),
    )
    .await;
    assert_eq!(st_s2, StatusCode::OK, "step 2: {s2_body}");
    assert_eq!(s2_body["new_wp_status_id"], s_to);

    cleanup_orgs(&ctx.pool, &[org_id], &ctx.files_dir).await;
}

#[tokio::test]
async fn t5_auth_01_02_03_idp_auto_link_lockout_and_pat_scopes() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, _admin_id, admin_tok) =
        create_org_with_admin(&ctx.pool, &app, "t5auth").await;

    let (regular_id, regular_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "regular", false).await;

    // Register an OIDC provider row for ExternalIdentityRepo unit/DB adversarial checks
    let (_, prov) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/auth-providers",
        Some(&admin_tok),
        Some(json!({
            "provider_type": "oidc",
            "slug": "t5-oidc",
            "display_name": "T5 OIDC",
            "enabled": true,
            "options": {
                "issuer_url": "http://localhost:8081/default",
                "client_id": "c",
                "client_secret": "s"
            }
        })),
    )
    .await;
    let prov_id = prov["id"].as_i64().unwrap();

    // T5-AUTH-01a: email_verified = Some(false) must be rejected when matching local user
    let unverified_res = ExternalIdentityRepo::resolve_or_provision(
        &ctx.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: prov_id,
            external_subject: "attacker-sub-1",
            login: "regular",
            email: &format!("regular@{org_slug}.local"),
            email_verified: Some(false),
            require_verified_email_for_auto_link: true,
            firstname: "Attacker",
            lastname: "One",
            raw_claims: &json!({ "email_verified": false }),
            allow_onthefly_register: true,
        },
    )
    .await;
    assert!(
        matches!(unverified_res, Err(DbError::Validation(_))),
        "email_verified: false must reject auto-linking: {unverified_res:?}"
    );

    // T5-AUTH-01b: OIDC omitted email_verified (None) must also reject auto-linking to existing user
    let omitted_verified_res = ExternalIdentityRepo::resolve_or_provision(
        &ctx.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: prov_id,
            external_subject: "attacker-sub-2",
            login: "regular",
            email: &format!("regular@{org_slug}.local"),
            email_verified: None,
            require_verified_email_for_auto_link: true,
            firstname: "Attacker",
            lastname: "Two",
            raw_claims: &json!({}),
            allow_onthefly_register: true,
        },
    )
    .await;
    assert!(
        matches!(omitted_verified_res, Err(DbError::Validation(_))),
        "unverified OIDC claim must reject auto-linking: {omitted_verified_res:?}"
    );

    // T5-AUTH-01c: Even with email_verified = Some(true), auto-linking onto local admin == true must be forbidden
    let admin_collision_res = ExternalIdentityRepo::resolve_or_provision(
        &ctx.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: prov_id,
            external_subject: "attacker-admin-sub",
            login: "orgadmin",
            email: &format!("admin@{org_slug}.local"),
            email_verified: Some(true),
            require_verified_email_for_auto_link: true,
            firstname: "Evil",
            lastname: "Admin",
            raw_claims: &json!({ "email_verified": true }),
            allow_onthefly_register: true,
        },
    )
    .await;
    assert!(
        matches!(admin_collision_res, Err(DbError::Validation(_))),
        "Auto-linking onto local admin account must be forbidden: {admin_collision_res:?}"
    );

    // Verified non-admin auto-linking still succeeds cleanly
    let verified_non_admin = ExternalIdentityRepo::resolve_or_provision(
        &ctx.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: prov_id,
            external_subject: "legit-sub",
            login: "regular",
            email: &format!("regular@{org_slug}.local"),
            email_verified: Some(true),
            require_verified_email_for_auto_link: true,
            firstname: "Regular",
            lastname: "User",
            raw_claims: &json!({ "email_verified": true }),
            allow_onthefly_register: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(verified_non_admin.id, regular_id);

    // T5-AUTH-02: 5 failed login attempts trigger lockout (403) even with valid password afterward
    for _ in 0..5 {
        let (st_bad, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(json!({ "org_slug": org_slug, "login": "regular", "password": "WrongPassword!" })),
        )
        .await;
        assert_eq!(st_bad, StatusCode::UNAUTHORIZED);
    }
    let (st_locked, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "org_slug": org_slug, "login": "regular", "password": "MemberPass123!" })),
    )
    .await;
    assert_eq!(st_locked, StatusCode::FORBIDDEN);

    // T5-AUTH-03: Empty or invalid PAT scopes -> 422 ValidationError
    let (st_empty_pat, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&regular_tok),
        Some(json!({ "name": "EmptyScope", "scopes": [] })),
    )
    .await;
    assert_eq!(st_empty_pat, StatusCode::UNPROCESSABLE_ENTITY);

    let (st_bogus_pat, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&regular_tok),
        Some(json!({ "name": "BogusScope", "scopes": ["bogus_super_scope"] })),
    )
    .await;
    assert_eq!(st_bogus_pat, StatusCode::UNPROCESSABLE_ENTITY);

    cleanup_orgs(&ctx.pool, &[org_id], &ctx.files_dir).await;
}

#[tokio::test]
async fn t5_iso_01_and_sec_01_02_cross_org_ws_and_internal_comment_isolation() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let (org_a, slug_a, admin_a_id, tok_a) =
        create_org_with_admin(&ctx.pool, &app, "t5isoa").await;
    let (org_b, _slug_b, _admin_b_id, tok_b) =
        create_org_with_admin(&ctx.pool, &app, "t5isob").await;

    let (sup_a_id, _sup_a_tok) =
        create_member_and_login(&ctx.pool, &app, org_a, &slug_a, "supa", false).await;
    let (watcher_no_internal_id, watcher_no_internal_tok) =
        create_member_and_login(&ctx.pool, &app, org_a, &slug_a, "watch_basic", false).await;
    let (watcher_priv_id, watcher_priv_tok) =
        create_member_and_login(&ctx.pool, &app, org_a, &slug_a, "watch_priv", false).await;

    send_json(
        &app,
        Method::PUT,
        "/api/v1/admin/org-memberships",
        Some(&tok_a),
        Some(json!({ "items": [{ "user_id": watcher_priv_id, "supervisor_user_id": sup_a_id }] })),
    )
    .await;

    let (_, role_basic) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&tok_a),
        Some(json!({
            "name": "BasicWatcher",
            "role_type": "project",
            "permissions": ["view_project", "view_work_packages"]
        })),
    )
    .await;
    let (_, role_priv) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&tok_a),
        Some(json!({
            "name": "PrivWatcher",
            "role_type": "project",
            "permissions": ["view_project", "view_work_packages", "view_internal_comments"]
        })),
    )
    .await;

    let (_, proj_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&tok_a),
        Some(json!({
            "identifier": format!("t5isoa-{}", Uuid::new_v4().simple().to_string()[..8].to_string()),
            "name": "Iso A",
            "public": false,
            "enabled_modules": ["work_package_tracking"]
        })),
    )
    .await;
    let pid_a = proj_a["id"].as_i64().unwrap();
    send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/memberships"),
        Some(&tok_a),
        Some(json!({ "user_id": watcher_no_internal_id, "role_ids": [role_basic["id"]] })),
    )
    .await;
    send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_a}/memberships"),
        Some(&tok_a),
        Some(json!({ "user_id": watcher_priv_id, "role_ids": [role_priv["id"]] })),
    )
    .await;

    let t_a: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org_a)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_open: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'New', TRUE) RETURNING id",
    )
    .bind(org_a)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let s_done: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_closed) VALUES ($1, 'Done', TRUE) RETURNING id",
    )
    .bind(org_a)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    let (_, wp_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&tok_a),
        Some(json!({ "project_id": pid_a, "type_id": t_a, "status_id": s_open, "subject": "Org A WP" })),
    )
    .await;
    let wp_a_id = wp_a["id"].as_i64().unwrap();

    // Add both watchers to wp_a
    for wid in [watcher_no_internal_id, watcher_priv_id] {
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{wp_a_id}/watchers"),
            Some(&tok_a),
            Some(json!({ "user_id": wid })),
        )
        .await;
    }

    // Create custom action with internal comment
    let (_, ca_internal) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-actions",
        Some(&tok_a),
        Some(json!({
            "name": "InternalNoteAction",
            "actions": { "comment": "CA internal secret", "is_internal": true }
        })),
    )
    .await;
    let ca_id = ca_internal["id"].as_i64().unwrap();

    // T5-SEC-02: Non-admin calling GET /api/v1/custom-actions without work_package_id -> 403
    let (st_unfiltered_ca, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/custom-actions",
        Some(&watcher_no_internal_tok),
        None,
    )
    .await;
    assert_eq!(st_unfiltered_ca, StatusCode::FORBIDDEN);

    // T5-SEC-01: Internal comment via bulk edit & custom action must NOT notify watcher lacking ViewInternalComments
    let (st_bulk_int, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages/bulk",
        Some(&tok_a),
        Some(json!({
            "action": "edit",
            "work_package_ids": [wp_a_id],
            "updates": { "comment": "Bulk internal secret", "is_internal": true }
        })),
    )
    .await;
    assert_eq!(st_bulk_int, StatusCode::OK);

    let (st_ca_int, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_a_id}/custom-actions/{ca_id}/execute"),
        Some(&tok_a),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_ca_int, StatusCode::OK);

    let (_, basic_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&watcher_no_internal_tok),
        None,
    )
    .await;
    let basic_items = basic_notifs["items"].as_array().unwrap();
    assert!(
        basic_items.is_empty(),
        "Watcher without ViewInternalComments must receive 0 internal comment notifications, got: {basic_items:?}"
    );

    let (_, priv_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&watcher_priv_tok),
        None,
    )
    .await;
    let priv_items = priv_notifs["items"].as_array().unwrap();
    assert_eq!(priv_items.len(), 2, "Privileged watcher must receive both internal comment notifications");

    // T5-ISO-01: Cross-org isolation across overview, custom-actions execute, approval-delegations, SCIM, attachments, and WebSocket
    let (st_x_ov, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid_a}/overview"),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(st_x_ov, StatusCode::NOT_FOUND);

    let (st_x_ca, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp_a_id}/custom-actions/{ca_id}/execute"),
        Some(&tok_b),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_x_ca, StatusCode::NOT_FOUND);

    let (st_x_del, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/approval-delegations",
        Some(&tok_b),
        Some(json!({
            "delegator_id": admin_a_id,
            "delegate_id": sup_a_id,
            "valid_from": "2026-01-01T00:00:00Z",
            "valid_until": "2027-01-01T00:00:00Z"
        })),
    )
    .await;
    assert!(
        st_x_del == StatusCode::UNPROCESSABLE_ENTITY || st_x_del == StatusCode::NOT_FOUND,
        "Cross-org delegation must fail, got {st_x_del}"
    );

    // Org B SCIM client querying Org A user ID -> 404
    let scim_raw = format!("oh_scim_t5_{}", Uuid::new_v4().simple());
    let scim_hash = openhelm_auth::hash_scim_token(&scim_raw);
    ScimClientRepo::create(
        &ctx.pool,
        org_b,
        _admin_b_id,
        "OrgB SCIM",
        None,
        &scim_raw[..14],
        &scim_hash,
        true,
    )
    .await
    .unwrap();
    let (st_scim_iso, _) = send_json(
        &app,
        Method::GET,
        &format!("/scim/v2/Users/{sup_a_id}"),
        Some(&scim_raw),
        None,
    )
    .await;
    assert_eq!(st_scim_iso, StatusCode::NOT_FOUND);

    // Live WebSocket cross-org isolation: Org B admin connects to /api/v1/ws/notifications while Org A triggers approval
    send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflow-approval-gates",
        Some(&tok_a),
        Some(json!({
            "type_id": t_a,
            "from_status_id": s_open,
            "to_status_id": s_done,
            "reject_to_status_id": s_open,
            "name": "IsoWsGate",
            "enabled": true,
            "require_comment_on_approve": false,
            "steps": [{ "step_order": 1, "approver_type": "specific_user", "specific_user_id": sup_a_id }]
        })),
    )
    .await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_app = app.clone();
    let srv_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, srv_app).await;
    });

    let (mut ws_b, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{}/api/v1/ws/notifications?token={tok_b}",
        addr.port()
    ))
    .await
    .expect("Org B WS connect");

    let (st_gate_a, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_a_id}"),
        Some(&tok_a),
        Some(json!({ "status_id": s_done })),
    )
    .await;
    assert_eq!(st_gate_a, StatusCode::OK);

    let ws_wait = tokio::time::timeout(std::time::Duration::from_millis(400), async {
        while let Some(Ok(msg)) = ws_b.next().await {
            if matches!(msg, WsMessage::Text(_)) {
                return Some(msg);
            }
        }
        None
    })
    .await;
    assert!(
        ws_wait.is_err() || matches!(ws_wait, Ok(None)),
        "Org B WebSocket must NOT receive Org A approval notifications: {ws_wait:?}"
    );
    srv_handle.abort();

    cleanup_orgs(&ctx.pool, &[org_a, org_b], &ctx.files_dir).await;
}

#[tokio::test]
async fn t5_pdf_02_exp_01_agile_01_and_tc_01_server_checks() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, admin_id, admin_tok) =
        create_org_with_admin(&ctx.pool, &app, "t5misc").await;

    let (user_id, user_tok) =
        create_member_and_login(&ctx.pool, &app, org_id, &org_slug, "tcuser", false).await;

    let (st_role, role) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_tok),
        Some(json!({
            "name": "T5MiscRole",
            "role_type": "project",
            "permissions": [
                "view_project", "view_work_packages", "add_work_packages",
                "edit_work_packages",
                "view_hourly_rates", "view_time_entries"
            ]
        })),
    )
    .await;
    assert_eq!(st_role, StatusCode::CREATED, "role create: {role}");
    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&admin_tok),
        Some(json!({
            "identifier": format!("t5misc-{}", Uuid::new_v4().simple().to_string()[..8].to_string()),
            "name": "T5 Misc Proj",
            "public": false,
            "enabled_modules": ["work_package_tracking", "gantt", "backlogs", "time_and_costs"]
        })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();
    let (st_mem, mem_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/memberships"),
        Some(&admin_tok),
        Some(json!({ "user_id": user_id, "role_ids": [role["id"]] })),
    )
    .await;
    assert_eq!(st_mem, StatusCode::CREATED, "membership create: {mem_body}");

    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();
    let sid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default) VALUES ($1, 'New', TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    // T5-EXP-01: XLSX > 16,384 columns -> 422 ValidationError (not 500)
    let over_cols: String = std::iter::repeat_n("a", 16_385).collect::<Vec<_>>().join(",");
    let (st_xlsx_over, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/exports/work-packages?format=xlsx&project_id={pid}&columns={over_cols}"),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st_xlsx_over, StatusCode::UNPROCESSABLE_ENTITY);

    // T5-AGILE-01 (API): Assigning/moving WPs into a completed sprint -> 422
    let (st_sp_c, sprint_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/sprints"),
        Some(&admin_tok),
        Some(json!({
            "name": "DoneSprint",
            "start_date": "2026-11-01",
            "finish_date": "2026-11-14"
        })),
    )
    .await;
    assert_eq!(st_sp_c, StatusCode::CREATED, "sprint create: {sprint_res}");
    let sprint_id = sprint_res["id"].as_i64().unwrap();
    let (st_sp_start, sp_start_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sprint_id}/start"),
        Some(&admin_tok),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_sp_start, StatusCode::OK, "sprint start: {sp_start_body}");
    let (st_sp_comp, sp_comp_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/sprints/{sprint_id}/complete"),
        Some(&admin_tok),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_sp_comp, StatusCode::OK, "sprint complete: {sp_comp_body}");
    assert_eq!(sp_comp_body["status"], "completed");

    let (_, wp_sprint) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({ "project_id": pid, "type_id": tid, "status_id": sid, "subject": "Backlog WP" })),
    )
    .await;
    let wp_sprint_id = wp_sprint["id"].as_i64().unwrap();

    let (st_move_done_sprint, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/backlog/move"),
        Some(&admin_tok),
        Some(json!({ "work_package_id": wp_sprint_id, "sprint_id": sprint_id })),
    )
    .await;
    assert_eq!(st_move_done_sprint, StatusCode::UNPROCESSABLE_ENTITY);

    let (st_patch_done_sprint, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_sprint_id}"),
        Some(&admin_tok),
        Some(json!({ "sprint_id": sprint_id })),
    )
    .await;
    assert_eq!(st_patch_done_sprint, StatusCode::UNPROCESSABLE_ENTITY);

    // T5-TC-01 (API): Non-admin with view_hourly_rates (without view_own_hourly_rates) sees own global rate
    let (st_hr_c, hr_created) = send_json(
        &app,
        Method::POST,
        "/api/v1/hourly-rates",
        Some(&admin_tok),
        Some(json!({
            "user_id": user_id,
            "project_id": null,
            "valid_from": "2026-01-01",
            "rate": 175.0,
            "currency": "USD"
        })),
    )
    .await;
    assert_eq!(st_hr_c, StatusCode::CREATED, "hr create: {hr_created}");

    let (st_hr_list, hr_list) = send_json(
        &app,
        Method::GET,
        "/api/v1/hourly-rates",
        Some(&user_tok),
        None,
    )
    .await;
    assert_eq!(st_hr_list, StatusCode::OK);
    let arr = hr_list.as_array().unwrap();
    assert!(
        arr.iter().any(|r| r["id"] == hr_created["id"] && r["project_id"].is_null()),
        "User with view_hourly_rates must see own global rate: {hr_list}"
    );

    // T5-PDF-02: 2005 WPs where first 2000 (ordered desc by id) are undated, and 5 earlier WPs are dated
    // Insert 2005 rows directly for speed, ensuring the first 2000 returned by default id DESC sort are undated
    let mut tx = ctx.pool.begin().await.unwrap();
    for i in 1..=2005_i32 {
        let next_id: i64 = sqlx::query_scalar(
            "SELECT nextval(pg_get_serial_sequence('work_packages', 'id'))",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let (sd, dd) = if i <= 5 {
            (
                Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
                Some(chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap()),
            )
        } else {
            (None, None)
        };
        sqlx::query(
            "INSERT INTO work_packages (
                id, org_id, project_id, type_id, status_id, author_id,
                hierarchy_path, subject, start_date, due_date
             ) VALUES ($1, $2, $3, $4, $5, $6, $7::text::ltree, $8, $9, $10)",
        )
        .bind(next_id)
        .bind(org_id)
        .bind(pid)
        .bind(tid)
        .bind(sid)
        .bind(admin_id)
        .bind(next_id.to_string())
        .bind(format!("T5PDF2_{i}"))
        .bind(sd)
        .bind(dd)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let (st_pdf, pdf_bytes) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/exports/gantt?format=pdf&project_id={pid}&mode=week"),
        Some(&admin_tok),
    )
    .await;
    assert_eq!(
        st_pdf,
        StatusCode::OK,
        "Expected 200 OK Gantt PDF even when 2000 undated WPs precede 5 dated WPs: {}",
        String::from_utf8_lossy(&pdf_bytes)
    );
    assert!(pdf_bytes.starts_with(b"%PDF-"));

    cleanup_orgs(&ctx.pool, &[org_id], &ctx.files_dir).await;
}
