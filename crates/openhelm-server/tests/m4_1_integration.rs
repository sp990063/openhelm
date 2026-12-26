use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use openhelm_auth::password::hash_password_argon2;
use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, CreateOrganization, CreateProject,
    CreateRole, CreateUser, DbConfig, OrganizationRepo, ProjectMembershipRepo, ProjectRepo,
    RoleRepo, UserCredentialRepo, UserRepo,
};
use openhelm_server::build_router;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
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
        std::env::temp_dir().join(format!("openhelm-m41-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-m41-test".to_string(),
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

async fn send_bytes(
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

async fn upload_multipart(
    app: &axum::Router,
    uri: &str,
    token: &str,
    filename: &str,
    bytes: &[u8],
) -> (StatusCode, Value) {
    let boundary = "----OpenHelmM41Boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: text/plain\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let resp_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let val = if resp_bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&resp_bytes).unwrap_or(Value::Null)
    };
    (status, val)
}

async fn cleanup_orgs(pool: &PgPool, org_ids: &[i64], files_dir: &PathBuf) {
    let _ = sqlx::query("DELETE FROM organizations WHERE id = ANY($1)")
        .bind(org_ids)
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

async fn seed_wp_type_and_statuses(pool: &PgPool, org_id: i64) -> (i64, i64, i64) {
    let tid: i64 = sqlx::query_scalar(
        "INSERT INTO wp_types (org_id, name, is_default) VALUES ($1, 'Task', TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let sid_new: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'New', TRUE, FALSE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let sid_done: i64 = sqlx::query_scalar(
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Approved', FALSE, TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (tid, sid_new, sid_done)
}

#[tokio::test]
async fn m4_1_wiki_tree_redirects_macros_diff_and_attachments() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_a_slug = format!("m41-wiki-a-{suffix}");
    let org_b_slug = format!("m41-wiki-b-{suffix}");

    let org_a = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_a_slug.clone(),
            name: "M4.1 Wiki Org A".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let org_b = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_b_slug.clone(),
            name: "M4.1 Wiki Org B".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("TestPass123!".into()).await.unwrap();
    let admin_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "wiki_admin".into(),
            firstname: "Wiki".into(),
            lastname: "Admin".into(),
            mail: "wiki_admin@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, admin_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let member_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "wiki_member".into(),
            firstname: "Wiki".into(),
            lastname: "Member".into(),
            mail: "wiki_member@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, member_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let outsider_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "wiki_outsider".into(),
            firstname: "Wiki".into(),
            lastname: "Outsider".into(),
            mail: "wiki_outsider@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, outsider_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let admin_b = UserRepo::create(
        &ctx.pool,
        org_b.id,
        CreateUser {
            login: "wiki_admin_b".into(),
            firstname: "WikiB".into(),
            lastname: "Admin".into(),
            mail: "wiki_admin_b@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_b.id, admin_b.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let (tid_a, sid_a, _) = seed_wp_type_and_statuses(&ctx.pool, org_a.id).await;
    let (tid_b, sid_b, _) = seed_wp_type_and_statuses(&ctx.pool, org_b.id).await;

    let member_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org_a.id,
        CreateRole {
            name: "WikiEditor".into(),
            role_type: "project".into(),
            position: 1,
        },
        &[
            "view_project".into(),
            "view_work_packages".into(),
            "add_work_packages".into(),
            "view_wiki_pages".into(),
            "edit_wiki_pages".into(),
            "add_attachments".into(),
        ],
    )
    .await
    .unwrap();

    let proj_a = ProjectRepo::create(
        &ctx.pool,
        org_a.id,
        CreateProject {
            identifier: "alpha-wiki".into(),
            name: "Alpha Wiki".into(),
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
    ProjectMembershipRepo::create(
        &ctx.pool,
        org_a.id,
        proj_a.id,
        Some(member_a.id),
        None,
        &[member_role.id],
    )
    .await
    .unwrap();

    let proj_b = ProjectRepo::create(
        &ctx.pool,
        org_a.id,
        CreateProject {
            identifier: "secret-proj".into(),
            name: "Secret Project".into(),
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

    let proj_org_b = ProjectRepo::create(
        &ctx.pool,
        org_b.id,
        CreateProject {
            identifier: "orgb-proj".into(),
            name: "Org B Proj".into(),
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

    let admin_a_tok = login_user(&app, &org_a_slug, "wiki_admin", "TestPass123!").await;
    let member_a_tok = login_user(&app, &org_a_slug, "wiki_member", "TestPass123!").await;
    let outsider_a_tok = login_user(&app, &org_a_slug, "wiki_outsider", "TestPass123!").await;
    let admin_b_tok = login_user(&app, &org_b_slug, "wiki_admin_b", "TestPass123!").await;

    // Create WPs: wp_a (visible to member), wp_b (secret in org_a), wp_c (org_b)
    let (st, wp_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_a_tok),
        Some(json!({
            "project_id": proj_a.id,
            "type_id": tid_a,
            "status_id": sid_a,
            "subject": "Public Wiki Macro Target"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp_a_id = wp_a["id"].as_i64().unwrap();

    let (st, wp_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_a_tok),
        Some(json!({
            "project_id": proj_b.id,
            "type_id": tid_a,
            "status_id": sid_a,
            "subject": "CONFIDENTIAL SECRET SUBJECT"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp_b_id = wp_b["id"].as_i64().unwrap();

    let (st, wp_c) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_b_tok),
        Some(json!({
            "project_id": proj_org_b.id,
            "type_id": tid_b,
            "status_id": sid_b,
            "subject": "CROSS TENANT SECRET"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let wp_c_id = wp_c["id"].as_i64().unwrap();

    // Create parent and child wiki pages
    let (st, root_page) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{}/wiki/pages", proj_a.identifier),
        Some(&member_a_tok),
        Some(json!({
            "title": "Architecture Overview",
            "slug": "old-slug",
            "content": format!("Line 1\nRefs: #{wp_a_id}, #{wp_b_id}, #{wp_c_id}, #999999\nLine 3"),
            "comment": "Initial draft"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "create wiki page: {root_page}");
    let root_id = root_page["id"].as_i64().unwrap();

    // Duplicate slug -> 409 Conflict
    let (st_dup, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{}/wiki/pages", proj_a.identifier),
        Some(&member_a_tok),
        Some(json!({
            "title": "Duplicate",
            "slug": "old-slug",
            "content": "Dup"
        })),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CONFLICT);

    let (st, child_page) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{}/wiki/pages", proj_a.identifier),
        Some(&member_a_tok),
        Some(json!({
            "title": "Child Spec",
            "parent_id": root_id,
            "content": "Child details"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let child_id = child_page["id"].as_i64().unwrap();

    // Cycle check: setting root's parent to child -> 422
    let (st_cycle, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/wiki-pages/{root_id}"),
        Some(&member_a_tok),
        Some(json!({
            "parent_id": child_id,
            "lock_version": root_page["lock_version"]
        })),
    )
    .await;
    assert_eq!(st_cycle, StatusCode::UNPROCESSABLE_ENTITY);

    // Update content & rename slug -> new-slug
    let (st, updated) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/wiki-pages/{root_id}"),
        Some(&member_a_tok),
        Some(json!({
            "slug": "new-slug",
            "content": format!("Line 1\nRefs: #{wp_a_id}, #{wp_b_id}, #{wp_c_id}, #999999\nLine 3 edited\nLine 4"),
            "comment": "Updated & renamed",
            "lock_version": root_page["lock_version"]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "update wiki page: {updated}");
    assert_eq!(updated["version"], 2);
    assert_eq!(updated["slug"], "new-slug");

    // Verify macro resolution RBAC: #wp_a accessible=true, #wp_b/#wp_c/#999999 accessible=false
    let refs = updated["work_package_refs"].as_array().unwrap();
    let ref_a = refs.iter().find(|r| r["id"] == wp_a_id).unwrap();
    assert_eq!(ref_a["accessible"], true);
    assert_eq!(ref_a["subject"], "Public Wiki Macro Target");
    for hidden_id in [wp_b_id, wp_c_id, 999999] {
        let r = refs.iter().find(|r| r["id"] == hidden_id).unwrap();
        assert_eq!(r["accessible"], false);
        assert!(r["subject"].is_null());
    }

    // Verify redirect from old-slug
    let (st, redir_page) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{}/wiki/pages/old-slug", proj_a.identifier),
        Some(&member_a_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(redir_page["slug"], "new-slug");
    assert_eq!(redir_page["redirected_from"], "old-slug");

    // Verify revisions & diff
    let (st, revs) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/wiki-pages/{root_id}/revisions"),
        Some(&member_a_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(revs.as_array().unwrap().len(), 2);

    let (st, diff) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/wiki-pages/{root_id}/diff?from=1&to=2"),
        Some(&member_a_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(diff["additions"], 2);
    assert_eq!(diff["deletions"], 1);
    assert!(diff["unified_diff"].as_str().unwrap().contains("+Line 4"));

    // Protected page guard: admin protects child page, member cannot edit it
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/wiki-pages/{child_id}"),
        Some(&admin_a_tok),
        Some(json!({ "protected": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st_prot, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/wiki-pages/{child_id}"),
        Some(&member_a_tok),
        Some(json!({ "content": "Hacked" })),
    )
    .await;
    assert_eq!(st_prot, StatusCode::FORBIDDEN);

    // Attachment upload + SHA-256 + IDOR check
    let payload = b"wiki attachment sha256 payload";
    let expected_sha = hex::encode(Sha256::digest(payload));
    let (st, att) = upload_multipart(
        &app,
        &format!("/api/v1/wiki-pages/{root_id}/attachments"),
        &member_a_tok,
        "notes.txt",
        payload,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "upload wiki att: {att}");
    assert_eq!(att["sha256"], expected_sha);
    let att_id = att["id"].as_i64().unwrap();

    // Member can download
    let (st_dl, dl_bytes) = send_bytes(
        &app,
        Method::GET,
        &format!("/api/v1/attachments/{att_id}/download"),
        Some(&member_a_tok),
    )
    .await;
    assert_eq!(st_dl, StatusCode::OK);
    assert_eq!(dl_bytes, payload);

    // Outsider in same org cannot download (403 Forbidden)
    let (st_out, _) = send_bytes(
        &app,
        Method::GET,
        &format!("/api/v1/attachments/{att_id}/download"),
        Some(&outsider_a_tok),
    )
    .await;
    assert_eq!(st_out, StatusCode::FORBIDDEN);

    // Org B admin cannot download (404 NotFound)
    let (st_orgb, _) = send_bytes(
        &app,
        Method::GET,
        &format!("/api/v1/attachments/{att_id}/download"),
        Some(&admin_b_tok),
    )
    .await;
    assert_eq!(st_orgb, StatusCode::NOT_FOUND);

    // Disabling wiki module blocks both wiki pages and attachment download (403)
    let (st_mod, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{}/modules", proj_a.id),
        Some(&admin_a_tok),
        Some(json!({ "enabled_modules": ["work_package_tracking"] })),
    )
    .await;
    assert_eq!(st_mod, StatusCode::OK);

    let (st_dl_disabled, _) = send_bytes(
        &app,
        Method::GET,
        &format!("/api/v1/attachments/{att_id}/download"),
        Some(&member_a_tok),
    )
    .await;
    assert_eq!(st_dl_disabled, StatusCode::FORBIDDEN);

    let (st_wiki_disabled, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{}/wiki/pages", proj_a.identifier),
        Some(&member_a_tok),
        None,
    )
    .await;
    assert_eq!(st_wiki_disabled, StatusCode::FORBIDDEN);

    cleanup_orgs(&ctx.pool, &[org_a.id, org_b.id], &ctx.files_dir).await;
}

#[tokio::test]
async fn m4_1_time_costs_effective_rates_activities_and_rbac() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_slug = format!("m41-tc-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_slug.clone(),
            name: "M4.1 TimeCosts Org".into(),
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
            login: "tc_admin".into(),
            firstname: "TC".into(),
            lastname: "Admin".into(),
            mail: "tc_admin@test.local".into(),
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

    let worker = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "tc_worker".into(),
            firstname: "TC".into(),
            lastname: "Worker".into(),
            mail: "tc_worker@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, worker.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let reader = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "tc_reader".into(),
            firstname: "TC".into(),
            lastname: "Reader".into(),
            mail: "tc_reader@test.local".into(),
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

    let (tid, sid, _) = seed_wp_type_and_statuses(&ctx.pool, org.id).await;

    let worker_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org.id,
        CreateRole {
            name: "TimeWorker".into(),
            role_type: "project".into(),
            position: 1,
        },
        &[
            "view_project".into(),
            "view_work_packages".into(),
            "view_time_entries".into(),
            "log_time".into(),
            "edit_own_time_entries".into(),
            "view_cost_entries".into(),
            "log_costs".into(),
            "edit_own_cost_entries".into(),
            "view_own_hourly_rates".into(),
            "view_cost_rates".into(),
        ],
    )
    .await
    .unwrap();

    // Reader has NO rate viewing permissions
    let reader_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org.id,
        CreateRole {
            name: "TimeReader".into(),
            role_type: "project".into(),
            position: 2,
        },
        &[
            "view_project".into(),
            "view_work_packages".into(),
            "view_time_entries".into(),
            "view_cost_entries".into(),
        ],
    )
    .await
    .unwrap();

    let proj_a = ProjectRepo::create(
        &ctx.pool,
        org.id,
        CreateProject {
            identifier: "tc-proj-a".into(),
            name: "TC Proj A".into(),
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
    let proj_b = ProjectRepo::create(
        &ctx.pool,
        org.id,
        CreateProject {
            identifier: "tc-proj-b".into(),
            name: "TC Proj B".into(),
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

    for pid in [proj_a.id, proj_b.id] {
        ProjectMembershipRepo::create(&ctx.pool, org.id, pid, Some(worker.id), None, &[worker_role.id])
            .await
            .unwrap();
        ProjectMembershipRepo::create(&ctx.pool, org.id, pid, Some(reader.id), None, &[reader_role.id])
            .await
            .unwrap();
    }

    let admin_tok = login_user(&app, &org_slug, "tc_admin", "TestPass123!").await;
    let worker_tok = login_user(&app, &org_slug, "tc_worker", "TestPass123!").await;
    let reader_tok = login_user(&app, &org_slug, "tc_reader", "TestPass123!").await;

    // Create WP in proj_a and WP in proj_b
    let (_, wp_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({ "project_id": proj_a.id, "type_id": tid, "status_id": sid, "subject": "WP A" })),
    )
    .await;
    let wp_a_id = wp_a["id"].as_i64().unwrap();
    let (_, wp_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({ "project_id": proj_b.id, "type_id": tid, "status_id": sid, "subject": "WP B" })),
    )
    .await;
    let wp_b_id = wp_b["id"].as_i64().unwrap();

    // Activities: list, disable one on proj_a, add project activity
    let (st, acts) = send_json(&app, Method::GET, "/api/v1/activities", Some(&worker_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let act_list = acts.as_array().unwrap();
    assert!(act_list.len() >= 5);
    let dev_act_id = act_list[0]["id"].as_i64().unwrap();
    let disabled_act_id = act_list[1]["id"].as_i64().unwrap();

    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{}/activities", proj_a.identifier),
        Some(&admin_tok),
        Some(json!({
            "activities": [
                { "activity_id": dev_act_id, "active": true, "is_default": true },
                { "activity_id": disabled_act_id, "active": false }
            ]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Logging time with disabled activity -> 422
    let (st_dis_act, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_a.id,
            "activity_id": disabled_act_id,
            "hours": 1.0,
            "spent_on": "2026-02-15"
        })),
    )
    .await;
    assert_eq!(st_dis_act, StatusCode::UNPROCESSABLE_ENTITY);

    // Cross-project WP ID -> 422
    let (st_cross_wp, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_a.id,
            "work_package_id": wp_b_id,
            "activity_id": dev_act_id,
            "hours": 1.0,
            "spent_on": "2026-02-15"
        })),
    )
    .await;
    assert_eq!(st_cross_wp, StatusCode::UNPROCESSABLE_ENTITY);

    // Hourly rates: global for worker (100 @ 2026-01-01, 120 @ 2026-06-01), proj_a override (150 @ 2026-03-01)
    for body in [
        json!({ "user_id": worker.id, "valid_from": "2026-01-01", "rate": 100.0, "currency": "USD" }),
        json!({ "user_id": worker.id, "valid_from": "2026-06-01", "rate": 120.0, "currency": "USD" }),
        json!({ "user_id": worker.id, "project_id": proj_a.id, "valid_from": "2026-03-01", "rate": 150.0, "currency": "USD" }),
    ] {
        let (st, _) = send_json(&app, Method::POST, "/api/v1/hourly-rates", Some(&admin_tok), Some(body)).await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // Cost type + effective rates (10.0 @ 2026-01-01, 15.0 @ 2026-06-01)
    let (st, ct) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-types",
        Some(&admin_tok),
        Some(json!({
            "name": "Compute Node",
            "unit": "hour",
            "unit_plural": "hours",
            "is_default": true,
            "rate": 10.0,
            "valid_from": "2026-01-01",
            "currency": "USD"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ct_id = ct["id"].as_i64().unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/cost-types/{ct_id}/rates"),
        Some(&admin_tok),
        Some(json!({ "valid_from": "2026-06-01", "rate": 15.0, "currency": "USD" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Log 3 time entries for worker
    let (st, te1) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_a.id,
            "work_package_id": wp_a_id,
            "activity_id": dev_act_id,
            "hours": 2.0,
            "spent_on": "2026-02-15",
            "comments": "Feb work"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(te1["effective_hourly_rate"], 100.0);
    assert_eq!(te1["computed_cost"], 200.0);

    let (st, te2) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_a.id,
            "work_package_id": wp_a_id,
            "activity_id": dev_act_id,
            "hours": 2.0,
            "spent_on": "2026-04-01",
            "comments": "Apr override"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(te2["effective_hourly_rate"], 150.0);
    assert_eq!(te2["computed_cost"], 300.0);

    let (st, te3) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_b.id,
            "work_package_id": wp_b_id,
            "activity_id": dev_act_id,
            "hours": 1.0,
            "spent_on": "2026-07-01",
            "comments": "Jul global"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(te3["effective_hourly_rate"], 120.0);
    assert_eq!(te3["computed_cost"], 120.0);

    // Log 2 cost entries
    let (st, ce1) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_a.id,
            "cost_type_id": ct_id,
            "units": 3.0,
            "spent_on": "2026-02-15"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(ce1["computed_cost"], 30.0);

    let (st, ce2) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_b.id,
            "cost_type_id": ct_id,
            "units": 2.0,
            "spent_on": "2026-07-01"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(ce2["computed_cost"], 30.0);

    // Timer start -> stop
    let (st, timer) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&worker_tok),
        Some(json!({
            "project_id": proj_a.id,
            "activity_id": dev_act_id,
            "ongoing": true,
            "spent_on": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(timer["ongoing"], true);
    let timer_id = timer["id"].as_i64().unwrap();

    let (st, stopped) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/time-entries/{timer_id}/stop"),
        Some(&worker_tok),
        Some(json!({ "hours": 1.0, "comments": "Timer done" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(stopped["ongoing"], false);
    assert_eq!(stopped["computed_cost"], 150.0);

    // Report grouped by project
    let (st, report) = send_json(
        &app,
        Method::GET,
        "/api/v1/reports/time-costs?group_by=project",
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(report["totals"]["total_hours"], 6.0);
    assert_eq!(report["totals"]["total_labor_cost"], 770.0);
    assert_eq!(report["totals"]["total_material_cost"], 60.0);
    assert_eq!(report["totals"]["total_cost"], 830.0);
    assert_eq!(report["groups"].as_array().unwrap().len(), 2);

    // RBAC checks:
    // 1) Reader cannot log time (403)
    let (st_r_post, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&reader_tok),
        Some(json!({ "project_id": proj_a.id, "activity_id": dev_act_id, "hours": 1.0 })),
    )
    .await;
    assert_eq!(st_r_post, StatusCode::FORBIDDEN);

    // 2) Reader sees null monetary amounts in time-entries & report
    let (st_r_list, r_list) = send_json(&app, Method::GET, "/api/v1/time-entries", Some(&reader_tok), None).await;
    assert_eq!(st_r_list, StatusCode::OK);
    assert!(r_list["items"][0]["effective_hourly_rate"].is_null());
    assert!(r_list["items"][0]["computed_cost"].is_null());

    let (st_r_rep, r_rep) = send_json(&app, Method::GET, "/api/v1/reports/time-costs", Some(&reader_tok), None).await;
    assert_eq!(st_r_rep, StatusCode::OK);
    assert!(r_rep["totals"]["total_cost"].is_null());

    // 3) Admin creates time entry; worker cannot edit admin's entry (403), can edit own (200)
    let (st, admin_te) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj_a.id,
            "activity_id": dev_act_id,
            "hours": 1.0,
            "spent_on": "2026-04-01"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let admin_te_id = admin_te["id"].as_i64().unwrap();

    let (st_w_other, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/time-entries/{admin_te_id}"),
        Some(&worker_tok),
        Some(json!({ "hours": 5.0 })),
    )
    .await;
    assert_eq!(st_w_other, StatusCode::FORBIDDEN);

    let te1_id = te1["id"].as_i64().unwrap();
    let (st_w_own, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/time-entries/{te1_id}"),
        Some(&worker_tok),
        Some(json!({ "hours": 2.5 })),
    )
    .await;
    assert_eq!(st_w_own, StatusCode::OK);

    // 4) Disabling time_and_costs module blocks report & entries on proj_a
    let (st_mod, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{}/modules", proj_a.id),
        Some(&admin_tok),
        Some(json!({ "enabled_modules": ["work_package_tracking"] })),
    )
    .await;
    assert_eq!(st_mod, StatusCode::OK);

    let (st_mod_rep, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/reports/time-costs?project_id={}", proj_a.id),
        Some(&worker_tok),
        None,
    )
    .await;
    assert_eq!(st_mod_rep, StatusCode::FORBIDDEN);

    cleanup_orgs(&ctx.pool, &[org.id], &ctx.files_dir).await;
}

#[tokio::test]
async fn m4_1_dashboards_full_grid_and_approvals() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_a_slug = format!("m41-dash-a-{suffix}");
    let org_b_slug = format!("m41-dash-b-{suffix}");

    let org_a = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_a_slug.clone(),
            name: "M4.1 Dash Org A".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    let org_b = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_b_slug.clone(),
            name: "M4.1 Dash Org B".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("TestPass123!".into()).await.unwrap();
    let admin_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "dash_admin".into(),
            firstname: "Dash".into(),
            lastname: "Admin".into(),
            mail: "dash_admin@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, admin_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let viewer_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "dash_viewer".into(),
            firstname: "Dash".into(),
            lastname: "Viewer".into(),
            mail: "dash_viewer@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, viewer_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let admin_b = UserRepo::create(
        &ctx.pool,
        org_b.id,
        CreateUser {
            login: "dash_admin_b".into(),
            firstname: "DashB".into(),
            lastname: "Admin".into(),
            mail: "dash_admin_b@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_b.id, admin_b.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let reader_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org_a.id,
        CreateRole {
            name: "OverviewReader".into(),
            role_type: "project".into(),
            position: 1,
        },
        &["view_project".into(), "view_work_packages".into()],
    )
    .await
    .unwrap();

    let proj_a = ProjectRepo::create(
        &ctx.pool,
        org_a.id,
        CreateProject {
            identifier: "dash-alpha".into(),
            name: "Dash Alpha".into(),
            description: Some("Overview test".into()),
            public: false,
            active: true,
            parent_id: None,
            status_code: Some("on_track".into()),
            status_explanation: None,
            enabled_modules: None,
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();
    ProjectMembershipRepo::create(
        &ctx.pool,
        org_a.id,
        proj_a.id,
        Some(viewer_a.id),
        None,
        &[reader_role.id],
    )
    .await
    .unwrap();

    let admin_a_tok = login_user(&app, &org_a_slug, "dash_admin", "TestPass123!").await;
    let viewer_a_tok = login_user(&app, &org_a_slug, "dash_viewer", "TestPass123!").await;
    let admin_b_tok = login_user(&app, &org_b_slug, "dash_admin_b", "TestPass123!").await;

    // Widget catalog endpoints
    let (st, cat_mp) = send_json(
        &app,
        Method::GET,
        "/api/v1/dashboards/widgets?type=my_page",
        Some(&viewer_a_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(cat_mp
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w["identifier"] == "pending_my_approval"));

    let (st, cat_ov) = send_json(
        &app,
        Method::GET,
        "/api/v1/dashboards/widgets?type=project_overview",
        Some(&viewer_a_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(cat_ov
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w["identifier"] == "time_costs_summary"));

    // PUT & GET my-page with resized/custom widgets
    let (st, mp) = send_json(
        &app,
        Method::PUT,
        "/api/v1/dashboards/my-page",
        Some(&viewer_a_tok),
        Some(json!({
            "name": "Viewer My Page",
            "row_count": 8,
            "column_count": 4,
            "widgets": [
                {
                    "id": "w_approval",
                    "identifier": "pending_my_approval",
                    "start_row": 1,
                    "end_row": 4,
                    "start_column": 1,
                    "end_column": 3,
                    "options": {}
                },
                {
                    "id": "w_note",
                    "identifier": "custom_text",
                    "start_row": 1,
                    "end_row": 3,
                    "start_column": 3,
                    "end_column": 5,
                    "options": { "markdown": "## Sprint Focus" }
                }
            ]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mp["widgets"].as_array().unwrap().len(), 2);

    // Reject OOS widget identifier (422)
    let (st_oos, _) = send_json(
        &app,
        Method::PUT,
        "/api/v1/dashboards/my-page",
        Some(&viewer_a_tok),
        Some(json!({
            "widgets": [{ "id": "bad", "identifier": "meetings" }]
        })),
    )
    .await;
    assert_eq!(st_oos, StatusCode::UNPROCESSABLE_ENTITY);

    // Reject invalid grid bounds (422)
    let (st_oob, _) = send_json(
        &app,
        Method::PUT,
        "/api/v1/dashboards/my-page",
        Some(&viewer_a_tok),
        Some(json!({
            "row_count": 6,
            "column_count": 4,
            "widgets": [{
                "id": "w_oob",
                "identifier": "custom_text",
                "start_row": 1,
                "end_row": 2,
                "start_column": 1,
                "end_column": 6
            }]
        })),
    )
    .await;
    assert_eq!(st_oob, StatusCode::UNPROCESSABLE_ENTITY);

    // Project Overview: viewer cannot PUT (403), admin can PUT by identifier, viewer can GET by numeric id & identifier
    let (st_v_put, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{}/overview", proj_a.identifier),
        Some(&viewer_a_tok),
        Some(json!({ "widgets": [{ "id": "project_status", "identifier": "project_status" }] })),
    )
    .await;
    assert_eq!(st_v_put, StatusCode::FORBIDDEN);

    let (st_a_put, ov) = send_json(
        &app,
        Method::PUT,
        &format!("/api/v1/projects/{}/overview", proj_a.identifier),
        Some(&admin_a_tok),
        Some(json!({
            "name": "Alpha Custom Overview",
            "row_count": 6,
            "column_count": 4,
            "widgets": [
                {
                    "id": "ov_tc",
                    "identifier": "time_costs_summary",
                    "start_row": 1,
                    "end_row": 3,
                    "start_column": 1,
                    "end_column": 3,
                    "options": {}
                },
                {
                    "id": "ov_wiki",
                    "identifier": "wiki_page",
                    "start_row": 1,
                    "end_row": 3,
                    "start_column": 3,
                    "end_column": 5,
                    "options": { "slug": "home" }
                }
            ]
        })),
    )
    .await;
    assert_eq!(st_a_put, StatusCode::OK, "put project overview: {ov}");
    assert_eq!(ov["widgets"].as_array().unwrap().len(), 2);

    let (st_get_num, ov_num) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{}/overview", proj_a.id),
        Some(&viewer_a_tok),
        None,
    )
    .await;
    assert_eq!(st_get_num, StatusCode::OK);
    assert_eq!(ov_num["name"], "Alpha Custom Overview");

    // Org B admin cannot access Org A project overview (404)
    let (st_cross, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{}/overview", proj_a.id),
        Some(&admin_b_tok),
        None,
    )
    .await;
    assert_eq!(st_cross, StatusCode::NOT_FOUND);

    // Verify /api/v1/approvals/pending returns 200 OK
    let (st_pend, pend) = send_json(
        &app,
        Method::GET,
        "/api/v1/approvals/pending",
        Some(&admin_a_tok),
        None,
    )
    .await;
    assert_eq!(st_pend, StatusCode::OK);
    assert!(pend.is_array());

    cleanup_orgs(&ctx.pool, &[org_a.id, org_b.id], &ctx.files_dir).await;
}

#[tokio::test]
async fn m4_1_time_costs_own_pagination_hourly_rate_idor_and_deleted_cost_type() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());

    let suffix = Uuid::new_v4().simple().to_string();
    let org_slug = format!("m41-tc-r2-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_slug.clone(),
            name: "M4.1 TC R2 Org".into(),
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
            login: "r2_admin".into(),
            firstname: "R2".into(),
            lastname: "Admin".into(),
            mail: "r2_admin@test.local".into(),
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

    let worker = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "r2_worker".into(),
            firstname: "R2".into(),
            lastname: "Worker".into(),
            mail: "r2_worker@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, worker.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let own_user = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "r2_own".into(),
            firstname: "R2".into(),
            lastname: "Own".into(),
            mail: "r2_own@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, own_user.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let mixed_user = UserRepo::create(
        &ctx.pool,
        org.id,
        CreateUser {
            login: "r2_mixed".into(),
            firstname: "R2".into(),
            lastname: "Mixed".into(),
            mail: "r2_mixed@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org.id, mixed_user.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let all_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org.id,
        CreateRole {
            name: "R2AllRole".into(),
            role_type: "project".into(),
            position: 1,
        },
        &[
            "view_project".into(),
            "view_time_entries".into(),
            "log_time".into(),
            "view_cost_entries".into(),
            "log_costs".into(),
        ],
    )
    .await
    .unwrap();

    let own_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org.id,
        CreateRole {
            name: "R2OwnRole".into(),
            role_type: "project".into(),
            position: 2,
        },
        &[
            "view_project".into(),
            "view_own_time_entries".into(),
            "log_time".into(),
            "edit_own_time_entries".into(),
            "view_own_cost_entries".into(),
            "log_costs".into(),
            "edit_own_cost_entries".into(),
            "view_own_hourly_rates".into(),
        ],
    )
    .await
    .unwrap();

    let proj_a = ProjectRepo::create(
        &ctx.pool,
        org.id,
        CreateProject {
            identifier: "r2-proj-a".into(),
            name: "R2 Proj A".into(),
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
    let proj_b = ProjectRepo::create(
        &ctx.pool,
        org.id,
        CreateProject {
            identifier: "r2-proj-b".into(),
            name: "R2 Proj B".into(),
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
    let secret_proj = ProjectRepo::create(
        &ctx.pool,
        org.id,
        CreateProject {
            identifier: "r2-secret".into(),
            name: "R2 Secret".into(),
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

    ProjectMembershipRepo::create(&ctx.pool, org.id, proj_a.id, Some(worker.id), None, &[all_role.id])
        .await
        .unwrap();
    ProjectMembershipRepo::create(&ctx.pool, org.id, proj_b.id, Some(worker.id), None, &[all_role.id])
        .await
        .unwrap();
    ProjectMembershipRepo::create(&ctx.pool, org.id, proj_a.id, Some(own_user.id), None, &[own_role.id])
        .await
        .unwrap();
    ProjectMembershipRepo::create(&ctx.pool, org.id, proj_a.id, Some(mixed_user.id), None, &[all_role.id])
        .await
        .unwrap();
    ProjectMembershipRepo::create(&ctx.pool, org.id, proj_b.id, Some(mixed_user.id), None, &[own_role.id])
        .await
        .unwrap();

    let admin_tok = login_user(&app, &org_slug, "r2_admin", "TestPass123!").await;
    let worker_tok = login_user(&app, &org_slug, "r2_worker", "TestPass123!").await;
    let own_tok = login_user(&app, &org_slug, "r2_own", "TestPass123!").await;
    let mixed_tok = login_user(&app, &org_slug, "r2_mixed", "TestPass123!").await;

    let (st, acts) = send_json(&app, Method::GET, "/api/v1/activities", Some(&admin_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let act_id = acts.as_array().unwrap()[0]["id"].as_i64().unwrap();

    let (st, ct_active) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-types",
        Some(&admin_tok),
        Some(json!({
            "name": "ActiveCT",
            "unit": "unit",
            "unit_plural": "units",
            "rate": 25.0,
            "valid_from": "2026-01-01",
            "currency": "USD"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ct_active_id = ct_active["id"].as_i64().unwrap();

    let (st, ct_deleted) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-types",
        Some(&admin_tok),
        Some(json!({
            "name": "DeletedCT",
            "unit": "unit",
            "unit_plural": "units",
            "rate": 50.0,
            "valid_from": "2026-01-01",
            "currency": "USD"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ct_deleted_id = ct_deleted["id"].as_i64().unwrap();
    let (st_del_ct, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/cost-types/{ct_deleted_id}"),
        Some(&admin_tok),
        None,
    )
    .await;
    assert_eq!(st_del_ct, StatusCode::NO_CONTENT);

    // own_user logs 1 older time entry & 1 older cost entry on proj_a
    let (st, own_te) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&own_tok),
        Some(json!({
            "project_id": proj_a.id,
            "activity_id": act_id,
            "hours": 1.5,
            "spent_on": "2026-01-10"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(own_te["user_id"], own_user.id);

    let (st, own_ce) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-entries",
        Some(&own_tok),
        Some(json!({
            "project_id": proj_a.id,
            "cost_type_id": ct_active_id,
            "units": 2.0,
            "spent_on": "2026-01-10"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let own_ce_id = own_ce["id"].as_i64().unwrap();

    // worker logs 3 newer time entries & 2 newer cost entries on proj_a
    for d in ["2026-02-01", "2026-02-02", "2026-02-03"] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/time-entries",
            Some(&worker_tok),
            Some(json!({
                "project_id": proj_a.id,
                "activity_id": act_id,
                "hours": 2.0,
                "spent_on": d
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }
    for d in ["2026-02-01", "2026-02-02"] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/cost-entries",
            Some(&worker_tok),
            Some(json!({
                "project_id": proj_a.id,
                "cost_type_id": ct_active_id,
                "units": 3.0,
                "spent_on": d
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // worker logs 2 newer time entries on proj_b; mixed_user logs 1 older time entry on proj_b
    for d in ["2026-02-10", "2026-02-11"] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/time-entries",
            Some(&worker_tok),
            Some(json!({
                "project_id": proj_b.id,
                "activity_id": act_id,
                "hours": 1.0,
                "spent_on": d
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&mixed_tok),
        Some(json!({
            "project_id": proj_b.id,
            "activity_id": act_id,
            "hours": 1.0,
            "spent_on": "2026-01-05"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Fix 1a: Global GET /time-entries?page=1&page_size=1 for ViewOwnTimeEntries-only user
    let (st, te_page) = send_json(
        &app,
        Method::GET,
        "/api/v1/time-entries?page=1&page_size=1",
        Some(&own_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(te_page["total"], 1);
    assert_eq!(te_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(te_page["items"][0]["user_id"], own_user.id);

    // Fix 1b: Global GET /cost-entries?page=1&page_size=1 for ViewOwnCostEntries-only user
    let (st, ce_page) = send_json(
        &app,
        Method::GET,
        "/api/v1/cost-entries?page=1&page_size=1",
        Some(&own_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ce_page["total"], 1);
    assert_eq!(ce_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(ce_page["items"][0]["user_id"], own_user.id);

    // Fix 1c: Mixed permissions (ViewTimeEntries on proj_a [4 entries], ViewOwnTimeEntries on proj_b [1 own of 3]) -> total == 5
    let (st, mix_page) = send_json(
        &app,
        Method::GET,
        "/api/v1/time-entries?page=1&page_size=1",
        Some(&mixed_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mix_page["total"], 5);
    assert_eq!(mix_page["items"].as_array().unwrap().len(), 1);

    // Fix 2: GET /hourly-rates (no project_id) must NOT expose private project rate for own_user
    for (pid, rate) in [(proj_a.id, 80.0), (secret_proj.id, 999.0)] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/hourly-rates",
            Some(&admin_tok),
            Some(json!({
                "user_id": own_user.id,
                "project_id": pid,
                "valid_from": "2026-01-01",
                "rate": rate,
                "currency": "USD"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }
    let (st, rates) = send_json(&app, Method::GET, "/api/v1/hourly-rates", Some(&own_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let rate_arr = rates.as_array().unwrap();
    assert!(rate_arr.iter().any(|r| r["project_id"] == proj_a.id && r["rate"] == 80.0));
    assert!(
        !rate_arr.iter().any(|r| r["project_id"] == secret_proj.id),
        "private project hourly rate leaked: {rates}"
    );

    // Fix 3: PATCH /cost-entries/:id with soft-deleted cost_type_id -> 422 Unprocessable Entity
    let (st_patch_del, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/cost-entries/{own_ce_id}"),
        Some(&own_tok),
        Some(json!({ "cost_type_id": ct_deleted_id })),
    )
    .await;
    assert_eq!(st_patch_del, StatusCode::UNPROCESSABLE_ENTITY);

    cleanup_orgs(&ctx.pool, &[org.id], &ctx.files_dir).await;
}
