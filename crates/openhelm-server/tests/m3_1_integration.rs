use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{Duration, NaiveDate, TimeZone, Utc};
use http_body_util::BodyExt;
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
        std::env::temp_dir().join(format!("openhelm-m31-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-m31-test".to_string(),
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

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[allow(dead_code)]
struct SeededOrg {
    org_id: i64,
    slug: String,
    admin_token: String,
    type_task_id: i64,
    type_milestone_id: i64,
    status_new_id: i64,
    status_in_progress_id: i64,
    status_readonly_id: i64,
    role_admin_id: i64,
    role_member_no_assign_id: i64,
    role_reader_id: i64,
}

async fn seed_org(ctx: &TestCtx, app: &axum::Router) -> SeededOrg {
    let suffix = Uuid::new_v4().simple().to_string();
    let slug = format!("m31-{suffix}");
    let org = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: slug.clone(),
            name: format!("M31 Org {suffix}"),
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
    assert_eq!(st, StatusCode::OK, "login: {login_res}");
    let admin_token = login_res["access_token"].as_str().unwrap().to_string();

    let (_, r_admin) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_token),
        Some(json!({
            "name": "Project Admin",
            "permissions": [
                "view_project", "edit_project", "select_project_modules", "manage_members",
                "view_work_packages", "add_work_packages", "edit_work_packages", "delete_work_packages",
                "assign_work_packages", "manage_work_package_relations", "approve_work_packages"
            ]
        })),
    )
    .await;
    let role_admin_id = r_admin["id"].as_i64().unwrap();

    let (_, r_member_no_assign) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_token),
        Some(json!({
            "name": "Editor Without Assign",
            "permissions": [
                "view_project", "view_work_packages", "add_work_packages",
                "edit_work_packages", "manage_work_package_relations"
            ]
        })),
    )
    .await;
    let role_member_no_assign_id = r_member_no_assign["id"].as_i64().unwrap();

    let (_, r_reader) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(&admin_token),
        Some(json!({
            "name": "Reader",
            "permissions": ["view_project", "view_work_packages"]
        })),
    )
    .await;
    let role_reader_id = r_reader["id"].as_i64().unwrap();

    let (_, t_task) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/types",
        Some(&admin_token),
        Some(json!({ "name": "Task", "color": "#1A67A3", "is_default": true, "is_milestone": false })),
    )
    .await;
    let type_task_id = t_task["id"].as_i64().unwrap();

    let (_, t_mile) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/types",
        Some(&admin_token),
        Some(json!({ "name": "Milestone", "color": "#8E44AD", "is_default": false, "is_milestone": true })),
    )
    .await;
    let type_milestone_id = t_mile["id"].as_i64().unwrap();

    let (_, s_new) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "New", "color": "#1A67A3", "is_default": true })),
    )
    .await;
    let status_new_id = s_new["id"].as_i64().unwrap();

    let (_, s_ip) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "In Progress", "color": "#E67E22" })),
    )
    .await;
    let status_in_progress_id = s_ip["id"].as_i64().unwrap();

    let (_, s_ro) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/statuses",
        Some(&admin_token),
        Some(json!({ "name": "Locked", "color": "#64748B", "is_readonly": true })),
    )
    .await;
    let status_readonly_id = s_ro["id"].as_i64().unwrap();

    // Workflow transitions for Editor Without Assign & Project Admin
    for role_id in [role_admin_id, role_member_no_assign_id] {
        let _ = send_json(
            app,
            Method::POST,
            "/api/v1/admin/workflows",
            Some(&admin_token),
            Some(json!({
                "type_id": type_task_id,
                "role_id": role_id,
                "old_status_id": status_new_id,
                "new_status_id": status_in_progress_id
            })),
        )
        .await;
        let _ = send_json(
            app,
            Method::POST,
            "/api/v1/admin/workflows",
            Some(&admin_token),
            Some(json!({
                "type_id": type_task_id,
                "role_id": role_id,
                "old_status_id": status_new_id,
                "new_status_id": status_readonly_id
            })),
        )
        .await;
    }

    SeededOrg {
        org_id: org.id,
        slug,
        admin_token,
        type_task_id,
        type_milestone_id,
        status_new_id,
        status_in_progress_id,
        status_readonly_id,
        role_admin_id,
        role_member_no_assign_id,
        role_reader_id,
    }
}

async fn create_user_and_login(
    app: &axum::Router,
    admin_token: &str,
    org_slug: &str,
    login: &str,
    firstname: &str,
    lastname: &str,
) -> (i64, String) {
    let pw = "UserPass123!";
    let (st, created) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/users",
        Some(admin_token),
        Some(json!({
            "login": login,
            "firstname": firstname,
            "lastname": lastname,
            "email": format!("{login}@{org_slug}.local"),
            "password": pw,
            "admin": false,
            "status": "active"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "create user {login}: {created}");
    let uid = created["id"].as_i64().unwrap();

    let (st_l, login_res) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": login, "password": pw, "org_slug": org_slug })),
    )
    .await;
    assert_eq!(st_l, StatusCode::OK, "login user {login}: {login_res}");
    (uid, login_res["access_token"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn m31_working_days_holidays_and_auto_reschedule() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org1 = seed_org(&ctx, &app).await;
    let org2 = seed_org(&ctx, &app).await;

    let (_, reader_tok) = create_user_and_login(
        &app,
        &org1.admin_token,
        &org1.slug,
        "alice",
        "Alice",
        "Reader",
    )
    .await;

    // Non-admin cannot access admin working-days endpoints
    assert_eq!(
        send_json(&app, Method::GET, "/api/v1/admin/working-days", Some(&reader_tok), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            "/api/v1/admin/working-days",
            Some(&reader_tok),
            Some(json!({ "working_days": [1, 2, 3, 4, 5] }))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Non-admin CAN read /api/v1/working-days
    let (st_pub, pub_wd) =
        send_json(&app, Method::GET, "/api/v1/working-days", Some(&reader_tok), None).await;
    assert_eq!(st_pub, StatusCode::OK, "{pub_wd}");
    assert_eq!(pub_wd["working_days"], json!([1, 2, 3, 4, 5]));

    // Validation: empty weekdays or out-of-range -> 422
    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            "/api/v1/admin/working-days",
            Some(&org1.admin_token),
            Some(json!({ "working_days": [] }))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send_json(
            &app,
            Method::PUT,
            "/api/v1/admin/working-days",
            Some(&org1.admin_token),
            Some(json!({ "working_days": [0, 8] }))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Create a project and 3 WPs: auto, manual, ignore_nwd
    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org1.admin_token),
        Some(json!({ "identifier": "wd-proj", "name": "WD Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    // 2026-12-07 is Monday, 2026-12-09 is Wednesday (duration 3)
    let (st_auto, wp_auto) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org1.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org1.type_task_id,
            "subject": "Auto Task",
            "start_date": "2026-12-07",
            "due_date": "2026-12-09",
            "schedule_manually": false,
            "ignore_non_working_days": false
        })),
    )
    .await;
    assert_eq!(st_auto, StatusCode::CREATED, "{wp_auto}");
    assert_eq!(wp_auto["duration"], 3);
    let wp_auto_id = wp_auto["id"].as_i64().unwrap();

    let (_, wp_manual) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org1.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org1.type_task_id,
            "subject": "Manual Task",
            "start_date": "2026-12-07",
            "due_date": "2026-12-09",
            "schedule_manually": true,
            "ignore_non_working_days": false
        })),
    )
    .await;
    let wp_manual_id = wp_manual["id"].as_i64().unwrap();

    let (_, wp_ignore) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org1.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org1.type_task_id,
            "subject": "Ignore NWD Task",
            "start_date": "2026-12-07",
            "due_date": "2026-12-09",
            "schedule_manually": false,
            "ignore_non_working_days": true
        })),
    )
    .await;
    let wp_ignore_id = wp_ignore["id"].as_i64().unwrap();

    // Add Tuesday 2026-12-08 as a non-working day
    let (st_h, hol) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/non-working-days",
        Some(&org1.admin_token),
        Some(json!({ "date": "2026-12-08", "name": "Winter Holiday" })),
    )
    .await;
    assert_eq!(st_h, StatusCode::CREATED, "{hol}");
    let hol_id = hol["id"].as_i64().unwrap();
    assert!(hol["rescheduled_work_package_ids"]
        .as_array()
        .unwrap()
        .contains(&json!(wp_auto_id)));

    // Duplicate date -> 409 Conflict
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            "/api/v1/admin/non-working-days",
            Some(&org1.admin_token),
            Some(json!({ "date": "2026-12-08", "name": "Duplicate Holiday" }))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );

    // Auto WP shifted to 2026-12-10 preserving duration 3; manual & ignore_nwd stayed 2026-12-09
    let (_, wp_auto_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_auto_id}"),
        Some(&org1.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_auto_after["due_date"], "2026-12-10");
    assert_eq!(wp_auto_after["duration"], 3);
    assert!(wp_auto_after["journals"].as_array().unwrap().len() >= 2);

    let (_, wp_manual_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_manual_id}"),
        Some(&org1.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_manual_after["due_date"], "2026-12-09");

    let (_, wp_ignore_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_ignore_id}"),
        Some(&org1.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_ignore_after["due_date"], "2026-12-09");

    // Org isolation: Org 2 admin cannot delete Org 1's holiday
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/admin/non-working-days/{hol_id}"),
            Some(&org2.admin_token),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // Deleting the holiday shifts Auto WP back to 2026-12-09
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/admin/non-working-days/{hol_id}"),
            Some(&org1.admin_token),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (_, wp_auto_restored) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{wp_auto_id}"),
        Some(&org1.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_auto_restored["due_date"], "2026-12-09");

    cleanup_org(&ctx.pool, org1.org_id, &ctx.files_dir).await;
    cleanup_org(&ctx.pool, org2.org_id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m31_calendar_team_planner_rbac_modules_and_dates_interval() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_org(&ctx, &app).await;

    let (editor_id, editor_tok) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "eddie",
        "Eddie",
        "Editor",
    )
    .await;
    let (reader_id, reader_tok) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "rita",
        "Rita",
        "Reader",
    )
    .await;
    let (grp_user_id, _) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "gina",
        "Gina",
        "GroupMember",
    )
    .await;
    let (_outsider_id, _) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "oscar",
        "Oscar",
        "Outsider",
    )
    .await;

    // Create group containing Gina
    let (_, grp) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/groups",
        Some(&org.admin_token),
        Some(json!({ "name": "Dev Group" })),
    )
    .await;
    let grp_id = grp["id"].as_i64().unwrap();
    let (st_gm, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/admin/groups/{grp_id}/members"),
        Some(&org.admin_token),
        Some(json!({ "user_ids": [grp_user_id] })),
    )
    .await;
    assert_eq!(st_gm, StatusCode::OK);

    // Project A: all modules enabled
    let (_, proj_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "proj-a", "name": "Project A" })),
    )
    .await;
    let pid_a = proj_a["id"].as_i64().unwrap();

    // Project B: calendar & team_planner disabled (only work_package_tracking)
    let (_, proj_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({
            "identifier": "proj-b",
            "name": "Project B",
            "enabled_modules": ["work_package_tracking"]
        })),
    )
    .await;
    let pid_b = proj_b["id"].as_i64().unwrap();

    // Memberships on Project A: Eddie (no assign), Rita (reader), Dev Group (reader)
    for (uid_opt, gid_opt, rid) in [
        (Some(editor_id), None, org.role_member_no_assign_id),
        (Some(reader_id), None, org.role_reader_id),
        (None, Some(grp_id), org.role_reader_id),
    ] {
        let mut payload = json!({ "role_ids": [rid] });
        if let Some(u) = uid_opt {
            payload["user_id"] = json!(u);
        }
        if let Some(g) = gid_opt {
            payload["group_id"] = json!(g);
        }
        assert_eq!(
            send_json(
                &app,
                Method::POST,
                &format!("/api/v1/projects/{pid_a}/memberships"),
                Some(&org.admin_token),
                Some(payload),
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }

    // Also add Rita as reader on Project B
    let _ = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid_b}/memberships"),
        Some(&org.admin_token),
        Some(json!({ "user_id": reader_id, "role_ids": [org.role_reader_id] })),
    )
    .await;

    // Non-admin Reader queries assignable-users on Project A -> includes Eddie, Rita, Gina (via group), excludes Oscar
    let (st_au, au_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid_a}/assignable-users"),
        Some(&reader_tok),
        None,
    )
    .await;
    assert_eq!(st_au, StatusCode::OK, "{au_list}");
    let au_ids: Vec<i64> = au_list
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["id"].as_i64().unwrap())
        .collect();
    assert!(au_ids.contains(&editor_id));
    assert!(au_ids.contains(&reader_id));
    assert!(au_ids.contains(&grp_user_id));
    assert_eq!(au_ids.len(), 3);

    // Global assignable-users works for non-admin
    let (st_gau, gau_list) =
        send_json(&app, Method::GET, "/api/v1/assignable-users", Some(&reader_tok), None).await;
    assert_eq!(st_gau, StatusCode::OK, "{gau_list}");
    assert_eq!(gau_list.as_array().unwrap().len(), 3);

    // Create WPs in Project A: spanning window, inside window, milestone on start, outside window
    let (_, wp_span) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid_a,
            "type_id": org.type_task_id,
            "subject": "Spanning",
            "start_date": "2026-12-01",
            "due_date": "2026-12-20"
        })),
    )
    .await;
    let wp_span_id = wp_span["id"].as_i64().unwrap();

    let (_, wp_mile) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid_a,
            "type_id": org.type_milestone_id,
            "subject": "Single Milestone",
            "start_date": "2026-12-10"
        })),
    )
    .await;
    let wp_mile_id = wp_mile["id"].as_i64().unwrap();

    let (_, wp_out) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid_a,
            "type_id": org.type_task_id,
            "subject": "Outside",
            "start_date": "2026-11-01",
            "due_date": "2026-11-05"
        })),
    )
    .await;
    let wp_out_id = wp_out["id"].as_i64().unwrap();

    // Create WP in Project B (team_planner/calendar disabled)
    let (_, wp_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid_b,
            "type_id": org.type_task_id,
            "subject": "Disabled Module Task",
            "start_date": "2026-12-10",
            "due_date": "2026-12-12"
        })),
    )
    .await;
    let wp_b_id = wp_b["id"].as_i64().unwrap();

    // Module enforcement: Project B with module=calendar -> 403
    assert_eq!(
        send_json(
            &app,
            Method::GET,
            &format!("/api/v1/projects/{pid_b}/work-packages?module=calendar"),
            Some(&reader_tok),
            None,
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Global query with module=team_planner excludes Project B WP
    let (st_tp, tp_res) = send_json(
        &app,
        Method::GET,
        "/api/v1/work-packages?module=team_planner",
        Some(&reader_tok),
        None,
    )
    .await;
    assert_eq!(st_tp, StatusCode::OK, "{tp_res}");
    let tp_ids: Vec<i64> = tp_res["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_i64().unwrap())
        .collect();
    assert!(!tp_ids.contains(&wp_b_id));
    assert!(tp_ids.contains(&wp_span_id));

    // dates_interval filter matches Spanning & Milestone, excludes Outside
    let filters = serde_json::to_string(&json!([
        { "field": "dates_interval", "operator": "<>d", "values": ["2026-12-08", "2026-12-14"] }
    ]))
    .unwrap();
    let encoded_filters = format!("filters={}&module=calendar", pct_encode(&filters));
    let (st_cal, cal_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid_a}/work-packages?{encoded_filters}"),
        Some(&reader_tok),
        None,
    )
    .await;
    assert_eq!(st_cal, StatusCode::OK, "{cal_res}");
    let cal_ids: Vec<i64> = cal_res["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_i64().unwrap())
        .collect();
    assert!(cal_ids.contains(&wp_span_id));
    assert!(cal_ids.contains(&wp_mile_id));
    assert!(!cal_ids.contains(&wp_out_id));

    // Drag-reassign without assign_work_packages -> 403
    let lv = wp_span["lock_version"].as_i64().unwrap();
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp_span_id}"),
            Some(&editor_tok),
            Some(json!({ "assigned_to_id": reader_id, "lock_version": lv }))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Drag-reschedule with stale lock_version -> 409
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp_span_id}"),
            Some(&editor_tok),
            Some(json!({ "start_date": "2026-12-02", "due_date": "2026-12-21", "lock_version": lv + 99 }))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );

    // Valid reschedule succeeds, then moving to readonly status blocks further non-admin drag -> 422
    let (st_ok, patched) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_span_id}"),
        Some(&editor_tok),
        Some(json!({
            "start_date": "2026-12-02",
            "due_date": "2026-12-18",
            "status_id": org.status_readonly_id,
            "lock_version": lv
        })),
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK, "{patched}");
    let new_lv = patched["lock_version"].as_i64().unwrap();
    assert_eq!(
        send_json(
            &app,
            Method::PATCH,
            &format!("/api/v1/work-packages/{wp_span_id}"),
            Some(&editor_tok),
            Some(json!({ "start_date": "2026-12-03", "due_date": "2026-12-19", "lock_version": new_lv }))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    cleanup_org(&ctx.pool, org.org_id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m31_gantt_cascade_rollup_relations_and_free_baselines() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_org(&ctx, &app).await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "gantt-proj", "name": "Gantt Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    // Parent P (auto), Children A (manual), B (auto), C (auto)
    let (_, wp_p) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org.type_task_id,
            "subject": "Parent Phase",
            "schedule_manually": false
        })),
    )
    .await;
    let p_id = wp_p["id"].as_i64().unwrap();

    // A: Mon 2026-12-07 .. Tue 2026-12-08 (duration 2, manual anchor)
    let (_, wp_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "parent_id": p_id,
            "type_id": org.type_task_id,
            "subject": "Task A",
            "start_date": "2026-12-07",
            "due_date": "2026-12-08",
            "schedule_manually": true
        })),
    )
    .await;
    let a_id = wp_a["id"].as_i64().unwrap();

    // B: duration 2, auto-scheduled
    let (_, wp_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "parent_id": p_id,
            "type_id": org.type_task_id,
            "subject": "Task B",
            "start_date": "2026-12-07",
            "due_date": "2026-12-08",
            "schedule_manually": false
        })),
    )
    .await;
    let b_id = wp_b["id"].as_i64().unwrap();

    // C: duration 1, auto-scheduled
    let (_, wp_c) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "parent_id": p_id,
            "type_id": org.type_task_id,
            "subject": "Task C",
            "start_date": "2026-12-07",
            "due_date": "2026-12-07",
            "schedule_manually": false
        })),
    )
    .await;
    let c_id = wp_c["id"].as_i64().unwrap();

    // Snapshot T1 before relations/cascades
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let t1 = Utc::now().to_rfc3339();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    // A precedes B with lag 1 -> A ends Tue Dec 8, lag 1 skips Wed Dec 9 -> B starts Thu Dec 10..Fri Dec 11
    let (st_rel1, rel1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{a_id}/relations"),
        Some(&org.admin_token),
        Some(json!({ "to_id": b_id, "relation_type": "precedes", "lag": 1 })),
    )
    .await;
    assert_eq!(st_rel1, StatusCode::CREATED, "{rel1}");
    let rel1_id = rel1["id"].as_i64().unwrap();

    // B precedes C with lag 0 -> B ends Fri Dec 11 -> C skips weekend -> Mon Dec 14
    let (st_rel2, rel2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{b_id}/relations"),
        Some(&org.admin_token),
        Some(json!({ "to_id": c_id, "relation_type": "precedes", "lag": 0 })),
    )
    .await;
    assert_eq!(st_rel2, StatusCode::CREATED, "{rel2}");

    // Verify B, C, and Parent P rolled up
    let (_, wp_b_now) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{b_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_b_now["start_date"], "2026-12-10");
    assert_eq!(wp_b_now["due_date"], "2026-12-11");

    let (_, wp_c_now) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{c_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_c_now["start_date"], "2026-12-14");
    assert_eq!(wp_c_now["due_date"], "2026-12-14");

    let (_, wp_p_now) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{p_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_p_now["start_date"], "2026-12-07");
    assert_eq!(wp_p_now["due_date"], "2026-12-14");
    assert_eq!(wp_p_now["duration"], 6);

    // Combined hierarchy + relation cycle attempt: C -> P must fail with 422!
    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/work-packages/{c_id}/relations"),
            Some(&org.admin_token),
            Some(json!({ "to_id": p_id, "relation_type": "precedes", "lag": 0 })),
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // Move A forward to Dec 07..Dec 10 (Thu) -> B shifts to Dec 14..Dec 15 (skipping weekend & lag 1 Fri Dec 11), C shifts to Dec 16, P rolls up Dec 07..Dec 16
    let (_, wp_a_cur) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{a_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    let a_lv = wp_a_cur["lock_version"].as_i64().unwrap();
    let (st_pa, patched_a) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{a_id}"),
        Some(&org.admin_token),
        Some(json!({ "due_date": "2026-12-10", "lock_version": a_lv })),
    )
    .await;
    assert_eq!(st_pa, StatusCode::OK, "{patched_a}");
    assert_eq!(patched_a["duration"], 4);
    assert!(!patched_a["cascaded_work_packages"]
        .as_array()
        .unwrap()
        .is_empty());

    let (_, wp_c_shifted) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{c_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_c_shifted["start_date"], "2026-12-16");

    // PATCH relation lag on rel1 from 1 to 0 -> B pulls back to Fri Dec 11..Mon Dec 14, C pulls back to Tue Dec 15
    let (st_pr, patched_rel) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{a_id}/relations/{rel1_id}"),
        Some(&org.admin_token),
        Some(json!({ "lag": 0 })),
    )
    .await;
    assert_eq!(st_pr, StatusCode::OK, "{patched_rel}");
    let (_, wp_b_pulled) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages/{b_id}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(wp_b_pulled["start_date"], "2026-12-11");
    assert_eq!(wp_b_pulled["due_date"], "2026-12-14");

    // Free Baseline query with T1 + include_relations=true
    let ts_q = format!(
        "timestamps={}&include_relations=true&module=gantt",
        pct_encode(&t1)
    );
    let (st_bl, bl_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid}/work-packages?{ts_q}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(st_bl, StatusCode::OK, "{bl_res}");
    assert_eq!(bl_res["relations"].as_array().unwrap().len(), 2);

    let b_snap = &bl_res["baselines_by_wp"][b_id.to_string()][0];
    assert_eq!(b_snap["existed"], true);
    assert_eq!(b_snap["start_date"], "2026-12-07");
    assert_eq!(b_snap["due_date"], "2026-12-08");
    assert_eq!(b_snap["duration"], 2);

    let c_snap = &bl_res["baselines_by_wp"][c_id.to_string()][0];
    assert_eq!(c_snap["start_date"], "2026-12-07");
    assert_eq!(c_snap["due_date"], "2026-12-07");
    assert_eq!(c_snap["duration"], 1);

    // Also verify relative baseline token works via HTTP (e.g. oneWeekAgo@00:00+00:00)
    let rel_ts_q = format!("timestamps={}", pct_encode("oneWeekAgo@00:00+00:00"));
    let (st_rel_bl, rel_bl_res) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid}/work-packages?{rel_ts_q}"),
        Some(&org.admin_token),
        None,
    )
    .await;
    assert_eq!(st_rel_bl, StatusCode::OK, "{rel_bl_res}");
    assert_eq!(rel_bl_res["baselines_by_wp"][b_id.to_string()][0]["existed"], false);

    // Multi-byte UTF-8 baseline timestamp tokens must return 422 cleanly without panicking
    for bad_tok in ["oneWeekAgo@漢漢", "oneWeekAgo@00:00+漢a", "-1漢"] {
        let bad_q = format!("timestamps={}", pct_encode(bad_tok));
        let (st_bad, _) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/projects/{pid}/work-packages?{bad_q}"),
            Some(&org.admin_token),
            None,
        )
        .await;
        assert_eq!(st_bad, StatusCode::UNPROCESSABLE_ENTITY, "token={bad_tok}");
    }

    // Silence unused warning on Duration
    let _ = Duration::days(1);

    cleanup_org(&ctx.pool, org.org_id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m31_pairwise_patch_start_or_due_with_unchanged_duration() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_org(&ctx, &app).await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "pair-proj", "name": "Pairwise Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    // Create manual WP: Mon 2026-12-07 .. Wed 2026-12-09 (duration 3)
    let (st_c, wp) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org.type_task_id,
            "subject": "Pairwise WP",
            "start_date": "2026-12-07",
            "due_date": "2026-12-09",
            "duration": 3,
            "schedule_manually": true
        })),
    )
    .await;
    assert_eq!(st_c, StatusCode::CREATED, "{wp}");
    let wp_id = wp["id"].as_i64().unwrap();
    let lv1 = wp["lock_version"].as_i64().unwrap();

    // PATCH start_date="2026-12-10" + unchanged duration=3 (due_date omitted) -> due_date="2026-12-14" (skipping weekend)
    let (st_p1, p1) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&org.admin_token),
        Some(json!({
            "lock_version": lv1,
            "start_date": "2026-12-10",
            "duration": 3
        })),
    )
    .await;
    assert_eq!(st_p1, StatusCode::OK, "{p1}");
    assert_eq!(p1["start_date"], "2026-12-10");
    assert_eq!(p1["due_date"], "2026-12-14");
    assert_eq!(p1["duration"], 3);
    let lv2 = p1["lock_version"].as_i64().unwrap();

    // Symmetric: PATCH due_date="2026-12-08" + unchanged duration=3 (start_date omitted) -> start_date="2026-12-04"
    let (st_p2, p2) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&org.admin_token),
        Some(json!({
            "lock_version": lv2,
            "due_date": "2026-12-08",
            "duration": 3
        })),
    )
    .await;
    assert_eq!(st_p2, StatusCode::OK, "{p2}");
    assert_eq!(p2["start_date"], "2026-12-04");
    assert_eq!(p2["due_date"], "2026-12-08");
    assert_eq!(p2["duration"], 3);

    cleanup_org(&ctx.pool, org.org_id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m31_overflow_baseline_tokens_return_422_without_panicking() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_org(&ctx, &app).await;

    let (reader_id, reader_tok) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "bl_reader",
        "Baseline",
        "Reader",
    )
    .await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "overflow-proj", "name": "Overflow Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{pid}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": reader_id, "role_ids": [org.role_reader_id] })),
        )
        .await
        .0,
        StatusCode::CREATED
    );

    for bad_tok in [
        "PT99999999999999999H",
        "PT99999999999999999M",
        "P200000000Y",
        "-PT-9223372036854775808S",
        "P2147483647Y1Y",
        "P-2147483648Y",
        "-P-2147483648Y",
        "PT-9223372036854775808S",
        "PT9223372036854775807S",
        "P1DT9223372036854775807S",
        "P2000000000W",
        "--2147483648d",
    ] {
        let q = format!("project_id={pid}&timestamps={}", pct_encode(bad_tok));
        let (st, body) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages?{q}"),
            Some(&reader_tok),
            None,
        )
        .await;
        assert_eq!(
            st,
            StatusCode::UNPROCESSABLE_ENTITY,
            "token={bad_tok}, body={body}"
        );
        assert_eq!(body["code"], "VALIDATION_ERROR", "token={bad_tok}");
    }

    cleanup_org(&ctx.pool, org.org_id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m31_pg_timestamptz_baseline_bounds_return_422_and_accept_valid() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_org(&ctx, &app).await;

    let (reader_id, reader_tok) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "pg_ts_reader",
        "PgTs",
        "Reader",
    )
    .await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "pg-ts-proj", "name": "PG TS Bounds Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{pid}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": reader_id, "role_ids": [org.role_reader_id] })),
        )
        .await
        .0,
        StatusCode::CREATED
    );

    // Create a work package so baseline queries exercise PG17 work_packages/journals TIMESTAMPTZ binding
    let (st_wp, wp) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org.type_task_id,
            "subject": "PG TS Baseline Target",
            "start_date": "2026-12-10",
            "due_date": "2026-12-11"
        })),
    )
    .await;
    assert_eq!(st_wp, StatusCode::CREATED, "{wp}");
    let wp_id = wp["id"].as_i64().unwrap();

    // Direct PG17 TIMESTAMPTZ boundary check:
    // -4713-11-24T00:00:00Z (4714-11-24 00:00:00+00 BC) is accepted by PG17,
    // while -4713-11-23T23:59:59Z is rejected by PG17 as timestamp out of range.
    let pg_min = Utc.from_utc_datetime(
        &NaiveDate::from_ymd_opt(-4713, 11, 24)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap(),
    );
    let pg_before_min = pg_min - Duration::seconds(1);

    let pg_min_text: String = sqlx::query_scalar("SELECT $1::timestamptz::text")
        .bind(pg_min)
        .fetch_one(&ctx.pool)
        .await
        .expect("PG17 must accept -4713-11-24T00:00:00Z");
    assert!(
        pg_min_text.starts_with("4714-11-24 00:00:00") && pg_min_text.ends_with("BC"),
        "unexpected PG17 text for pg_min: {pg_min_text}"
    );
    let wp_count_at_min: i64 =
        sqlx::query_scalar("SELECT count(*) FROM work_packages WHERE org_id = $1 AND created_at <= $2")
            .bind(org.org_id)
            .bind(pg_min)
            .fetch_one(&ctx.pool)
            .await
            .expect("PG17 query at pg_min must succeed");
    assert_eq!(wp_count_at_min, 0);

    let pg_err = sqlx::query_scalar::<_, String>("SELECT $1::timestamptz::text")
        .bind(pg_before_min)
        .fetch_one(&ctx.pool)
        .await
        .expect_err("PG17 must reject -4713-11-23T23:59:59Z");
    assert!(
        pg_err.to_string().contains("out of range"),
        "expected PG17 out of range error, got: {pg_err}"
    );

    // HTTP 422 VALIDATION_ERROR for all PG17 out-of-range baseline tokens (zero 500s)
    let secs_to_min = (Utc::now() - pg_min).num_seconds();
    let rel_just_before_min = format!("-PT{}S", secs_to_min + 5);
    for bad_tok in [
        "-2147483647h",
        "P-6741Y",
        "P-10000Y",
        "-10000y",
        "-3000000d",
        "-PT100000000H",
        "-4713-11-23T23:59:59Z",
        rel_just_before_min.as_str(),
    ] {
        let q = format!("project_id={pid}&timestamps={}", pct_encode(bad_tok));
        let (st, body) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages?{q}"),
            Some(&reader_tok),
            None,
        )
        .await;
        assert_eq!(
            st,
            StatusCode::UNPROCESSABLE_ENTITY,
            "token={bad_tok}, body={body}"
        );
        assert_eq!(body["code"], "VALIDATION_ERROR", "token={bad_tok}");
    }

    // HTTP 200 OK for valid extreme baseline tokens within PG17 TIMESTAMPTZ range
    let rel_just_after_min = format!("-PT{}S", secs_to_min - 5);
    for (good_tok, expected_existed) in [
        ("P-5000Y", false),
        ("P250000Y", true),
        (rel_just_after_min.as_str(), false),
    ] {
        let q = format!("project_id={pid}&timestamps={}", pct_encode(good_tok));
        let (st, body) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages?{q}"),
            Some(&reader_tok),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "token={good_tok}, body={body}");
        assert_eq!(
            body["baselines_by_wp"][wp_id.to_string()][0]["existed"],
            expected_existed,
            "token={good_tok}"
        );
    }

    cleanup_org(&ctx.pool, org.org_id, &ctx.files_dir).await;
}

#[tokio::test]
async fn m31_pg17_date_and_timestamp_bounds_return_422_and_accept_min() {
    let ctx = setup_ctx().await;
    let app = build_router(ctx.state.clone());
    let org = seed_org(&ctx, &app).await;

    let (reader_id, reader_tok) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "pg_date_reader",
        "PgDate",
        "Reader",
    )
    .await;
    let (delegate_id, _) = create_user_and_login(
        &app,
        &org.admin_token,
        &org.slug,
        "pg_date_delegate",
        "PgDate",
        "Delegate",
    )
    .await;

    let (_, proj) = send_json(
        &app,
        Method::POST,
        "/api/v1/projects",
        Some(&org.admin_token),
        Some(json!({ "identifier": "pg-date-proj", "name": "PG Date Bounds Project" })),
    )
    .await;
    let pid = proj["id"].as_i64().unwrap();

    assert_eq!(
        send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{pid}/memberships"),
            Some(&org.admin_token),
            Some(json!({ "user_id": reader_id, "role_ids": [org.role_reader_id] })),
        )
        .await
        .0,
        StatusCode::CREATED
    );

    // 1. GET /api/v1/working-days (non-admin) & GET /api/v1/admin/non-working-days (admin)
    for bad_q in ["year=-5000", "year=-4713", "from=-5000-01-01", "to=-5000-01-01"] {
        let (st_pub, body_pub) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/working-days?{bad_q}"),
            Some(&reader_tok),
            None,
        )
        .await;
        assert_eq!(
            st_pub,
            StatusCode::UNPROCESSABLE_ENTITY,
            "public working-days {bad_q}: {body_pub}"
        );
        assert_eq!(body_pub["code"], "VALIDATION_ERROR");

        let (st_adm, body_adm) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/admin/non-working-days?{bad_q}"),
            Some(&org.admin_token),
            None,
        )
        .await;
        assert_eq!(
            st_adm,
            StatusCode::UNPROCESSABLE_ENTITY,
            "admin non-working-days {bad_q}: {body_adm}"
        );
        assert_eq!(body_adm["code"], "VALIDATION_ERROR");
    }

    for good_q in ["year=-4712", "from=-4713-11-24"] {
        let (st_pub, body_pub) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/working-days?{good_q}"),
            Some(&reader_tok),
            None,
        )
        .await;
        assert_eq!(st_pub, StatusCode::OK, "public working-days {good_q}: {body_pub}");

        let (st_adm, body_adm) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/admin/non-working-days?{good_q}"),
            Some(&org.admin_token),
            None,
        )
        .await;
        assert_eq!(st_adm, StatusCode::OK, "admin non-working-days {good_q}: {body_adm}");
    }

    // 2. POST /api/v1/admin/non-working-days
    for bad_date in ["-5000-01-01", "-4713-11-23"] {
        let (st, body) = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/non-working-days",
            Some(&org.admin_token),
            Some(json!({ "date": bad_date, "name": "Too Old" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "nwd {bad_date}: {body}");
        assert_eq!(body["code"], "VALIDATION_ERROR");
    }
    let (st_nwd_ok, nwd_ok) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/non-working-days",
        Some(&org.admin_token),
        Some(json!({ "date": "-4713-11-24", "name": "PG Min Day" })),
    )
    .await;
    assert_eq!(st_nwd_ok, StatusCode::CREATED, "{nwd_ok}");
    let nwd_id = nwd_ok["id"].as_i64().unwrap();
    assert_eq!(
        send_json(
            &app,
            Method::DELETE,
            &format!("/api/v1/admin/non-working-days/{nwd_id}"),
            Some(&org.admin_token),
            None,
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    // 3. POST /api/v1/work-packages & PATCH backward-shift boundary
    for bad_payload in [
        json!({ "project_id": pid, "type_id": org.type_task_id, "subject": "Too Old Start", "start_date": "-5000-01-01" }),
        json!({ "project_id": pid, "type_id": org.type_task_id, "subject": "Too Old Due", "due_date": "-4713-11-23" }),
        json!({ "project_id": pid, "type_id": org.type_task_id, "subject": "Shift Below Min", "due_date": "-4713-11-24", "duration": 5 }),
    ] {
        let (st, body) = send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&org.admin_token),
            Some(bad_payload.clone()),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "wp {bad_payload}: {body}");
        assert_eq!(body["code"], "VALIDATION_ERROR");
    }

    let (st_wp_ok, wp_ok) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&org.admin_token),
        Some(json!({
            "project_id": pid,
            "type_id": org.type_task_id,
            "subject": "PG Min Start",
            "start_date": "-4713-11-24"
        })),
    )
    .await;
    assert_eq!(st_wp_ok, StatusCode::CREATED, "{wp_ok}");
    let wp_id = wp_ok["id"].as_i64().unwrap();
    let wp_lv = wp_ok["lock_version"].as_i64().unwrap();

    let (st_patch_bad, patch_bad) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/work-packages/{wp_id}"),
        Some(&org.admin_token),
        Some(json!({
            "lock_version": wp_lv,
            "due_date": "-4713-11-24",
            "duration": 5
        })),
    )
    .await;
    assert_eq!(st_patch_bad, StatusCode::UNPROCESSABLE_ENTITY, "{patch_bad}");
    assert_eq!(patch_bad["code"], "VALIDATION_ERROR");

    // 4. GET /api/v1/projects/{pid}/work-packages filters (dates_interval, start_date, due_date)
    let bad_filters = [
        json!([{"field": "dates_interval", "operator": "<>d", "values": ["-5000-01-01", "2026-12-31"]}]),
        json!([{"field": "dates_interval", "operator": "<>d", "values": ["-4713-11-23", "2026-12-31"]}]),
        json!([{"field": "start_date", "operator": ">=", "values": ["-5000-01-01"]}]),
        json!([{"field": "due_date", "operator": "<=", "values": ["-5000-01-01"]}]),
    ];
    for f in bad_filters {
        let q = format!("module=calendar&filters={}", pct_encode(&f.to_string()));
        let (st, body) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/projects/{pid}/work-packages?{q}"),
            Some(&reader_tok),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "filter {f}: {body}");
        assert_eq!(body["code"], "VALIDATION_ERROR");
    }

    let good_filter = json!([{"field": "dates_interval", "operator": "<>d", "values": ["-4713-11-24", "2026-12-31"]}]);
    let q_good = format!("module=calendar&filters={}", pct_encode(&good_filter.to_string()));
    let (st_filt_ok, filt_ok) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{pid}/work-packages?{q_good}"),
        Some(&reader_tok),
        None,
    )
    .await;
    assert_eq!(st_filt_ok, StatusCode::OK, "{filt_ok}");
    assert!(
        filt_ok["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"].as_i64() == Some(wp_id)),
        "expected PG min WP {wp_id} in dates_interval results: {filt_ok}"
    );

    // 5. POST /api/v1/admin/approval-delegations
    for bad_vf in ["-5000-01-01T00:00:00Z", "-4713-11-23T23:59:59Z"] {
        let (st, body) = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/approval-delegations",
            Some(&org.admin_token),
            Some(json!({
                "delegator_id": reader_id,
                "delegate_id": delegate_id,
                "valid_from": bad_vf,
                "valid_until": "2026-12-31T23:59:59Z"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "delegation {bad_vf}: {body}");
        assert_eq!(body["code"], "VALIDATION_ERROR");
    }
    let (st_del_ok, del_ok) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/approval-delegations",
        Some(&org.admin_token),
        Some(json!({
            "delegator_id": reader_id,
            "delegate_id": delegate_id,
            "valid_from": "-4713-11-24T00:00:00Z",
            "valid_until": "2026-12-31T23:59:59Z"
        })),
    )
    .await;
    assert_eq!(st_del_ok, StatusCode::CREATED, "{del_ok}");

    // 6. POST /api/v1/projects/{pid}/versions
    for bad_ver in [
        json!({ "name": "v-bad-start", "start_date": "-5000-01-01" }),
        json!({ "name": "v-bad-eff", "effective_date": "-4713-11-23" }),
    ] {
        let (st, body) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/projects/{pid}/versions"),
            Some(&org.admin_token),
            Some(bad_ver.clone()),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "version {bad_ver}: {body}");
        assert_eq!(body["code"], "VALIDATION_ERROR");
    }
    let (st_ver_ok, ver_ok) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{pid}/versions"),
        Some(&org.admin_token),
        Some(json!({ "name": "v-pg-min", "start_date": "-4713-11-24" })),
    )
    .await;
    assert_eq!(st_ver_ok, StatusCode::CREATED, "{ver_ok}");

    cleanup_org(&ctx.pool, org.org_id, &ctx.files_dir).await;
}
