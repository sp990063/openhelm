use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use openhelm_auth::TotpService;
use openhelm_core::Permission;
use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, AuthProviderRepo, CreateGroup,
    CreateOrganization, CreateProject, CreateRole, CreateUser, DbConfig, GroupMemberRepo,
    GroupRepo, OrgMembershipRepo, OrganizationRepo, ProjectMembershipRepo, ProjectRbacRepo,
    ProjectRepo, RoleRepo, UpsertOrgMembership, UserCredentialRepo, UserRepo,
};
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use openhelm_server::{build_router, build_router_and_openapi};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn test_db_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
    })
}

fn mock_oidc_url() -> String {
    std::env::var("MOCK_OIDC_URL").unwrap_or_else(|_| "http://localhost:8081/default".to_string())
}

fn mock_ldap_host_port() -> (String, u16) {
    let host = std::env::var("MOCK_LDAP_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("MOCK_LDAP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3890);
    (host, port)
}

struct TestCtx {
    pool: PgPool,
    state: AppState,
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

    let temp_files = std::env::temp_dir().join(format!("openhelm-test-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-test".to_string(),
        jwt_ttl_secs: 3600,
        base_url: "http://localhost:8080".to_string(),
        default_org_id: 1,
        files_dir: temp_files,
        max_attachment_bytes: 10 * 1024 * 1024,
    };
    let state = AppState::new(pool.clone(), cfg).expect("AppState");
    TestCtx { pool, state }
}

async fn create_isolated_org_with_admin(pool: &PgPool) -> (i64, String, i64, String) {
    let suffix = Uuid::new_v4().simple().to_string();
    let slug = format!("org-{suffix}");
    let org = OrganizationRepo::create(
        pool,
        CreateOrganization {
            slug: slug.clone(),
            name: format!("Test Org {suffix}"),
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
    let admin_user = UserRepo::create(
        pool,
        org.id,
        CreateUser {
            login: "orgadmin".into(),
            firstname: "Org".into(),
            lastname: "Admin".into(),
            mail: format!("orgadmin@{slug}.local"),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(pool, org.id, admin_user.id, "argon2id", &hash)
        .await
        .unwrap();

    (org.id, slug, admin_user.id, pw.to_string())
}

async fn cleanup_org(pool: &PgPool, org_id: i64) {
    let _ = sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org_id)
        .execute(pool)
        .await;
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
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(&bytes).to_string())
        })
    };
    (status, val)
}

#[tokio::test]
async fn t2_http_org_id_isolation_and_t10_healthz_and_openapi_audit() {
    let ctx = setup_ctx().await;
    let (app, openapi) = build_router_and_openapi(ctx.state.clone());

    // T10: /healthz returns 200 ok
    let (status, body) = send_json(&app, Method::GET, "/healthz", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["db"], "ok");

    // T10: Out-of-scope audit on OpenAPI JSON
    let openapi_str = serde_json::to_string(&openapi).unwrap().to_lowercase();
    for forbidden in [
        "meeting", "news", "forum", "document", "budget", "storage", "github", "gitlab", "bim",
        "repositor",
    ] {
        assert!(
            !openapi_str.contains(forbidden),
            "OpenAPI JSON unexpectedly contains out-of-scope term '{forbidden}'"
        );
    }

    // T2: Multi-tenant API isolation
    let (org1_id, org1_slug, _, org1_pw) = create_isolated_org_with_admin(&ctx.pool).await;
    let (org2_id, org2_slug, _, org2_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (st1, l1) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": org1_pw, "org_slug": org1_slug })),
    )
    .await;
    assert_eq!(st1, StatusCode::OK);
    let tok1 = l1["access_token"].as_str().unwrap();

    let (st2, l2) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": org2_pw, "org_slug": org2_slug })),
    )
    .await;
    assert_eq!(st2, StatusCode::OK);
    let tok2 = l2["access_token"].as_str().unwrap();

    // Create a group in Org 2
    let (st_g2, g2) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(tok2),
        Some(json!({ "name": "Org2 Secret Group" })),
    )
    .await;
    assert_eq!(st_g2, StatusCode::CREATED);
    let g2_id = g2["id"].as_i64().unwrap();

    // Org 1 admin cannot list, patch, or delete Org 2 group
    let (st_list1, list1) =
        send_json(&app, Method::GET, "/api/v1/admin/groups", Some(tok1), None).await;
    assert_eq!(st_list1, StatusCode::OK);
    assert!(list1["items"].as_array().unwrap().is_empty());

    let (st_patch1, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/groups/{g2_id}"),
        Some(tok1),
        Some(json!({ "name": "Hijacked" })),
    )
    .await;
    assert_eq!(st_patch1, StatusCode::NOT_FOUND);

    let (st_del1, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/admin/groups/{g2_id}"),
        Some(tok1),
        None,
    )
    .await;
    assert_eq!(st_del1, StatusCode::NOT_FOUND);

    // T10: /healthz returns 503 when pool is closed
    ctx.pool.close().await;
    let (st_down, body_down) = send_json(&app, Method::GET, "/healthz", None, None).await;
    assert_eq!(st_down, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body_down["status"], "degraded");
    assert_eq!(body_down["db"], "error");

    // Reconnect to cleanup
    let cleanup_pool = create_pool(&DbConfig::from_url(test_db_url())).await.unwrap();
    cleanup_org(&cleanup_pool, org1_id).await;
    cleanup_org(&cleanup_pool, org2_id).await;
}

#[tokio::test]
async fn t3_local_auth_bcrypt_argon2_logout_and_locked_enforcement() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    // Default org admin bootstrap login works
    let (st_adm, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "admin", "password": openhelm_db::bootstrap::DEFAULT_ADMIN_PASSWORD })),
    )
    .await;
    assert_eq!(st_adm, StatusCode::OK);
    assert!(adm_login["access_token"].as_str().is_some());

    let (org_id, org_slug, _, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;
    let (_, adm_res) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let admin_tok = adm_res["access_token"].as_str().unwrap();

    // Legacy $2b$ bcrypt user
    let legacy_u = UserRepo::create(
        &ctx.pool,
        org_id,
        CreateUser {
            login: "legacy_bob".into(),
            firstname: "Bob".into(),
            lastname: "Legacy".into(),
            mail: "bob@legacy.test".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let legacy_hash = bcrypt::hash("OldOpPassword!", 4).unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_id, legacy_u.id, "bcrypt", &legacy_hash)
        .await
        .unwrap();

    let (st_leg, leg_res) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "legacy_bob", "password": "OldOpPassword!", "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_leg, StatusCode::OK);
    let leg_tok = leg_res["access_token"].as_str().unwrap().to_string();

    // Logout revokes JWT
    let (st_out, _) = send_json(&app, Method::POST, "/api/v1/auth/logout", Some(&leg_tok), None).await;
    assert_eq!(st_out, StatusCode::NO_CONTENT);

    let (st_me_after, _) = send_json(&app, Method::GET, "/api/v1/auth/me", Some(&leg_tok), None).await;
    assert_eq!(st_me_after, StatusCode::UNAUTHORIZED);

    // New user created via Admin API stores Argon2id hash
    let (st_new, new_u) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/users",
        Some(admin_tok),
        Some(json!({
            "login": "argon_carol",
            "email": "carol@openhelm.test",
            "firstname": "Carol",
            "lastname": "Argon",
            "password": "NewArgonPassword1!"
        })),
    )
    .await;
    assert_eq!(st_new, StatusCode::CREATED);
    let carol_id = new_u["id"].as_i64().unwrap();
    let cred = UserCredentialRepo::get_active_for_user(&ctx.pool, org_id, carol_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cred.algorithm, "argon2id");
    assert!(cred.password_hash.starts_with("$argon2id$"));

    // Wrong password -> 401
    let (st_bad, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "argon_carol", "password": "WrongPassword", "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_bad, StatusCode::UNAUTHORIZED);

    // Lock user -> 403 AccountNotActive
    let (st_lock, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{carol_id}"),
        Some(admin_tok),
        Some(json!({ "status": "locked" })),
    )
    .await;
    assert_eq!(st_lock, StatusCode::OK);

    let (st_locked_login, locked_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "argon_carol", "password": "NewArgonPassword1!", "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_locked_login, StatusCode::FORBIDDEN);
    assert_eq!(locked_body["code"], "ACCOUNT_NOT_ACTIVE");

    cleanup_org(&ctx.pool, org_id).await;
}

#[tokio::test]
async fn t4_totp_2fa_lifecycle_and_t5_pat_lifecycle() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, _, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (_, login_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let tok = login_body["access_token"].as_str().unwrap().to_string();

    // T4: TOTP setup
    let (st_setup, setup_body) =
        send_json(&app, Method::POST, "/api/v1/auth/totp/setup", Some(&tok), None).await;
    assert_eq!(st_setup, StatusCode::OK);
    let secret = setup_body["secret_base32"].as_str().unwrap().to_string();
    assert!(setup_body["otpauth_url"]
        .as_str()
        .unwrap()
        .starts_with("otpauth://totp/"));

    let totp_svc = TotpService::new("OpenHelm");
    let step_now = chrono::Utc::now().timestamp().div_euclid(30);
    let code = totp_svc
        .generate_code_for_step(&secret, "orgadmin", step_now)
        .unwrap();

    // TOTP verify activates 2FA
    let (st_verify, verify_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/totp/verify",
        Some(&tok),
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(st_verify, StatusCode::OK);
    assert_eq!(verify_body["totp_enabled"], true);

    // Second /totp/verify when already active -> 409 Conflict
    let (st_verify_dup, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/totp/verify",
        Some(&tok),
        Some(json!({ "code": code })),
    )
    .await;
    assert_eq!(st_verify_dup, StatusCode::CONFLICT);

    // Enrollment verification code MUST NOT be replayable on immediate login -> 401 INVALID_TOTP_CODE
    let (st_replay_enroll, replay_enroll_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "totp_code": code, "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_replay_enroll, StatusCode::UNAUTHORIZED);
    assert_eq!(replay_enroll_body["code"], "INVALID_TOTP_CODE");

    // Login without totp_code -> 401 TOTP_REQUIRED with totp_required: true
    let (st_req, req_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_req, StatusCode::UNAUTHORIZED);
    assert_eq!(req_body["error"], "TOTP_REQUIRED");
    assert_eq!(req_body["code"], "TOTP_REQUIRED");
    assert_eq!(req_body["totp_required"], true);

    // Login with wrong totp_code -> 401 INVALID_TOTP_CODE
    let (st_wrong, wrong_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "totp_code": "000000", "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_wrong, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_body["code"], "INVALID_TOTP_CODE");

    // Login with valid non-replayed step (step_now + 1 within +/-1 skew window) -> 200 OK
    let code2 = totp_svc
        .generate_code_for_step(&secret, "orgadmin", step_now + 1)
        .unwrap();
    let (st_ok, ok_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "totp_code": code2, "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK);
    assert!(ok_body["access_token"].as_str().is_some());

    // Replaying code2 on login -> 401 INVALID_TOTP_CODE
    let (st_replay2, replay2_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "totp_code": code2, "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_replay2, StatusCode::UNAUTHORIZED);
    assert_eq!(replay2_body["code"], "INVALID_TOTP_CODE");

    // Disable TOTP without verification (None or {}) -> 401 Unauthorized and totp_enabled stays true
    let (st_dis_none, _) =
        send_json(&app, Method::DELETE, "/api/v1/auth/totp", Some(&tok), None).await;
    assert_eq!(st_dis_none, StatusCode::UNAUTHORIZED);
    let (st_dis_empty, _) = send_json(
        &app,
        Method::DELETE,
        "/api/v1/auth/totp",
        Some(&tok),
        Some(json!({})),
    )
    .await;
    assert_eq!(st_dis_empty, StatusCode::UNAUTHORIZED);
    let (st_dis_wrong_pw, _) = send_json(
        &app,
        Method::DELETE,
        "/api/v1/auth/totp",
        Some(&tok),
        Some(json!({ "current_password": "WrongPassword!" })),
    )
    .await;
    assert_eq!(st_dis_wrong_pw, StatusCode::UNAUTHORIZED);
    let (_, me_still_totp) =
        send_json(&app, Method::GET, "/api/v1/auth/me", Some(&tok), None).await;
    assert_eq!(me_still_totp["totp_enabled"], true);

    // T5: PAT create -> scope enforcement -> list -> revoke
    let (st_ro_c, ro_c) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&tok),
        Some(json!({ "name": "ReadOnlyToken", "scopes": ["read_only"] })),
    )
    .await;
    assert_eq!(st_ro_c, StatusCode::CREATED);
    let ro_pat = ro_c["plaintext_token"].as_str().unwrap().to_string();

    // read_only PAT: GET /me -> 200, admin GET/POST -> 403, token/TOTP mutations -> 403
    let (st_ro_me, ro_me) =
        send_json(&app, Method::GET, "/api/v1/auth/me", Some(&ro_pat), None).await;
    assert_eq!(st_ro_me, StatusCode::OK);
    assert_eq!(ro_me["auth_method"], "pat");

    let (st_ro_adm_get, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/admin/users",
        Some(&ro_pat),
        None,
    )
    .await;
    assert_eq!(st_ro_adm_get, StatusCode::FORBIDDEN);

    let (st_ro_grp, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&ro_pat),
        Some(json!({ "name": "BlockedByReadOnlyPAT" })),
    )
    .await;
    assert_eq!(st_ro_grp, StatusCode::FORBIDDEN);

    let (st_ro_totp_del, _) = send_json(
        &app,
        Method::DELETE,
        "/api/v1/auth/totp",
        Some(&ro_pat),
        Some(json!({ "current_password": admin_pw })),
    )
    .await;
    assert_eq!(st_ro_totp_del, StatusCode::FORBIDDEN);

    // api-scoped PAT cannot access /admin/* or mint/revoke tokens or disable TOTP
    let (st_pat_c, pat_c) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&tok),
        Some(json!({ "name": "CI Token", "scopes": ["api"] })),
    )
    .await;
    assert_eq!(st_pat_c, StatusCode::CREATED);
    let plaintext_pat = pat_c["plaintext_token"].as_str().unwrap().to_string();
    assert!(plaintext_pat.starts_with("oh_pat_"));
    let pat_id = pat_c["token"]["id"].as_i64().unwrap();

    let (st_api_adm, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&plaintext_pat),
        Some(json!({ "name": "BlockedByApiPAT" })),
    )
    .await;
    assert_eq!(st_api_adm, StatusCode::FORBIDDEN);

    let (st_api_mint, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&plaintext_pat),
        Some(json!({ "name": "BlockedMint", "scopes": ["*"] })),
    )
    .await;
    assert_eq!(st_api_mint, StatusCode::FORBIDDEN);

    let (st_api_totp_del, _) = send_json(
        &app,
        Method::DELETE,
        "/api/v1/auth/totp",
        Some(&plaintext_pat),
        Some(json!({ "current_password": admin_pw })),
    )
    .await;
    assert_eq!(st_api_totp_del, StatusCode::FORBIDDEN);

    // admin-scoped PAT can call /admin/*, but still cannot mint tokens or disable TOTP without '*'
    let (st_adm_pat_c, adm_pat_c) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&tok),
        Some(json!({ "name": "AdminPAT", "scopes": ["admin"] })),
    )
    .await;
    assert_eq!(st_adm_pat_c, StatusCode::CREATED);
    let adm_pat = adm_pat_c["plaintext_token"].as_str().unwrap().to_string();
    let (st_adm_pat_grp, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&adm_pat),
        Some(json!({ "name": "CreatedByAdminPAT" })),
    )
    .await;
    assert_eq!(st_adm_pat_grp, StatusCode::CREATED);
    let (st_adm_pat_totp_del, _) = send_json(
        &app,
        Method::DELETE,
        "/api/v1/auth/totp",
        Some(&adm_pat),
        Some(json!({ "current_password": admin_pw })),
    )
    .await;
    assert_eq!(st_adm_pat_totp_del, StatusCode::FORBIDDEN);

    // Wildcard '*' PAT can mint and revoke tokens
    let (st_star_c, star_c) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&tok),
        Some(json!({ "name": "StarPAT", "scopes": ["*"] })),
    )
    .await;
    assert_eq!(st_star_c, StatusCode::CREATED);
    let star_pat = star_c["plaintext_token"].as_str().unwrap().to_string();

    let (st_star_mint, star_mint) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/tokens",
        Some(&star_pat),
        Some(json!({ "name": "TempByStar", "scopes": ["read"] })),
    )
    .await;
    assert_eq!(st_star_mint, StatusCode::CREATED);
    let temp_id = star_mint["token"]["id"].as_i64().unwrap();

    let (st_api_del_tok, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/auth/tokens/{temp_id}"),
        Some(&plaintext_pat),
        None,
    )
    .await;
    assert_eq!(st_api_del_tok, StatusCode::FORBIDDEN);

    let (st_star_del_tok, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/auth/tokens/{temp_id}"),
        Some(&star_pat),
        None,
    )
    .await;
    assert_eq!(st_star_del_tok, StatusCode::NO_CONTENT);

    // Disable TOTP with valid current_password -> 204
    let (st_dis, _) = send_json(
        &app,
        Method::DELETE,
        "/api/v1/auth/totp",
        Some(&tok),
        Some(json!({ "current_password": admin_pw })),
    )
    .await;
    assert_eq!(st_dis, StatusCode::NO_CONTENT);

    // Login again without totp_code -> 200 OK
    let (st_post_dis, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_post_dis, StatusCode::OK);

    let (st_pat_l, pat_l) =
        send_json(&app, Method::GET, "/api/v1/auth/tokens", Some(&tok), None).await;
    assert_eq!(st_pat_l, StatusCode::OK);
    let pat_list_str = pat_l.to_string();
    assert!(!pat_list_str.contains(&plaintext_pat));
    assert!(!pat_list_str.contains("token_hash"));

    let (st_pat_me, pat_me) =
        send_json(&app, Method::GET, "/api/v1/auth/me", Some(&plaintext_pat), None).await;
    assert_eq!(st_pat_me, StatusCode::OK);
    assert_eq!(pat_me["auth_method"], "pat");

    let (st_pat_d, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/auth/tokens/{pat_id}"),
        Some(&tok),
        None,
    )
    .await;
    assert_eq!(st_pat_d, StatusCode::NO_CONTENT);

    let (st_pat_revoked, _) =
        send_json(&app, Method::GET, "/api/v1/auth/me", Some(&plaintext_pat), None).await;
    assert_eq!(st_pat_revoked, StatusCode::UNAUTHORIZED);

    cleanup_org(&ctx.pool, org_id).await;
}

#[tokio::test]
async fn t6_oidc_pkce_jwks_and_t8_local_governance_immutability() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, admin_id, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (_, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let adm_tok = adm_login["access_token"].as_str().unwrap();

    // Pre-create local user `oidc_alice` with local group, supervisor, department, and role
    let alice = UserRepo::create(
        &ctx.pool,
        org_id,
        CreateUser {
            login: "oidc_alice".into(),
            firstname: "Alice".into(),
            lastname: "Local".into(),
            mail: "oidc_alice@openhelm.local".into(),
            admin: false,
            status: "active".into(),
            language: "zh-HK".into(),
        },
    )
    .await
    .unwrap();
    let local_group = GroupRepo::create(
        &ctx.pool,
        org_id,
        CreateGroup {
            name: "Local Engineering".into(),
            description: Some("Must not be overwritten by OIDC".into()),
            organizational_unit: false,
            parent_id: None,
        },
    )
    .await
    .unwrap();
    GroupMemberRepo::add_members(&ctx.pool, org_id, local_group.id, &[alice.id])
        .await
        .unwrap();
    OrgMembershipRepo::batch_upsert_tx(
        &ctx.pool,
        org_id,
        &[UpsertOrgMembership {
            user_id: alice.id,
            supervisor_user_id: Some(Some(admin_id)),
            department: Some(Some("Platform".into())),
            job_title: Some(Some("Staff Engineer".into())),
            employee_code: Some(Some("EMP-001".into())),
        }],
    )
    .await
    .unwrap();
    let local_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org_id,
        CreateRole {
            name: "Local Reviewer".into(),
            role_type: "project".into(),
            position: 1,
        },
        &["view_project".into(), "approve_work_packages".into()],
    )
    .await
    .unwrap();

    // Bind Alice to a local private project with `local_role` and snapshot RBAC state before logins
    let local_project = ProjectRepo::create(
        &ctx.pool,
        org_id,
        CreateProject {
            identifier: "oidc-rbac-guard".into(),
            name: "OIDC RBAC Guard".into(),
            description: None,
            public: false,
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
    let local_membership = ProjectMembershipRepo::create(
        &ctx.pool,
        org_id,
        local_project.id,
        Some(alice.id),
        None,
        &[local_role.id],
    )
    .await
    .unwrap();
    let perms_before = ProjectRbacRepo::effective_permissions(
        &ctx.pool,
        org_id,
        local_project.id,
        local_project.public,
        alice.id,
    )
    .await
    .unwrap();
    assert!(perms_before.contains(Permission::ViewProject));
    assert!(perms_before.contains(Permission::ApproveWorkPackages));

    // Register OIDC provider pointing at Docker mock-oauth2-server
    let oidc_issuer = mock_oidc_url();
    let (st_prov, prov_created) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/auth-providers",
        Some(adm_tok),
        Some(json!({
            "provider_type": "oidc",
            "slug": "mock-oidc",
            "display_name": "Mock OIDC",
            "enabled": true,
            "options": {
                "issuer_url": oidc_issuer,
                "client_id": "openhelm-client",
                "client_secret": "openhelm-secret",
                "scopes": ["openid", "profile", "email"]
            }
        })),
    )
    .await;
    assert_eq!(st_prov, StatusCode::CREATED);
    let prov_id = prov_created["id"].as_i64().unwrap();

    // PATCH auth-provider with masked "***" secret preserves existing secret in DB
    let (st_prov_patch, prov_patched) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/auth-providers/{prov_id}"),
        Some(adm_tok),
        Some(json!({
            "display_name": "Mock OIDC Updated",
            "options": {
                "issuer_url": oidc_issuer,
                "client_id": "openhelm-client",
                "client_secret": "***",
                "scopes": ["openid", "profile", "email"]
            }
        })),
    )
    .await;
    assert_eq!(st_prov_patch, StatusCode::OK);
    assert_eq!(prov_patched["display_name"], "Mock OIDC Updated");
    assert_eq!(prov_patched["options"]["client_secret"], "***");
    let raw_prov = AuthProviderRepo::get_by_id(&ctx.pool, org_id, prov_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(raw_prov.options["client_secret"], "openhelm-secret");

    // PATCH auth-provider omitting `client_secret` also preserves existing secret in DB
    let (st_prov_omit, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/auth-providers/{prov_id}"),
        Some(adm_tok),
        Some(json!({
            "options": {
                "issuer_url": oidc_issuer,
                "client_id": "openhelm-client",
                "scopes": ["openid", "profile", "email"]
            }
        })),
    )
    .await;
    assert_eq!(st_prov_omit, StatusCode::OK);
    let raw_prov2 = AuthProviderRepo::get_by_id(&ctx.pool, org_id, prov_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(raw_prov2.options["client_secret"], "openhelm-secret");

    // Relative '/' redirect_uri resolves against base_url when mode=json
    let (st_rel_redir, rel_redir_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/auth/oidc/mock-oidc/login?org_slug={org_slug}&redirect_uri=%2Fauth%2Foidc%2Fcallback&mode=json"),
        None,
        None,
    )
    .await;
    assert_eq!(st_rel_redir, StatusCode::OK);
    assert!(rel_redir_body["authorization_url"]
        .as_str()
        .unwrap()
        .contains("redirect_uri=http%3A%2F%2Flocalhost%3A8080%2Fauth%2Foidc%2Fcallback"));

    // External/open-redirect redirect_uri must be rejected with 422
    for bad_redir in [
        "https%3A%2F%2Fevil.attacker.test%2Fsteal",
        "%2F%2Fevil.attacker.test%2Fsteal",
    ] {
        let (st_evil, _) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/auth/oidc/mock-oidc/login?org_slug={org_slug}&redirect_uri={bad_redir}"),
            None,
            None,
        )
        .await;
        assert_eq!(st_evil, StatusCode::UNPROCESSABLE_ENTITY);
    }

    // Step 1: GET /api/v1/auth/oidc/mock-oidc/login -> 302 redirect with PKCE S256 & state
    let req_start = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "/api/v1/auth/oidc/mock-oidc/login?org_slug={org_slug}"
        ))
        .body(Body::empty())
        .unwrap();
    let resp_start = app.clone().oneshot(req_start).await.unwrap();
    assert_eq!(resp_start.status(), StatusCode::TEMPORARY_REDIRECT);
    let location = resp_start
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(location.contains("code_challenge_method=S256"));
    assert!(location.contains("state="));

    // Step 2: Follow authorization URL against mock-oauth2-server (redirect disabled) to obtain code
    // mock-oauth2-server with interactiveLogin=true renders a login form OR supports POST to the authorize URL
    let http = openidconnect::reqwest::ClientBuilder::new()
        .redirect(openidconnect::reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let auth_resp = http
        .post(&location)
        .form(&[("username", "oidc_alice")])
        .send()
        .await
        .expect("POST to mock-oidc authorize endpoint");
    assert!(
        auth_resp.status().is_redirection(),
        "Expected redirect from mock-oidc, got {}",
        auth_resp.status()
    );
    let cb_loc = auth_resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    let parsed_cb = openidconnect::url::Url::parse(cb_loc).unwrap();
    let code = parsed_cb
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.to_string())
        .expect("OIDC code in callback redirect");
    let state_param = parsed_cb
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.to_string())
        .expect("OIDC state in callback redirect");

    // Step 3: Invalid state must be rejected
    let (st_bad_state, _) = send_json(
        &app,
        Method::GET,
        &format!(
            "/api/v1/auth/oidc/mock-oidc/callback?code={code}&state=tampered_state&org_slug={org_slug}"
        ),
        None,
        None,
    )
    .await;
    assert_eq!(st_bad_state, StatusCode::UNAUTHORIZED);

    // Step 4: Valid callback WITHOUT `?org_slug=` resolves non-default org_id from oidc_auth_states
    let (st_cb, cb_body) = send_json(
        &app,
        Method::GET,
        &format!(
            "/api/v1/auth/oidc/mock-oidc/callback?code={code}&state={state_param}"
        ),
        None,
        None,
    )
    .await;
    assert_eq!(st_cb, StatusCode::OK, "OIDC callback failed: {cb_body}");
    assert_eq!(cb_body["user"]["login"], "oidc_alice");
    assert_eq!(cb_body["user"]["org_id"], org_id);
    assert_eq!(cb_body["user"]["is_admin"], false);

    // Step 5: Repeat full OIDC login a 2nd time to prove repeated IdP sync never mutates local governance
    let req_start2 = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "/api/v1/auth/oidc/mock-oidc/login?org_slug={org_slug}"
        ))
        .body(Body::empty())
        .unwrap();
    let resp_start2 = app.clone().oneshot(req_start2).await.unwrap();
    assert_eq!(resp_start2.status(), StatusCode::TEMPORARY_REDIRECT);
    let loc2 = resp_start2
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let auth_resp2 = http
        .post(&loc2)
        .form(&[("username", "oidc_alice")])
        .send()
        .await
        .expect("2nd POST to mock-oidc authorize endpoint");
    assert!(auth_resp2.status().is_redirection());
    let cb_loc2 = auth_resp2
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    let parsed_cb2 = openidconnect::url::Url::parse(cb_loc2).unwrap();
    let code2 = parsed_cb2
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.to_string())
        .unwrap();
    let state2 = parsed_cb2
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.to_string())
        .unwrap();
    let (st_cb2, cb_body2) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/auth/oidc/mock-oidc/callback?code={code2}&state={state2}"),
        None,
        None,
    )
    .await;
    assert_eq!(st_cb2, StatusCode::OK, "2nd OIDC callback failed: {cb_body2}");

    // T8: Verify local groups, group_members, org_memberships, roles, project_memberships & effective_permissions are 100% intact
    let groups_after = GroupMemberRepo::list_group_ids_for_user(&ctx.pool, org_id, alice.id)
        .await
        .unwrap();
    assert_eq!(groups_after, vec![local_group.id]);

    let all_groups = GroupRepo::list(&ctx.pool, org_id, None, Default::default())
        .await
        .unwrap();
    assert_eq!(all_groups.items.len(), 1);
    assert_eq!(all_groups.items[0].name, "Local Engineering");
    assert!(all_groups
        .items
        .iter()
        .all(|g| g.name != "ext_oidc_should_be_ignored"));

    let om_after = OrgMembershipRepo::get_by_user_id(&ctx.pool, org_id, alice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(om_after.supervisor_user_id, Some(admin_id));
    assert_eq!(om_after.department.as_deref(), Some("Platform"));
    assert_eq!(om_after.job_title.as_deref(), Some("Staff Engineer"));
    assert_eq!(om_after.employee_code.as_deref(), Some("EMP-001"));

    let roles_after = RoleRepo::list(&ctx.pool, org_id).await.unwrap();
    assert_eq!(roles_after.len(), 1);
    assert_eq!(roles_after[0].id, local_role.id);

    let memberships_after =
        ProjectMembershipRepo::list_for_project(&ctx.pool, org_id, local_project.id)
            .await
            .unwrap();
    assert_eq!(memberships_after.len(), 1);
    assert_eq!(memberships_after[0].id, local_membership.id);
    assert_eq!(memberships_after[0].roles.len(), 1);
    assert_eq!(memberships_after[0].roles[0].role_id, local_role.id);

    let perms_after = ProjectRbacRepo::effective_permissions(
        &ctx.pool,
        org_id,
        local_project.id,
        local_project.public,
        alice.id,
    )
    .await
    .unwrap();
    let perms_set = |ps: &openhelm_core::PermissionSet| -> std::collections::BTreeSet<String> {
        let v = serde_json::to_value(ps).unwrap();
        serde_json::from_value(v["permissions"].clone()).unwrap()
    };
    assert_eq!(perms_set(&perms_after), perms_set(&perms_before));

    cleanup_org(&ctx.pool, org_id).await;
}

#[tokio::test]
async fn t7_ldap_bind_filter_and_t8_local_governance_immutability() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, admin_id, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (_, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let adm_tok = adm_login["access_token"].as_str().unwrap();

    // Pre-create local user `ldap_alice` with local group & supervisor
    let alice = UserRepo::create(
        &ctx.pool,
        org_id,
        CreateUser {
            login: "ldap_alice".into(),
            firstname: "Alice".into(),
            lastname: "Local".into(),
            mail: "alice@openhelm.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    let local_group = GroupRepo::create(
        &ctx.pool,
        org_id,
        CreateGroup {
            name: "Local Security".into(),
            description: None,
            organizational_unit: false,
            parent_id: None,
        },
    )
    .await
    .unwrap();
    GroupMemberRepo::add_members(&ctx.pool, org_id, local_group.id, &[alice.id])
        .await
        .unwrap();
    OrgMembershipRepo::batch_upsert_tx(
        &ctx.pool,
        org_id,
        &[UpsertOrgMembership {
            user_id: alice.id,
            supervisor_user_id: Some(Some(admin_id)),
            department: Some(Some("SecOps".into())),
            job_title: Some(Some("Lead".into())),
            employee_code: None,
        }],
    )
    .await
    .unwrap();
    let local_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org_id,
        CreateRole {
            name: "Local SecOps Reviewer".into(),
            role_type: "project".into(),
            position: 1,
        },
        &["view_project".into(), "approve_work_packages".into()],
    )
    .await
    .unwrap();
    let local_project = ProjectRepo::create(
        &ctx.pool,
        org_id,
        CreateProject {
            identifier: "ldap-rbac-guard".into(),
            name: "LDAP RBAC Guard".into(),
            description: None,
            public: false,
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
    let local_membership = ProjectMembershipRepo::create(
        &ctx.pool,
        org_id,
        local_project.id,
        Some(alice.id),
        None,
        &[local_role.id],
    )
    .await
    .unwrap();
    let perms_before = ProjectRbacRepo::effective_permissions(
        &ctx.pool,
        org_id,
        local_project.id,
        local_project.public,
        alice.id,
    )
    .await
    .unwrap();
    assert!(perms_before.contains(Permission::ViewProject));
    assert!(perms_before.contains(Permission::ApproveWorkPackages));

    // Configure LDAP provider pointing at Docker lldap (seeded with ldap_alice in ext_ad_admins)
    let (ldap_host, ldap_port) = mock_ldap_host_port();
    let (st_prov, prov_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/auth-providers",
        Some(adm_tok),
        Some(json!({
            "provider_type": "ldap",
            "slug": "corp-ldap",
            "display_name": "Corp LDAP",
            "enabled": true,
            "options": {
                "host": ldap_host,
                "port": ldap_port,
                "tls_mode": "plain",
                "verify_peer": false,
                "bind_dn": "uid=admin,ou=people,dc=openhelm,dc=local",
                "account_password": "openhelm_ldap_admin",
                "base_dn": "dc=openhelm,dc=local",
                "user_filter": "(uid={login})",
                "attr_login": "uid",
                "attr_firstname": "givenName",
                "attr_lastname": "sn",
                "attr_mail": "mail",
                "onthefly_register": true
            }
        })),
    )
    .await;
    assert_eq!(st_prov, StatusCode::CREATED);
    // Secret must be masked on response
    assert_eq!(prov_body["options"]["account_password"], "***");

    // Valid LDAP bind succeeds
    let (st_ldap_ok, ldap_ok) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/ldap/login",
        None,
        Some(json!({
            "login": "ldap_alice",
            "password": "Password123!",
            "provider_slug": "corp-ldap",
            "org_slug": org_slug
        })),
    )
    .await;
    assert_eq!(st_ldap_ok, StatusCode::OK, "LDAP login failed: {ldap_ok}");
    assert_eq!(ldap_ok["user"]["login"], "ldap_alice");
    assert_eq!(ldap_ok["user"]["is_admin"], false);

    // Wrong password -> 401
    let (st_ldap_bad, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/ldap/login",
        None,
        Some(json!({
            "login": "ldap_alice",
            "password": "WrongPassword!",
            "provider_slug": "corp-ldap",
            "org_slug": org_slug
        })),
    )
    .await;
    assert_eq!(st_ldap_bad, StatusCode::UNAUTHORIZED);

    // On-the-fly registration for ldap_bob -> creates user in `users` ONLY, zero groups/org_memberships
    let (st_bob, bob_res) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/ldap/login",
        None,
        Some(json!({
            "login": "ldap_bob",
            "password": "Password123!",
            "provider_slug": "corp-ldap",
            "org_slug": org_slug
        })),
    )
    .await;
    assert_eq!(st_bob, StatusCode::OK, "LDAP bob failed: {bob_res}");
    let bob_id = bob_res["user"]["id"].as_i64().unwrap();
    assert!(GroupMemberRepo::list_group_ids_for_user(&ctx.pool, org_id, bob_id)
        .await
        .unwrap()
        .is_empty());

    // Repeat logins for both ldap_alice and ldap_bob to verify repeated LDAP bind/sync preserves local RBAC
    let (st_alice2, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/ldap/login",
        None,
        Some(json!({
            "login": "ldap_alice",
            "password": "Password123!",
            "provider_slug": "corp-ldap",
            "org_slug": org_slug
        })),
    )
    .await;
    assert_eq!(st_alice2, StatusCode::OK);
    let (st_bob2, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/ldap/login",
        None,
        Some(json!({
            "login": "ldap_bob",
            "password": "Password123!",
            "provider_slug": "corp-ldap",
            "org_slug": org_slug
        })),
    )
    .await;
    assert_eq!(st_bob2, StatusCode::OK);

    // T8: Alice's local group, org_membership, roles, project_memberships & effective_permissions remain 100% untouched (ext_ad_admins/ext_ad_eng NOT created!)
    let groups_after = GroupMemberRepo::list_group_ids_for_user(&ctx.pool, org_id, alice.id)
        .await
        .unwrap();
    assert_eq!(groups_after, vec![local_group.id]);
    let all_groups = GroupRepo::list(&ctx.pool, org_id, None, Default::default())
        .await
        .unwrap();
    assert_eq!(all_groups.items.len(), 1);
    assert!(all_groups
        .items
        .iter()
        .all(|g| g.name != "ext_ad_admins" && g.name != "ext_ad_eng"));

    assert!(OrgMembershipRepo::get_by_user_id(&ctx.pool, org_id, bob_id)
        .await
        .unwrap()
        .is_none());

    let om_after = OrgMembershipRepo::get_by_user_id(&ctx.pool, org_id, alice.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(om_after.supervisor_user_id, Some(admin_id));
    assert_eq!(om_after.department.as_deref(), Some("SecOps"));
    assert_eq!(om_after.job_title.as_deref(), Some("Lead"));

    let roles_after = RoleRepo::list(&ctx.pool, org_id).await.unwrap();
    assert_eq!(roles_after.len(), 1);
    assert_eq!(roles_after[0].id, local_role.id);

    let memberships_after =
        ProjectMembershipRepo::list_for_project(&ctx.pool, org_id, local_project.id)
            .await
            .unwrap();
    assert_eq!(memberships_after.len(), 1);
    assert_eq!(memberships_after[0].id, local_membership.id);
    assert_eq!(memberships_after[0].roles.len(), 1);
    assert_eq!(memberships_after[0].roles[0].role_id, local_role.id);

    let perms_after = ProjectRbacRepo::effective_permissions(
        &ctx.pool,
        org_id,
        local_project.id,
        local_project.public,
        alice.id,
    )
    .await
    .unwrap();
    let perms_set = |ps: &openhelm_core::PermissionSet| -> std::collections::BTreeSet<String> {
        let v = serde_json::to_value(ps).unwrap();
        serde_json::from_value(v["permissions"].clone()).unwrap()
    };
    assert_eq!(perms_set(&perms_after), perms_set(&perms_before));

    cleanup_org(&ctx.pool, org_id).await;
}

#[tokio::test]
async fn t9_admin_crud_rbac_org_memberships_csv_cycle_and_gates() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, admin_id, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (_, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let adm_tok = adm_login["access_token"].as_str().unwrap().to_string();

    // Create 3 regular users: alice, bob, carol
    let mut user_ids = Vec::new();
    for uname in ["alice", "bob", "carol"] {
        let (st, u) = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/users",
            Some(&adm_tok),
            Some(json!({
                "login": uname,
                "email": format!("{uname}@test.local"),
                "firstname": uname,
                "lastname": "User",
                "password": "UserPass123!"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        user_ids.push(u["id"].as_i64().unwrap());
    }
    let (alice_id, bob_id, carol_id) = (user_ids[0], user_ids[1], user_ids[2]);

    // Non-admin calling /api/v1/admin/* receives 403 Forbidden
    let (_, alice_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "alice", "password": "UserPass123!", "org_slug": org_slug })),
    )
    .await;
    let alice_tok = alice_login["access_token"].as_str().unwrap();
    let (st_forbid, _) =
        send_json(&app, Method::GET, "/api/v1/admin/users", Some(alice_tok), None).await;
    assert_eq!(st_forbid, StatusCode::FORBIDDEN);

    // Groups + Group Members
    let (st_g, g) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&adm_tok),
        Some(json!({ "name": "R&D" })),
    )
    .await;
    assert_eq!(st_g, StatusCode::CREATED);
    let gid = g["id"].as_i64().unwrap();
    let (st_gm, gms) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/admin/groups/{gid}/members"),
        Some(&adm_tok),
        Some(json!({ "user_ids": [alice_id, bob_id] })),
    )
    .await;
    assert_eq!(st_gm, StatusCode::OK);
    assert_eq!(gms.as_array().unwrap().len(), 2);

    // PUT /admin/org-memberships batch upsert
    let (st_om_put, om_put) = send_json(
        &app,
        Method::PUT,
        "/api/v1/admin/org-memberships",
        Some(&adm_tok),
        Some(json!({
            "items": [
                { "user_id": alice_id, "department": "Eng", "supervisor_user_id": bob_id },
                { "user_id": bob_id, "department": "Eng", "supervisor_user_id": admin_id }
            ]
        })),
    )
    .await;
    assert_eq!(st_om_put, StatusCode::OK);
    assert_eq!(om_put["total_rows"], 2);

    // CSV Import — Valid CSV
    let valid_csv = "login,department,job_title,supervisor_login\ncarol,QA,QA Lead,bob\n";
    let req_csv_ok = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/admin/org-memberships/import-csv")
        .header(header::AUTHORIZATION, format!("Bearer {adm_tok}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(valid_csv))
        .unwrap();
    let resp_csv_ok = app.clone().oneshot(req_csv_ok).await.unwrap();
    assert_eq!(resp_csv_ok.status(), StatusCode::OK);

    // CSV Import — 3-node cycle (alice -> bob -> carol -> alice) must reject 422 with 0 DB changes
    let cycle_csv = "login,department,supervisor_login\nalice,Eng,bob\nbob,Eng,carol\ncarol,Eng,alice\n";
    let req_csv_cyc = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/admin/org-memberships/import-csv")
        .header(header::AUTHORIZATION, format!("Bearer {adm_tok}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(cycle_csv))
        .unwrap();
    let resp_csv_cyc = app.clone().oneshot(req_csv_cyc).await.unwrap();
    assert_eq!(resp_csv_cyc.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Verify Carol's supervisor is still Bob (atomic rollback)
    let carol_om = OrgMembershipRepo::get_by_user_id(&ctx.pool, org_id, carol_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(carol_om.supervisor_user_id, Some(bob_id));

    // CSV Import — Unknown user must reject 422
    let unknown_csv = "login,department,supervisor_login\nghost_user,Eng,bob\n";
    let req_csv_unk = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/admin/org-memberships/import-csv")
        .header(header::AUTHORIZATION, format!("Bearer {adm_tok}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(unknown_csv))
        .unwrap();
    let resp_csv_unk = app.clone().oneshot(req_csv_unk).await.unwrap();
    assert_eq!(resp_csv_unk.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // CSV Import — Blank `supervisor_user_id` + populated `supervisor_login` resolves supervisor instead of clearing
    let fallback_csv = "login,supervisor_user_id,supervisor_login\nalice,,carol\n";
    let req_csv_fb = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/admin/org-memberships/import-csv")
        .header(header::AUTHORIZATION, format!("Bearer {adm_tok}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(fallback_csv))
        .unwrap();
    let resp_csv_fb = app.clone().oneshot(req_csv_fb).await.unwrap();
    assert_eq!(resp_csv_fb.status(), StatusCode::OK);
    let alice_om = OrgMembershipRepo::get_by_user_id(&ctx.pool, org_id, alice_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(alice_om.supervisor_user_id, Some(carol_id));

    // PATCH /admin/users/{id} with empty password fails 422 atomically with 0 profile mutation
    let carol_before = UserRepo::get_by_id(&ctx.pool, org_id, carol_id)
        .await
        .unwrap()
        .unwrap();
    let (st_u_bad_pw, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{carol_id}"),
        Some(&adm_tok),
        Some(json!({ "firstname": "ShouldNotMutate", "password": "" })),
    )
    .await;
    assert_eq!(st_u_bad_pw, StatusCode::UNPROCESSABLE_ENTITY);
    let carol_after = UserRepo::get_by_id(&ctx.pool, org_id, carol_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(carol_after.firstname, carol_before.firstname);

    // Approval Delegations
    let (st_del, del_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/approval-delegations",
        Some(&adm_tok),
        Some(json!({
            "delegator_id": bob_id,
            "delegate_id": carol_id,
            "valid_from": "2026-12-01T00:00:00Z",
            "valid_until": "2026-12-31T23:59:59Z",
            "reason": "Annual leave"
        })),
    )
    .await;
    assert_eq!(st_del, StatusCode::CREATED);
    assert!(del_body["id"].as_i64().is_some());

    // Roles, Types, Statuses, Priorities, Custom Fields, Workflows, Workflow Approval Gates
    let (st_role, role) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&adm_tok),
        Some(json!({ "name": "Dev", "permissions": ["view_project", "edit_work_packages"] })),
    )
    .await;
    assert_eq!(st_role, StatusCode::CREATED);
    let role_id = role["id"].as_i64().unwrap();

    let (st_type, wp_type) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/types",
        Some(&adm_tok),
        Some(json!({ "name": "Task", "is_default": true })),
    )
    .await;
    assert_eq!(st_type, StatusCode::CREATED);
    let type_id = wp_type["id"].as_i64().unwrap();

    let (_, s_new) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&adm_tok),
        Some(json!({ "name": "New", "category": "to_do", "is_default": true })),
    )
    .await;
    let (_, s_pending) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&adm_tok),
        Some(json!({ "name": "Pending", "category": "in_progress" })),
    )
    .await;
    let (_, s_closed) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&adm_tok),
        Some(json!({ "name": "Closed", "category": "closed", "is_closed": true })),
    )
    .await;
    let (s_new_id, s_pend_id, s_closed_id) = (
        s_new["id"].as_i64().unwrap(),
        s_pending["id"].as_i64().unwrap(),
        s_closed["id"].as_i64().unwrap(),
    );

    let (st_prio, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/priorities",
        Some(&adm_tok),
        Some(json!({ "name": "Urgent", "is_default": false })),
    )
    .await;
    assert_eq!(st_prio, StatusCode::CREATED);

    let (st_cf, cf) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&adm_tok),
        Some(json!({
            "name": "Severity",
            "field_format": "list",
            "options": [{ "value": "S1", "is_default": true }, { "value": "S2" }]
        })),
    )
    .await;
    assert_eq!(st_cf, StatusCode::CREATED);
    assert_eq!(cf["options"].as_array().unwrap().len(), 2);

    let (st_wf, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflows",
        Some(&adm_tok),
        Some(json!({
            "type_id": type_id,
            "role_id": role_id,
            "transitions": [{ "old_status_id": s_new_id, "new_status_id": s_closed_id }]
        })),
    )
    .await;
    assert_eq!(st_wf, StatusCode::CREATED);

    let (st_gate, gate) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflow-approval-gates",
        Some(&adm_tok),
        Some(json!({
            "type_id": type_id,
            "from_status_id": s_pend_id,
            "to_status_id": s_closed_id,
            "reject_to_status_id": s_new_id,
            "name": "Two-level Signoff",
            "steps": [
                { "step_order": 1, "approver_type": "submitter_supervisor" },
                { "step_order": 2, "approver_type": "project_role", "role_id": role_id }
            ]
        })),
    )
    .await;
    assert_eq!(st_gate, StatusCode::CREATED);
    assert_eq!(gate["steps"].as_array().unwrap().len(), 2);

    cleanup_org(&ctx.pool, org_id).await;
}

#[tokio::test]
async fn t_m2_1_providers_me_language_and_spa_fallback() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, admin_id, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (_, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let adm_tok = adm_login["access_token"].as_str().unwrap().to_string();

    // Create 1 enabled OIDC provider (with client_secret) and 1 disabled LDAP provider
    let (st1, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/auth-providers",
        Some(&adm_tok),
        Some(json!({
            "provider_type": "oidc",
            "slug": "corp-sso",
            "display_name": "Corp SSO",
            "enabled": true,
            "options": {
                "issuer_url": "https://idp.example.com",
                "client_id": "cid-1",
                "client_secret": "super-secret"
            }
        })),
    )
    .await;
    assert_eq!(st1, StatusCode::CREATED);

    let (st2, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/auth-providers",
        Some(&adm_tok),
        Some(json!({
            "provider_type": "ldap",
            "slug": "disabled-ldap",
            "display_name": "Disabled LDAP",
            "enabled": false,
            "options": { "host": "localhost", "base_dn": "dc=example,dc=com" }
        })),
    )
    .await;
    assert_eq!(st2, StatusCode::CREATED);

    // Public GET /api/v1/auth/providers without Authorization header (passing X-OpenHelm-Org)
    let req_prov = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/auth/providers")
        .header("X-OpenHelm-Org", org_id.to_string())
        .body(Body::empty())
        .unwrap();
    let resp_prov = app.clone().oneshot(req_prov).await.unwrap();
    assert_eq!(resp_prov.status(), StatusCode::OK);
    let prov_bytes = resp_prov.into_body().collect().await.unwrap().to_bytes();
    let provs: Vec<Value> = serde_json::from_slice(&prov_bytes).unwrap();
    assert_eq!(provs.len(), 1);
    assert_eq!(provs[0]["slug"], "corp-sso");
    assert_eq!(provs[0]["provider_type"], "oidc");
    assert_eq!(provs[0]["display_name"], "Corp SSO");
    assert!(provs[0].get("options").is_none());

    // PATCH /api/v1/auth/me updates language and rejects unsupported tags
    let (st_me_ok, me_body) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/auth/me",
        Some(&adm_tok),
        Some(json!({ "language": "zh-HK" })),
    )
    .await;
    assert_eq!(st_me_ok, StatusCode::OK);
    assert_eq!(me_body["id"], admin_id);
    assert_eq!(me_body["language"], "zh-HK");

    let (st_me_bad, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/auth/me",
        Some(&adm_tok),
        Some(json!({ "language": "zz-NOPE" })),
    )
    .await;
    assert_eq!(st_me_bad, StatusCode::UNPROCESSABLE_ENTITY);

    // Unknown /api/* paths return 404 JSON even if SPA dir exists
    let tmp_dir = std::env::temp_dir().join(format!("openhelm_spa_test_{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::write(tmp_dir.join("index.html"), "<html><title>OpenHelm</title></html>").unwrap();
    std::env::set_var("OPENHELM_FRONTEND_DIR", &tmp_dir);
    let app_with_spa = build_router(ctx.state.clone());
    std::env::remove_var("OPENHELM_FRONTEND_DIR");

    let (st_api_404, body_api_404) = send_json(
        &app_with_spa,
        Method::GET,
        "/api/v1/does-not-exist",
        None,
        None,
    )
    .await;
    assert_eq!(st_api_404, StatusCode::NOT_FOUND);
    assert_eq!(body_api_404["code"], "NOT_FOUND");

    let (st_nested_404, body_nested_404) = send_json(
        &app_with_spa,
        Method::GET,
        "/api/v1/auth/does-not-exist",
        None,
        None,
    )
    .await;
    assert_eq!(st_nested_404, StatusCode::NOT_FOUND);
    assert_eq!(body_nested_404["code"], "NOT_FOUND");

    let req_spa = Request::builder()
        .method(Method::GET)
        .uri("/login")
        .body(Body::empty())
        .unwrap();
    let resp_spa = app_with_spa.clone().oneshot(req_spa).await.unwrap();
    assert_eq!(resp_spa.status(), StatusCode::OK);
    let spa_bytes = resp_spa.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&spa_bytes).contains("OpenHelm"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
    cleanup_org(&ctx.pool, org_id).await;
}

#[tokio::test]
async fn t_m2_2_non_admin_metadata_directory_and_project_my_permissions() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let (org_id, org_slug, _admin_id, admin_pw) = create_isolated_org_with_admin(&ctx.pool).await;

    let (_, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": admin_pw, "org_slug": org_slug })),
    )
    .await;
    let adm_tok = adm_login["access_token"].as_str().unwrap().to_string();

    // Create a non-admin member user, a group, a role, metadata, and a project
    let member_pw = "MemberPass123!";
    let (st_u, member_user) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/users",
        Some(&adm_tok),
        Some(json!({
            "login": "member1",
            "email": format!("member1@{org_slug}.local"),
            "firstname": "Member",
            "lastname": "One",
            "password": member_pw,
            "is_admin": false
        })),
    )
    .await;
    assert_eq!(st_u, StatusCode::CREATED);
    let member_id = member_user["id"].as_i64().unwrap();

    let (st_g, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&adm_tok),
        Some(json!({ "name": "Dev Team", "description": "Engineering" })),
    )
    .await;
    assert_eq!(st_g, StatusCode::CREATED);

    let (_, role) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&adm_tok),
        Some(json!({
            "name": "Project Viewer",
            "permissions": ["view_project", "view_work_packages", "add_work_package_notes"]
        })),
    )
    .await;
    let role_id = role["id"].as_i64().unwrap();

    let (_, wp_type) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/types",
        Some(&adm_tok),
        Some(json!({ "name": "Feature", "is_default": true })),
    )
    .await;
    let type_id = wp_type["id"].as_i64().unwrap();

    let (_, s1) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&adm_tok),
        Some(json!({ "name": "Open", "category": "to_do", "is_default": true })),
    )
    .await;
    let (_, s2) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&adm_tok),
        Some(json!({ "name": "Done", "category": "closed", "is_closed": true })),
    )
    .await;
    let (s1_id, s2_id) = (s1["id"].as_i64().unwrap(), s2["id"].as_i64().unwrap());

    let _ = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/priorities",
        Some(&adm_tok),
        Some(json!({ "name": "Normal", "is_default": true })),
    )
    .await;

    let _ = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&adm_tok),
        Some(json!({ "name": "Impact", "field_format": "string" })),
    )
    .await;

    let _ = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflows",
        Some(&adm_tok),
        Some(json!({
            "type_id": type_id,
            "role_id": role_id,
            "transitions": [{ "old_status_id": s1_id, "new_status_id": s2_id }]
        })),
    )
    .await;

    let _ = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workflow-approval-gates",
        Some(&adm_tok),
        Some(json!({
            "type_id": type_id,
            "from_status_id": s1_id,
            "to_status_id": s2_id,
            "reject_to_status_id": s1_id,
            "name": "Viewer Gate",
            "steps": [{ "step_order": 1, "approver_type": "submitter_supervisor" }]
        })),
    )
    .await;

    let (st_proj, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&adm_tok),
        Some(json!({ "identifier": "m22-perm-proj", "name": "M2.2 Perm Project" })),
    )
    .await;
    assert_eq!(st_proj, StatusCode::CREATED);
    let proj_id = proj["id"].as_i64().unwrap();

    let (st_mem, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{proj_id}/memberships"),
        Some(&adm_tok),
        Some(json!({ "user_id": member_id, "role_ids": [role_id] })),
    )
    .await;
    assert_eq!(st_mem, StatusCode::CREATED);

    // Log in as non-admin member1
    let (_, mem_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "member1", "password": member_pw, "org_slug": org_slug })),
    )
    .await;
    let mem_tok = mem_login["access_token"].as_str().unwrap().to_string();

    // Non-admin AuthUser gets 200 on all read-only metadata & directory endpoints
    for path in [
        "/api/v1/types",
        "/api/v1/statuses",
        "/api/v1/priorities",
        "/api/v1/custom-fields",
        "/api/v1/roles",
        "/api/v1/workflows",
        "/api/v1/workflow-approval-gates",
    ] {
        let (st, body) = send_json(&app, Method::GET, path, Some(&mem_tok), None).await;
        assert_eq!(st, StatusCode::OK, "expected 200 on {path}");
        assert!(!body.as_array().unwrap().is_empty(), "expected non-empty {path}");
    }

    let (st_users, users_body) =
        send_json(&app, Method::GET, "/api/v1/users", Some(&mem_tok), None).await;
    assert_eq!(st_users, StatusCode::OK);
    let user_items = users_body["items"].as_array().unwrap();
    assert!(user_items.iter().any(|u| u["login"] == "member1"));
    assert!(user_items[0].get("email").is_none());
    assert!(user_items[0].get("password_hash").is_none());
    assert!(user_items[0].get("totp_secret").is_none());

    let (st_groups, groups_body) =
        send_json(&app, Method::GET, "/api/v1/groups", Some(&mem_tok), None).await;
    assert_eq!(st_groups, StatusCode::OK);
    assert!(groups_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["name"] == "Dev Team"));

    // Non-admin AuthUser still gets 403 on all /api/v1/admin/* endpoints
    for admin_path in [
        "/api/v1/admin/types",
        "/api/v1/admin/statuses",
        "/api/v1/admin/priorities",
        "/api/v1/admin/custom-fields",
        "/api/v1/admin/roles",
        "/api/v1/admin/workflows",
        "/api/v1/admin/workflow-approval-gates",
        "/api/v1/admin/users",
        "/api/v1/admin/groups",
    ] {
        let (st, _) = send_json(&app, Method::GET, admin_path, Some(&mem_tok), None).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "expected 403 on {admin_path}");
    }

    // Effective project permissions endpoint
    let (st_mp, mp_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{proj_id}/my-permissions"),
        Some(&mem_tok),
        None,
    )
    .await;
    assert_eq!(st_mp, StatusCode::OK);
    assert_eq!(mp_body["project_id"], proj_id);
    assert_eq!(mp_body["is_admin"], false);
    let perms: Vec<&str> = mp_body["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(perms.contains(&"view_project"));
    assert!(perms.contains(&"view_work_packages"));
    assert!(perms.contains(&"add_work_package_notes"));
    assert!(!perms.contains(&"edit_work_packages"));

    // Admin gets is_admin = true and full permissions
    let (st_adm_mp, adm_mp_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{proj_id}/my-permissions"),
        Some(&adm_tok),
        None,
    )
    .await;
    assert_eq!(st_adm_mp, StatusCode::OK);
    assert_eq!(adm_mp_body["is_admin"], true);
    assert!(adm_mp_body["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "edit_work_packages"));

    // Non-admin directory ?q= must not probe user emails
    let (st_mail_probe, mail_probe_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/users?q=member1@{org_slug}.local"),
        Some(&mem_tok),
        None,
    )
    .await;
    assert_eq!(st_mail_probe, StatusCode::OK);
    assert!(
        mail_probe_body["items"].as_array().unwrap().is_empty(),
        "non-admin directory search must not match email addresses"
    );

    // Cross-org isolation: Org B cannot see Org A types, users, groups, or my-permissions
    let (org_b_id, org_b_slug, _adm_b_id, adm_b_pw) = create_isolated_org_with_admin(&ctx.pool).await;
    let (_, adm_b_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "orgadmin", "password": adm_b_pw, "org_slug": org_b_slug })),
    )
    .await;
    let adm_b_tok = adm_b_login["access_token"].as_str().unwrap().to_string();

    let (st_b_types, b_types) =
        send_json(&app, Method::GET, "/api/v1/types", Some(&adm_b_tok), None).await;
    assert_eq!(st_b_types, StatusCode::OK);
    assert!(
        !b_types
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"].as_i64() == Some(type_id)),
        "Org B must not see Org A types"
    );

    let (st_b_users, b_users) =
        send_json(&app, Method::GET, "/api/v1/users", Some(&adm_b_tok), None).await;
    assert_eq!(st_b_users, StatusCode::OK);
    assert!(
        !b_users["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["login"] == "member1"),
        "Org B must not see Org A users"
    );

    let (st_b_groups, b_groups) =
        send_json(&app, Method::GET, "/api/v1/groups", Some(&adm_b_tok), None).await;
    assert_eq!(st_b_groups, StatusCode::OK);
    assert!(
        !b_groups["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["name"] == "Dev Team"),
        "Org B must not see Org A groups"
    );

    let (st_b_mp, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{proj_id}/my-permissions"),
        Some(&adm_b_tok),
        None,
    )
    .await;
    assert_eq!(
        st_b_mp,
        StatusCode::NOT_FOUND,
        "Org B must receive 404 on Org A project my-permissions"
    );

    cleanup_org(&ctx.pool, org_b_id).await;
    cleanup_org(&ctx.pool, org_id).await;
}
