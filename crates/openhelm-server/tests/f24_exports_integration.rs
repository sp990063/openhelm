use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use flate2::read::{DeflateDecoder, ZlibDecoder};
use http_body_util::BodyExt;
use openhelm_auth::password::hash_password_argon2;
use openhelm_db::{
    create_pool, ensure_admin_bootstrap, run_migrations, CreateOrganization, CreateProject,
    CreateRole, CreateUser, DbConfig, OrganizationRepo, ProjectMembershipRepo, ProjectRepo,
    RoleRepo, UserCredentialRepo, UserRepo,
};
use openhelm_server::build_router_and_openapi;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::io::Read;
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
        std::env::temp_dir().join(format!("openhelm-f24-files-{}", Uuid::new_v4().simple()));
    let cfg = ServerConfig {
        database_url: db_url,
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "integration_test_jwt_secret_at_least_32_bytes_long".to_string(),
        jwt_issuer: "openhelm-f24-test".to_string(),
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

async fn send_export(
    app: &axum::Router,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    if let Some(tok) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    let req = builder.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, ct, bytes)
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
        "INSERT INTO wp_statuses (org_id, name, is_default, is_closed) VALUES ($1, 'Closed', FALSE, TRUE) RETURNING id",
    )
    .bind(org_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (tid, sid_new, sid_done)
}

fn parse_csv_rows(bytes: &[u8]) -> (Vec<String>, Vec<Vec<String>>) {
    assert!(bytes.len() >= 3, "CSV too short");
    assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF], "Missing UTF-8 BOM");
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(&bytes[3..]);
    let headers: Vec<String> = rdr
        .headers()
        .unwrap()
        .iter()
        .map(str::to_string)
        .collect();
    let rows: Vec<Vec<String>> = rdr
        .records()
        .map(|r| r.unwrap().iter().map(str::to_string).collect())
        .collect();
    (headers, rows)
}

/// Minimal pure-Rust ZIP Central Directory reader to inspect XLSX XML sheets without extra crates.
fn extract_zip_entries(zip_bytes: &[u8]) -> HashMap<String, String> {
    assert!(
        zip_bytes.starts_with(b"PK\x03\x04"),
        "Invalid ZIP/XLSX signature"
    );
    // Find End of Central Directory (PK\x05\x06)
    let eocd_pos = zip_bytes
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .expect("Missing ZIP EOCD");
    let cd_offset = u32::from_le_bytes([
        zip_bytes[eocd_pos + 16],
        zip_bytes[eocd_pos + 17],
        zip_bytes[eocd_pos + 18],
        zip_bytes[eocd_pos + 19],
    ]) as usize;

    let mut entries = HashMap::new();
    let mut pos = cd_offset;
    while pos + 46 <= eocd_pos && &zip_bytes[pos..pos + 4] == b"PK\x01\x02" {
        let method = u16::from_le_bytes([zip_bytes[pos + 10], zip_bytes[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            zip_bytes[pos + 20],
            zip_bytes[pos + 21],
            zip_bytes[pos + 22],
            zip_bytes[pos + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([zip_bytes[pos + 30], zip_bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([zip_bytes[pos + 32], zip_bytes[pos + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            zip_bytes[pos + 42],
            zip_bytes[pos + 43],
            zip_bytes[pos + 44],
            zip_bytes[pos + 45],
        ]) as usize;

        let name =
            String::from_utf8_lossy(&zip_bytes[pos + 46..pos + 46 + name_len]).to_string();
        pos += 46 + name_len + extra_len + comment_len;

        if local_offset + 30 <= zip_bytes.len() && &zip_bytes[local_offset..local_offset + 4] == b"PK\x03\x04" {
            let l_name_len = u16::from_le_bytes([
                zip_bytes[local_offset + 26],
                zip_bytes[local_offset + 27],
            ]) as usize;
            let l_extra_len = u16::from_le_bytes([
                zip_bytes[local_offset + 28],
                zip_bytes[local_offset + 29],
            ]) as usize;
            let data_start = local_offset + 30 + l_name_len + l_extra_len;
            if data_start + comp_size <= zip_bytes.len() {
                let data = &zip_bytes[data_start..data_start + comp_size];
                let text = match method {
                    0 => String::from_utf8_lossy(data).to_string(),
                    8 => {
                        let mut dec = DeflateDecoder::new(data);
                        let mut out = Vec::new();
                        if dec.read_to_end(&mut out).is_ok() {
                            String::from_utf8_lossy(&out).to_string()
                        } else {
                            String::new()
                        }
                    }
                    _ => String::new(),
                };
                entries.insert(name, text);
            }
        }
    }
    entries
}

fn count_xlsx_rows(sheet_xml: &str) -> usize {
    sheet_xml.matches("<row ").count()
}

fn decode_pdf_text(pdf_bytes: &[u8]) -> (String, bool, bool) {
    let raw = String::from_utf8_lossy(pdf_bytes);
    let has_cjk = raw.contains("/Type0")
        && raw.contains("/Identity-H")
        && raw.contains("/CIDFontType2")
        && raw.contains("/ToUnicode");
    let mut streams = Vec::new();
    let mut pos = 0;
    let marker = b"stream\n";
    let end_marker = b"\nendstream";
    while let Some(idx) = pdf_bytes[pos..].windows(marker.len()).position(|w| w == marker) {
        let start = pos + idx + marker.len();
        if let Some(end_rel) = pdf_bytes[start..]
            .windows(end_marker.len())
            .position(|w| w == end_marker)
        {
            let slice = &pdf_bytes[start..start + end_rel];
            let mut dec = ZlibDecoder::new(slice);
            let mut out = Vec::new();
            if dec.read_to_end(&mut out).is_ok() {
                streams.push(String::from_utf8_lossy(&out).to_string());
            }
            pos = start + end_rel + end_marker.len();
        } else {
            break;
        }
    }

    let mut has_cmap = false;
    let mut gid_to_char: HashMap<String, char> = HashMap::new();
    for s in &streams {
        if s.contains("begincmap") {
            has_cmap = true;
            for line in s.lines() {
                let t = line.trim();
                if t.starts_with('<') && t.ends_with('>') {
                    if let Some((lhs, rhs)) = t.split_once("> <") {
                        let k = lhs.trim_start_matches('<').to_ascii_uppercase();
                        let v_hex = rhs.trim_end_matches('>');
                        if let Ok(code) = u16::from_str_radix(v_hex, 16) {
                            if let Some(ch) = char::from_u32(u32::from(code)) {
                                gid_to_char.insert(k, ch);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut decoded_all = String::new();
    for s in &streams {
        if s.contains("Tj") && s.contains("BT") {
            let mut scan = s.as_str();
            while let Some(open) = scan.find('<') {
                if let Some(close) = scan[open + 1..].find('>') {
                    let hex = &scan[open + 1..open + 1 + close];
                    for chunk in hex.as_bytes().chunks(4) {
                        if chunk.len() == 4 {
                            let key = std::str::from_utf8(chunk).unwrap().to_ascii_uppercase();
                            if let Some(&ch) = gid_to_char.get(&key) {
                                decoded_all.push(ch);
                            }
                        }
                    }
                    decoded_all.push(' ');
                    scan = &scan[open + 1 + close + 1..];
                } else {
                    break;
                }
            }
        }
    }

    (decoded_all, has_cjk, has_cmap)
}

#[tokio::test]
async fn f24_exports_full_contract_csv_xlsx_gantt_pdf_rbac_and_org_isolation() {
    let ctx = setup_ctx().await;
    let (app, api_doc) = build_router_and_openapi(ctx.state.clone());

    // OpenAPI surface check
    let openapi_json = serde_json::to_value(&api_doc).unwrap();
    let paths = openapi_json["paths"].as_object().unwrap();
    assert!(paths.contains_key("/api/v1/exports/work-packages"));
    assert!(paths.contains_key("/api/v1/exports/time-costs"));
    assert!(paths.contains_key("/api/v1/exports/gantt"));

    let suffix = Uuid::new_v4().simple().to_string();
    let org_a_slug = format!("f24-org-a-{suffix}");
    let org_b_slug = format!("f24-org-b-{suffix}");

    let org_a = OrganizationRepo::create(
        &ctx.pool,
        CreateOrganization {
            slug: org_a_slug.clone(),
            name: "F24 Org A".into(),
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
            name: "F24 Org B".into(),
            is_default: false,
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let pw_hash = hash_password_argon2("ExportPass123!".into()).await.unwrap();
    let admin_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "exp_admin_a".into(),
            firstname: "Exp".into(),
            lastname: "AdminA".into(),
            mail: "exp_admin_a@test.local".into(),
            admin: true,
            status: "active".into(),
            language: "zh-HK".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, admin_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let worker_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "exp_worker_a".into(),
            firstname: "Worker".into(),
            lastname: "NoRates".into(),
            mail: "exp_worker_a@test.local".into(),
            admin: false,
            status: "active".into(),
            language: "en".into(),
        },
    )
    .await
    .unwrap();
    UserCredentialRepo::upsert_password(&ctx.pool, org_a.id, worker_a.id, "argon2id", &pw_hash)
        .await
        .unwrap();

    let outsider_a = UserRepo::create(
        &ctx.pool,
        org_a.id,
        CreateUser {
            login: "exp_outsider_a".into(),
            firstname: "Outsider".into(),
            lastname: "A".into(),
            mail: "exp_outsider_a@test.local".into(),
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
            login: "exp_admin_b".into(),
            firstname: "Admin".into(),
            lastname: "B".into(),
            mail: "exp_admin_b@test.local".into(),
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

    let (tid, _, _) = seed_wp_type_and_statuses(&ctx.pool, org_a.id).await;

    // Fetch pre-seeded global activity for Org A (or insert if absent)
    let act_id: i64 = sqlx::query_scalar(
        "SELECT id FROM time_entry_activities WHERE org_id = $1 AND project_id IS NULL ORDER BY is_default DESC, id ASC LIMIT 1",
    )
    .bind(org_a.id)
    .fetch_one(&ctx.pool)
    .await
    .unwrap();

    // Create private project in Org A with canonical modules
    let proj = ProjectRepo::create(
        &ctx.pool,
        org_a.id,
        CreateProject {
            identifier: format!("f24-proj-{suffix}"),
            name: "F24 Export Project".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: Some(vec![
                "work_package_tracking".into(),
                "time_and_costs".into(),
                "gantt".into(),
            ]),
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    let empty_proj = ProjectRepo::create(
        &ctx.pool,
        org_a.id,
        CreateProject {
            identifier: format!("f24-empty-{suffix}"),
            name: "F24 Empty Project".into(),
            description: None,
            public: false,
            active: true,
            parent_id: None,
            status_code: None,
            status_explanation: None,
            enabled_modules: Some(vec![
                "work_package_tracking".into(),
                "time_and_costs".into(),
                "gantt".into(),
            ]),
            custom_data: json!({}),
            settings: json!({}),
        },
    )
    .await
    .unwrap();

    // Worker role: can view project, view WPs, view time/cost entries, but NO hourly/cost rates
    let no_rates_role = RoleRepo::create_with_permissions(
        &ctx.pool,
        org_a.id,
        CreateRole {
            name: format!("NoRatesViewer_{suffix}"),
            role_type: "project".into(),
            position: 1,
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
    ProjectMembershipRepo::create(
        &ctx.pool,
        org_a.id,
        proj.id,
        Some(worker_a.id),
        None,
        &[no_rates_role.id],
    )
    .await
    .unwrap();

    let admin_tok = login_user(&app, &org_a_slug, "exp_admin_a", "ExportPass123!").await;
    let worker_tok = login_user(&app, &org_a_slug, "exp_worker_a", "ExportPass123!").await;
    let outsider_tok = login_user(&app, &org_a_slug, "exp_outsider_a", "ExportPass123!").await;
    let admin_b_tok = login_user(&app, &org_b_slug, "exp_admin_b", "ExportPass123!").await;

    // Create custom field
    let (st, cf) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/custom-fields",
        Some(&admin_tok),
        Some(json!({
            "name": "ExportCF",
            "field_format": "text",
            "is_for_all": true,
            "type_ids": [tid]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "cf create: {cf}");
    let cf_key = cf["field_key"].as_str().unwrap().to_string();

    // Create parent CJK WP, child WP, RFC-4180 special-char WP, and formula-injection WPs
    let (st, wp1) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj.id,
            "subject": "父任務系統架構設計里程碑_Alpha",
            "description": "詳細說明 desc 香港",
            "start_date": "2026-12-01",
            "due_date": "2026-12-10",
            "done_ratio": 40
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "wp1: {wp1}");
    let wp1_id = wp1["id"].as_i64().unwrap();

    let (st, wp2) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj.id,
            "parent_id": wp1_id,
            "subject": "子任務 Child_Beta",
            "start_date": "2026-12-11",
            "due_date": "2026-12-15",
            "custom_data": { (cf_key): "CF-Value-香港-99" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "wp2: {wp2}");
    let _ = wp2["id"].as_i64().unwrap();

    let (st, wp3) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj.id,
            "subject": "Sibling Followup",
            "start_date": "2026-12-12",
            "due_date": "2026-12-18"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "wp3: {wp3}");
    let wp3_id = wp3["id"].as_i64().unwrap();

    // Add precedes relation wp1 -> wp3 for Gantt dependency arrows
    let (st, rel_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/work-packages/{wp1_id}/relations"),
        Some(&admin_tok),
        Some(json!({ "to_id": wp3_id, "relation_type": "precedes", "lag": 0 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "rel: {rel_body}");

    // Special quoting + formula injection WPs
    for (subj, desc) in [
        ("Alpha, \"Beta\"\nGamma", Some("Line1, \"Quoted\"\nLine2")),
        ("=CMD(\"calc\")_inj", None),
        ("+1+1_inj", None),
        ("-2+3_inj", None),
        ("@SUM(A1:A2)_inj", None),
    ] {
        let (st, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/work-packages",
            Some(&admin_tok),
            Some(json!({
                "project_id": proj.id,
                "subject": subj,
                "description": desc,
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // 1. WP CSV export (BOM + CJK + custom fields + RFC-4180 + formula neutralization)
    let (st, ct, wp_csv_bytes) = send_export(
        &app,
        &format!("/api/v1/exports/work-packages?format=csv&project_id={}", proj.id),
        Some(&admin_tok),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(ct.unwrap().contains("csv"));
    let (wp_headers, wp_rows) = parse_csv_rows(&wp_csv_bytes);
    assert!(wp_headers.len() >= 10);
    assert_eq!(wp_rows.len(), 8);
    let flat_cells: Vec<&str> = wp_rows.iter().flatten().map(String::as_str).collect();
    for cell in &flat_cells {
        assert!(
            !cell.starts_with(['=', '+', '-', '@']),
            "Un-neutralized formula cell: {cell}"
        );
    }
    assert!(flat_cells.contains(&"父任務系統架構設計里程碑_Alpha"));
    assert!(flat_cells.contains(&"詳細說明 desc 香港"));
    assert!(flat_cells.contains(&"CF-Value-香港-99"));
    assert!(flat_cells.contains(&"Alpha, \"Beta\"\nGamma"));
    assert!(flat_cells.contains(&"Line1, \"Quoted\"\nLine2"));
    assert!(flat_cells.iter().any(|c| c.contains("CMD(\"calc\")_inj")));
    assert!(flat_cells.iter().any(|c| c.contains("1+1_inj")));
    assert!(flat_cells.iter().any(|c| c.contains("2+3_inj")));
    assert!(flat_cells.iter().any(|c| c.contains("SUM(A1:A2)_inj")));

    // 2. WP XLSX export + 1:1 row parity with CSV
    let (st, ct, wp_xlsx_bytes) = send_export(
        &app,
        &format!("/api/v1/exports/work-packages?format=xlsx&project_id={}", proj.id),
        Some(&admin_tok),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(ct.unwrap().contains("spreadsheetml"));
    let wp_zip = extract_zip_entries(&wp_xlsx_bytes);
    let sheet1 = wp_zip.get("xl/worksheets/sheet1.xml").expect("sheet1.xml");
    // 1 header row + 7 data rows = 8 <row ...> elements
    assert_eq!(count_xlsx_rows(sheet1), wp_rows.len() + 1);
    let shared_strings = wp_zip.get("xl/sharedStrings.xml").cloned().unwrap_or_default();
    let combined_xlsx = format!("{sheet1}\n{shared_strings}");
    assert!(combined_xlsx.contains("父任務系統架構設計里程碑_Alpha"));
    assert!(combined_xlsx.contains("CF-Value-香港-99"));

    // 3. Time & Costs CSV + XLSX + RBAC monetary redaction
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/hourly-rates",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj.id,
            "rate": 120.0,
            "valid_from": "2026-01-01",
            "currency": "HKD"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj.id,
            "work_package_id": wp1_id,
            "activity_id": act_id,
            "hours": 2.5,
            "spent_on": "2026-12-02",
            "comments": "=TIME_FORMULA"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, ct_resp) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-types",
        Some(&admin_tok),
        Some(json!({ "name": "GPU Nodes", "unit": "unit", "unit_plural": "units" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cost_type_id = ct_resp["id"].as_i64().unwrap();

    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/cost-entries",
        Some(&admin_tok),
        Some(json!({
            "project_id": proj.id,
            "work_package_id": wp1_id,
            "cost_type_id": cost_type_id,
            "units": 3.0,
            "spent_on": "2026-12-02",
            "overridden_costs": 450.0,
            "comments": "Hardware cost"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _, tc_csv_bytes) = send_export(
        &app,
        &format!("/api/v1/exports/time-costs?format=csv&project_id={}", proj.id),
        Some(&admin_tok),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (tc_headers, tc_rows) = parse_csv_rows(&tc_csv_bytes);
    assert_eq!(tc_rows.len(), 2);
    let tc_flat: Vec<&str> = tc_rows.iter().flatten().map(String::as_str).collect();
    assert!(tc_flat.contains(&"2.5"));
    assert!(tc_flat.contains(&"450"));
    assert!(tc_flat.contains(&"300")); // 2.5 * 120 = 300 labor cost
    assert!(tc_flat.contains(&"'=TIME_FORMULA"));

    // Worker without rate view permissions sees rows but monetary fields are redacted empty
    let (st, _, worker_tc_csv) = send_export(
        &app,
        &format!("/api/v1/exports/time-costs?format=csv&project_id={}", proj.id),
        Some(&worker_tok),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (_, worker_tc_rows) = parse_csv_rows(&worker_tc_csv);
    assert_eq!(worker_tc_rows.len(), 2);
    let rate_idx = tc_headers.iter().position(|h| h == "Effective Rate").unwrap();
    let total_cost_idx = tc_headers.iter().position(|h| h == "Total Cost").unwrap();
    for r in &worker_tc_rows {
        assert_eq!(r[rate_idx], "", "effective_rate must be redacted");
        assert_eq!(r[total_cost_idx], "", "total_cost must be redacted");
    }

    // Time & Costs XLSX row parity (Summary goes to sheet2, NOT sheet1!)
    let (st, _, tc_xlsx_bytes) = send_export(
        &app,
        &format!("/api/v1/exports/time-costs?format=xlsx&project_id={}", proj.id),
        Some(&admin_tok),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let tc_zip = extract_zip_entries(&tc_xlsx_bytes);
    assert_eq!(
        count_xlsx_rows(tc_zip.get("xl/worksheets/sheet1.xml").unwrap()),
        tc_rows.len() + 1
    );
    assert!(tc_zip.contains_key("xl/worksheets/sheet2.xml"));

    // 4. Gantt vector PDF across all 4 modes + CJK ToUnicode + Baselines
    for mode in ["day", "week", "month", "quarter"] {
        let (st, ct, pdf_bytes) = send_export(
            &app,
            &format!(
                "/api/v1/exports/gantt?format=pdf&project_id={}&mode={mode}&show_baselines=true",
                proj.id
            ),
            Some(&admin_tok),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(ct.unwrap().contains("pdf"));
        assert!(pdf_bytes.starts_with(b"%PDF-"));
        let (decoded, has_cjk, has_cmap) = decode_pdf_text(&pdf_bytes);
        assert!(has_cjk, "Missing CJK Type0/CIDFontType2 indicators in {mode} mode");
        assert!(has_cmap, "Missing ToUnicode CMap in {mode} mode");
        assert!(
            decoded.contains("父任務系統架構設計里程碑_Alpha"),
            "Mode {mode} PDF decoded text missing CJK+Latin subject: {decoded}"
        );
        assert!(
            decoded.contains("Baseline"),
            "Mode {mode} PDF missing baseline legend"
        );
    }

    // 5. Validation errors -> 422 JSON
    for bad_uri in [
        format!("/api/v1/exports/work-packages?format=xml&project_id={}", proj.id),
        format!("/api/v1/exports/time-costs?format=pdf&project_id={}", proj.id),
        format!("/api/v1/exports/gantt?format=docx&project_id={}", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}&mode=century", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}&mode=week&width=-50&gantt_width=-50", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}&mode=week&width=0&gantt_width=0", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}&mode=week&width=not-a-number&gantt_width=not-a-number", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}&mode=week&from=2025-01-01&to=2025-01-31", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}&mode=week", empty_proj.id),
    ] {
        let (st, ct, body) = send_export(&app, &bad_uri, Some(&admin_tok)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "Expected 422 for {bad_uri}");
        assert!(ct.unwrap_or_default().contains("json"));
        let parsed: Value = serde_json::from_slice(&body).expect("JSON ErrorResponse");
        assert!(parsed.get("message").is_some());
    }

    // 6. Auth (401) & RBAC (403) & Org Isolation (404)
    for uri in [
        format!("/api/v1/exports/work-packages?format=csv&project_id={}", proj.id),
        format!("/api/v1/exports/time-costs?format=xlsx&project_id={}", proj.id),
        format!("/api/v1/exports/gantt?format=pdf&project_id={}", proj.id),
    ] {
        let (st, _, _) = send_export(&app, &uri, None).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "Anon must get 401 on {uri}");

        let (st, _, _) = send_export(&app, &uri, Some(&outsider_tok)).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "Outsider must get 403 on {uri}");

        let (st, _, _) = send_export(&app, &uri, Some(&admin_b_tok)).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "Cross-org admin must get 404 on {uri}");
    }

    // 7. Empty project CSV & XLSX (0 data rows, valid header row)
    for (ep, fmt) in [
        (format!("/api/v1/exports/work-packages?format=csv&project_id={}", empty_proj.id), "csv"),
        (format!("/api/v1/exports/work-packages?format=xlsx&project_id={}", empty_proj.id), "xlsx"),
        (format!("/api/v1/exports/time-costs?format=csv&project_id={}", empty_proj.id), "csv"),
        (format!("/api/v1/exports/time-costs?format=xlsx&project_id={}", empty_proj.id), "xlsx"),
    ] {
        let (st, _, bytes) = send_export(&app, &ep, Some(&admin_tok)).await;
        assert_eq!(st, StatusCode::OK, "Empty export {ep}");
        if fmt == "csv" {
            let (hdrs, rows) = parse_csv_rows(&bytes);
            assert!(!hdrs.is_empty());
            assert_eq!(rows.len(), 0);
        } else {
            let zip = extract_zip_entries(&bytes);
            assert_eq!(count_xlsx_rows(zip.get("xl/worksheets/sheet1.xml").unwrap()), 1);
        }
    }

    cleanup_orgs(&ctx.pool, &[org_a.id, org_b.id], &ctx.files_dir).await;
}
