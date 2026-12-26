use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use openhelm_db::{create_pool, ensure_admin_bootstrap, run_migrations, DbConfig};
use openhelm_server::build_router;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use tower::ServiceExt;
use uuid::Uuid;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn fixture_dir() -> PathBuf {
    workspace_root().join("fixtures").join("legacy_pm")
}

fn target_base_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
    })
}

fn legacy_base_url() -> String {
    std::env::var("LEGACY_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://legacy:legacy_dev_pw@localhost:5433/legacy_pm".to_string()
    })
}

fn replace_db_name(url: &str, new_db: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (url, None),
    };
    let prefix = match base.rfind('/') {
        Some(idx) => &base[..=idx],
        None => base,
    };
    match query {
        Some(q) => format!("{prefix}{new_db}?{q}"),
        None => format!("{prefix}{new_db}"),
    }
}

fn drop_db_sync(admin_url: &str, db_name: &str) {
    let admin = admin_url.to_string();
    let db = db_name.to_string();
    let _ = std::thread::spawn(move || {
        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            rt.block_on(async move {
                if let Ok(pool) = PgPool::connect(&admin).await {
                    let sql = format!("DROP DATABASE IF EXISTS \"{db}\" WITH (FORCE)");
                    let _ = sqlx::query(&sql).execute(&pool).await;
                    pool.close().await;
                }
            });
        }
    })
    .join();
}

struct EphemeralTargetDb {
    admin_url: String,
    db_name: String,
    db_url: String,
    pool: Option<PgPool>,
    files_dir: PathBuf,
    report_path: PathBuf,
}

impl EphemeralTargetDb {
    async fn create(prefix: &str) -> Self {
        let base = target_base_url();
        let admin_url = replace_db_name(&base, "postgres");
        let db_name = format!("{prefix}_{}", Uuid::new_v4().simple());
        let db_url = replace_db_name(&base, &db_name);

        let admin_pool = PgPool::connect(&admin_url)
            .await
            .expect("connect PG17 target admin DB");
        let create_sql = format!("CREATE DATABASE \"{db_name}\"");
        sqlx::query(&create_sql)
            .execute(&admin_pool)
            .await
            .expect("create ephemeral target DB");
        admin_pool.close().await;

        let pool = create_pool(&DbConfig::from_url(db_url.clone()))
            .await
            .expect("connect ephemeral target DB");
        run_migrations(&pool)
            .await
            .expect("run OpenHelm migrations on ephemeral target DB");
        // No default admin password anymore: pin one for this test.
        std::env::set_var("OPENHELM_ADMIN_PASSWORD", "OpenHelmAdmin123!");
        ensure_admin_bootstrap(&pool)
            .await
            .expect("bootstrap default admin on ephemeral target DB");

        let uid = Uuid::new_v4().simple().to_string();
        let files_dir = std::env::temp_dir().join(format!("openhelm-migrate-files-{uid}"));
        let report_path = std::env::temp_dir().join(format!("openhelm-migrate-report-{uid}.json"));

        Self {
            admin_url,
            db_name,
            db_url,
            pool: Some(pool),
            files_dir,
            report_path,
        }
    }

    fn pool(&self) -> &PgPool {
        self.pool.as_ref().expect("target pool available")
    }

    async fn cleanup(mut self) {
        if let Some(p) = self.pool.take() {
            p.close().await;
        }
        let _ = std::fs::remove_dir_all(&self.files_dir);
        let _ = std::fs::remove_file(&self.report_path);
        drop_db_sync(&self.admin_url, &self.db_name);
    }
}

impl Drop for EphemeralTargetDb {
    fn drop(&mut self) {
        if let Some(p) = self.pool.take() {
            drop(p);
        }
        let _ = std::fs::remove_dir_all(&self.files_dir);
        let _ = std::fs::remove_file(&self.report_path);
        drop_db_sync(&self.admin_url, &self.db_name);
    }
}

struct EphemeralLegacyDb {
    admin_url: String,
    db_name: String,
    db_url: String,
    pool: Option<PgPool>,
}

impl EphemeralLegacyDb {
    async fn create(with_missing_file: bool) -> Self {
        let base = legacy_base_url();
        let admin_url = replace_db_name(&base, "postgres");
        let db_name = format!("legacy_pm_test_{}", Uuid::new_v4().simple());
        let db_url = replace_db_name(&base, &db_name);

        let admin_pool = PgPool::connect(&admin_url)
            .await
            .expect("connect legacy-pg admin DB");
        let create_sql = format!("CREATE DATABASE \"{db_name}\"");
        sqlx::query(&create_sql)
            .execute(&admin_pool)
            .await
            .expect("create ephemeral legacy DB");
        admin_pool.close().await;

        let pool = PgPool::connect(&db_url)
            .await
            .expect("connect ephemeral legacy DB");

        let fdir = fixture_dir();
        let schema_sql =
            std::fs::read_to_string(fdir.join("schema.sql")).expect("read legacy schema.sql");
        sqlx::raw_sql(&schema_sql)
            .execute(&pool)
            .await
            .expect("apply legacy schema.sql");

        let seed_sql =
            std::fs::read_to_string(fdir.join("seed.sql")).expect("read legacy seed.sql");
        sqlx::raw_sql(&seed_sql)
            .execute(&pool)
            .await
            .expect("apply legacy seed.sql");

        if with_missing_file {
            let missing_sql = std::fs::read_to_string(fdir.join("seed_missing_file.sql"))
                .expect("read seed_missing_file.sql");
            sqlx::raw_sql(&missing_sql)
                .execute(&pool)
                .await
                .expect("apply seed_missing_file.sql");
        }

        Self {
            admin_url,
            db_name,
            db_url,
            pool: Some(pool),
        }
    }

    async fn create_empty() -> Self {
        let base = legacy_base_url();
        let admin_url = replace_db_name(&base, "postgres");
        let db_name = format!("legacy_pm_empty_{}", Uuid::new_v4().simple());
        let db_url = replace_db_name(&base, &db_name);

        let admin_pool = PgPool::connect(&admin_url)
            .await
            .expect("connect legacy-pg admin DB");
        let create_sql = format!("CREATE DATABASE \"{db_name}\"");
        sqlx::query(&create_sql)
            .execute(&admin_pool)
            .await
            .expect("create ephemeral empty legacy DB");
        admin_pool.close().await;

        let pool = PgPool::connect(&db_url)
            .await
            .expect("connect ephemeral empty legacy DB");

        Self {
            admin_url,
            db_name,
            db_url,
            pool: Some(pool),
        }
    }

    fn pool(&self) -> &PgPool {
        self.pool.as_ref().expect("legacy pool available")
    }

    async fn cleanup(mut self) {
        if let Some(p) = self.pool.take() {
            p.close().await;
        }
        drop_db_sync(&self.admin_url, &self.db_name);
    }
}

impl Drop for EphemeralLegacyDb {
    fn drop(&mut self) {
        if let Some(p) = self.pool.take() {
            drop(p);
        }
        drop_db_sync(&self.admin_url, &self.db_name);
    }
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

async fn download_bytes(
    app: &axum::Router,
    uri: &str,
    bearer: &str,
) -> (StatusCode, Option<u64>, Vec<u8>) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let content_len = resp
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, content_len, bytes)
}

fn sha256_file_hex(path: &Path) -> String {
    let data = std::fs::read(path).expect("read file for sha256");
    let mut hasher = Sha256::new();
    hasher.update(&data);
    hex::encode(hasher.finalize())
}

#[tokio::test]
async fn t_migrate_dry_run_is_readonly_and_audits_oos_and_missing_files() {
    let legacy = EphemeralLegacyDb::create(true).await;
    let target = EphemeralTargetDb::create("openhelm_test_dry").await;
    let source_files = fixture_dir().join("files");

    // Capture source counts before --dry-run
    let src_wp_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_packages")
        .fetch_one(legacy.pool())
        .await
        .unwrap();
    let src_att_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM attachments")
        .fetch_one(legacy.pool())
        .await
        .unwrap();
    assert_eq!(src_wp_before, 6);
    assert_eq!(src_att_before, 7); // 6 base (3 WP + 1 WikiPage + 2 OOS) + 1 missing id=99

    // Capture target counts before --dry-run
    let tgt_wp_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_packages")
        .fetch_one(target.pool())
        .await
        .unwrap();
    let tgt_proj_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects")
        .fetch_one(target.pool())
        .await
        .unwrap();
    let tgt_user_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(tgt_wp_before, 0);
    assert_eq!(tgt_proj_before, 0);
    assert_eq!(tgt_user_before, 1);

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--dry-run",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .expect("execute openhelm-migrate --dry-run");

    assert!(
        out.status.success(),
        "openhelm-migrate --dry-run failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let report_str = std::fs::read_to_string(&target.report_path).expect("read dry-run report json");
    let report: Value = serde_json::from_str(&report_str).expect("parse dry-run report json");

    assert_eq!(report["mode"], "dry_run");
    assert_eq!(report["status"], "dry_run_warnings");
    assert_eq!(report["org_id"], 1);
    assert_eq!(report["schema_drift"]["workflow_layout"], "classic_workflows");
    assert_eq!(report["schema_drift"]["status_layout"], "classic_is_closed");
    assert_eq!(
        report["schema_drift"]["auth_link_layout"],
        "hybrid_links_identity_url_and_ldap"
    );
    assert_eq!(
        report["schema_drift"]["custom_field_layout"],
        "classic_direct_columns"
    );

    // Exact OOS skipped table counts
    let oos_map: BTreeMap<String, i64> = report["out_of_scope_skipped_tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["table"].as_str().unwrap().to_string(),
                entry["row_count"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(oos_map.get("meetings"), Some(&2));
    assert_eq!(oos_map.get("meeting_participants"), Some(&2));
    assert_eq!(oos_map.get("news"), Some(&2));
    assert_eq!(oos_map.get("forums"), Some(&1));
    assert_eq!(oos_map.get("messages"), Some(&2));
    assert_eq!(oos_map.get("documents"), Some(&2));
    assert_eq!(oos_map.get("budgets"), Some(&1));
    assert_eq!(oos_map.get("labor_budget_items"), Some(&1));
    assert_eq!(oos_map.get("material_budget_items"), Some(&1));

    // Polymorphic skips
    let poly = report["polymorphic_skipped"].as_array().unwrap();
    let has_poly = |cat: &str, val: &str, count: i64| {
        poly.iter().any(|p| {
            p["category"] == cat
                && p["value"] == val
                && p["count"] == count
                && p["disposition"] == "skipped_out_of_scope"
        })
    };
    assert!(has_poly("journals", "Meeting", 1));
    assert!(has_poly("journals", "News", 1));
    assert!(has_poly("journals", "Document", 1));
    assert!(has_poly("attachments", "Document", 1));
    assert!(has_poly("attachments", "Meeting", 1));
    assert!(has_poly("watchers", "Meeting", 1));
    assert!(has_poly("watchers", "News", 1));
    assert!(has_poly("enabled_modules", "meetings", 2));
    assert!(has_poly("enabled_modules", "documents", 2));

    // Missing-file detection (attachment id=99 missing-file.png)
    assert_eq!(report["attachments_audit"]["checked"], 5);
    assert_eq!(report["attachments_audit"]["missing_on_disk"], 1);
    let missing = report["attachments_audit"]["missing_files"].as_array().unwrap();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0]["id"], 99);
    assert_eq!(missing[0]["filename"], "missing-file.png");

    // Zero deferred v2/v3 tables remain & v3 dry-run counts are present
    assert_eq!(report["deferred_v2_v3_tables"].as_array().unwrap().len(), 0);
    assert_eq!(report["tables"]["wikis"]["migrated_count"], 1);
    assert_eq!(report["tables"]["wiki_pages"]["migrated_count"], 2);
    assert_eq!(report["tables"]["wiki_content_revisions"]["migrated_count"], 3);
    assert_eq!(report["tables"]["wiki_redirects"]["migrated_count"], 1);
    assert_eq!(report["tables"]["time_entries"]["migrated_count"], 2);
    assert_eq!(report["tables"]["cost_entries"]["migrated_count"], 2);
    assert_eq!(report["tables"]["hourly_rates"]["migrated_count"], 2);
    assert_eq!(report["tables"]["cost_rates"]["migrated_count"], 1);
    assert_eq!(report["tables"]["grids"]["migrated_count"], 2);
    assert_eq!(report["tables"]["grid_widgets"]["migrated_count"], 4);
    assert_eq!(report["tables"]["grid_widgets"]["skipped_count"], 2);

    // Zero target DB writes
    let tgt_wp_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_packages")
        .fetch_one(target.pool())
        .await
        .unwrap();
    let tgt_proj_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects")
        .fetch_one(target.pool())
        .await
        .unwrap();
    let tgt_user_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(target.pool())
        .await
        .unwrap();
    let tgt_att_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM attachments")
        .fetch_one(target.pool())
        .await
        .unwrap();
    let tgt_j_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM journals")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(tgt_wp_after, 0);
    assert_eq!(tgt_proj_after, 0);
    assert_eq!(tgt_user_after, 1);
    assert_eq!(tgt_att_after, 0);
    assert_eq!(tgt_j_after, 0);

    // Zero target files written
    assert!(!target.files_dir.exists() || std::fs::read_dir(&target.files_dir).unwrap().next().is_none());

    // Source unchanged
    let src_wp_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_packages")
        .fetch_one(legacy.pool())
        .await
        .unwrap();
    assert_eq!(src_wp_after, src_wp_before);

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_live_pg17_parity_sequence_bcrypt_ltree_jsonb_relations_journals_sha256() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_live").await;
    let source_files = fixture_dir().join("files");

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .expect("execute openhelm-migrate live");

    assert!(
        out.status.success(),
        "openhelm-migrate live failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let report_str = std::fs::read_to_string(&target.report_path).expect("read live report json");
    let report: Value = serde_json::from_str(&report_str).expect("parse live report json");
    assert_eq!(report["mode"], "live");
    assert_eq!(report["status"], "live_ok");
    assert_eq!(report["tables"]["work_packages"]["migrated_count"], 6);
    assert_eq!(report["tables"]["work_package_relations"]["migrated_count"], 8);
    assert_eq!(report["tables"]["journals"]["migrated_count"], 9);
    assert_eq!(report["tables"]["attachments"]["migrated_count"], 4);
    assert_eq!(report["tables"]["watchers"]["migrated_count"], 4);
    assert_eq!(report["tables"]["saved_queries"]["migrated_count"], 2);
    assert_eq!(report["tables"]["working_days"]["migrated_count"], 1);
    assert_eq!(report["tables"]["non_working_days"]["migrated_count"], 2);
    assert_eq!(report["tables"]["sprints"]["migrated_count"], 3);
    assert_eq!(report["tables"]["boards"]["migrated_count"], 2);
    assert_eq!(report["tables"]["board_columns"]["migrated_count"], 4);
    assert_eq!(report["tables"]["board_cards"]["migrated_count"], 5);
    assert_eq!(report["tables"]["wikis"]["migrated_count"], 1);
    assert_eq!(report["tables"]["wiki_pages"]["migrated_count"], 2);
    assert_eq!(report["tables"]["wiki_contents"]["migrated_count"], 2);
    assert_eq!(report["tables"]["wiki_content_revisions"]["migrated_count"], 3);
    assert_eq!(report["tables"]["wiki_redirects"]["migrated_count"], 1);
    assert_eq!(report["tables"]["time_entry_activities"]["migrated_count"], 2);
    assert_eq!(report["tables"]["project_time_entry_activities"]["migrated_count"], 2);
    assert_eq!(report["tables"]["cost_types"]["migrated_count"], 2);
    assert_eq!(report["tables"]["hourly_rates"]["migrated_count"], 2);
    assert_eq!(report["tables"]["cost_rates"]["migrated_count"], 1);
    assert_eq!(report["tables"]["time_entries"]["migrated_count"], 2);
    assert_eq!(report["tables"]["cost_entries"]["migrated_count"], 2);
    assert_eq!(report["tables"]["grids"]["migrated_count"], 2);
    assert_eq!(report["tables"]["grid_widgets"]["migrated_count"], 4);
    assert_eq!(report["tables"]["grid_widgets"]["skipped_count"], 2);
    assert_eq!(report["attachments_audit"]["copied_and_verified"], 4);
    assert_eq!(report["attachments_audit"]["missing_on_disk"], 0);
    assert_eq!(report["attachments_audit"]["sha256_mismatches"], 0);
    for (tname, entry) in report["tables"].as_object().unwrap() {
        let s = entry["source_count"].as_i64().unwrap();
        let m = entry["migrated_count"].as_i64().unwrap();
        let k = entry["skipped_count"].as_i64().unwrap();
        assert_eq!(m + k, s, "parity mismatch on table {tname}");
    }

    let pool = target.pool();

    // 1. OOS exclusion: zero OOS tables, zero OOS modules/permissions/polymorphic rows
    let oos_tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public'
           AND table_name = ANY($1)",
    )
    .bind([
        "meetings",
        "meeting_participants",
        "news",
        "forums",
        "messages",
        "documents",
        "budgets",
        "labor_budget_items",
        "material_budget_items",
    ])
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(oos_tables.is_empty(), "Found OOS tables in target: {oos_tables:?}");

    let oos_perms: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM role_permissions WHERE permission IN ('view_meetings','manage_news','view_budgets')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(oos_perms, 0);

    let oos_mods: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM projects WHERE enabled_modules && ARRAY['meetings','news','forums','documents','budgets','storages']::text[]",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(oos_mods, 0);

    // 2. Inherited member roles + external identities + groups parity
    let inh_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM project_member_roles WHERE org_id = 1 AND inherited_from_membership_id IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(inh_count, 3);

    let ext_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM external_identities WHERE org_id = 1")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(ext_count, 3);

    let grp_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM groups WHERE org_id = 1")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(grp_count, 2);

    // Build openhelm-server router over ephemeral target DB + target_files
    let cfg = ServerConfig {
        database_url: target.db_url.clone(),
        listen_addr: "127.0.0.1:0".to_string(),
        jwt_secret: "migrate_integration_jwt_secret_at_least_32_bytes".to_string(),
        jwt_issuer: "openhelm-migrate-test".to_string(),
        jwt_ttl_secs: 3600,
        base_url: "http://localhost:8080".to_string(),
        default_org_id: 1,
        files_dir: target.files_dir.clone(),
        max_attachment_bytes: 10 * 1024 * 1024,
        ..Default::default()
    };
    let state = AppState::new(pool.clone(), cfg).expect("AppState");
    let app = build_router(state);

    // 3. Legacy bcrypt login + locked user + bootstrap admin preserved
    let (st, alice_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "legacy_alice", "password": "LegacyPass123!" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "legacy_alice bcrypt login failed: {alice_login}");
    let alice_tok = alice_login["access_token"].as_str().unwrap().to_string();
    assert_eq!(alice_login["user"]["language"], "zh-HK");

    let (st, me) = send_json(&app, Method::GET, "/api/v1/auth/me", Some(&alice_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(me["login"], "legacy_alice");

    let (st, bob_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "legacy_bob", "password": "LegacyPass123!" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "legacy_bob $2a$ bcrypt login failed: {bob_login}");
    let bob_tok = bob_login["access_token"].as_str().unwrap().to_string();

    let (st_locked, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "legacy_locked", "password": "LegacyPass123!" })),
    )
    .await;
    assert!(
        st_locked == StatusCode::UNAUTHORIZED || st_locked == StatusCode::FORBIDDEN,
        "locked user must be rejected, got {st_locked}"
    );

    let (st_adm, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "admin", "password": "OpenHelmAdmin123!" })),
    )
    .await;
    assert_eq!(st_adm, StatusCode::OK, "seeded admin argon2id login must stay intact");

    // 4. WP #1234 preserved & POST /api/v1/work-packages creates #1251
    let (st, wp1234) = send_json(
        &app,
        Method::GET,
        "/api/v1/work-packages/1234",
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "GET WP #1234: {wp1234}");
    assert_eq!(wp1234["id"], 1234);
    assert_eq!(wp1234["subject"], "Critical Core Migration Task");
    assert_eq!(wp1234["hierarchy_path"], "101.102.1234");
    assert!(wp1234["description"]
        .as_str()
        .unwrap()
        .contains("**core**"));

    let proj1_id: i64 =
        sqlx::query_scalar("SELECT id FROM projects WHERE org_id = 1 AND identifier = 'legacy-alpha'")
            .fetch_one(pool)
            .await
            .unwrap();
    let type_task_id: i64 =
        sqlx::query_scalar("SELECT id FROM wp_types WHERE org_id = 1 AND LOWER(name) = 'task'")
            .fetch_one(pool)
            .await
            .unwrap();
    let (st, wp1251) = send_json(
        &app,
        Method::POST,
        "/api/v1/work-packages",
        Some(&alice_tok),
        Some(json!({
            "project_id": proj1_id,
            "type_id": type_task_id,
            "subject": "Post-migration sequence check"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "POST WP #1251: {wp1251}");
    assert_eq!(wp1251["id"], 1251, "MAX(id)+1 must be 1251");

    // 5. ltree hierarchies (projects + work_packages)
    let subtree_proj_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM projects p
         JOIN projects root ON root.org_id = p.org_id AND root.identifier = 'legacy-alpha'
         WHERE p.org_id = 1 AND p.path <@ root.path",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(subtree_proj_count, 3);

    let (st, hier_wps) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages?project_id={proj1_id}&show_hierarchies=true"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let hier_ids: Vec<i64> = hier_wps["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_i64().unwrap())
        .collect();
    assert_eq!(hier_ids, vec![101, 102, 1234, 1251]);

    // 6. JSONB custom fields + Saved Queries execution
    let (st, wp101) = send_json(
        &app,
        Method::GET,
        "/api/v1/work-packages/101",
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wp101["custom_data"]["ref_code"], "LEG-101");
    assert_eq!(
        wp101["custom_data"]["impact_areas"],
        json!(["Backend", "Database"])
    );
    assert_eq!(wp101["custom_data"]["risk_level"], "High");
    assert_eq!(wp101["custom_data"]["story_weight"], 13);
    assert_eq!(wp101["custom_data"]["security_reviewed"], true);

    let proj1_custom: Value =
        sqlx::query_scalar("SELECT custom_data FROM projects WHERE id = $1")
            .bind(proj1_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(proj1_custom["cost_center"], "CC-ALPHA");

    let (st, queries_list) =
        send_json(&app, Method::GET, "/api/v1/queries", Some(&alice_tok), None).await;
    assert_eq!(st, StatusCode::OK);
    let migrated_q = queries_list
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["name"] == "Legacy Critical Ref Query")
        .expect("migrated public query present");
    let filters_encoded = serde_json::to_string(&migrated_q["filters"])
        .unwrap()
        .replace('[', "%5B")
        .replace(']', "%5D")
        .replace('{', "%7B")
        .replace('}', "%7D")
        .replace('"', "%22")
        .replace(':', "%3A")
        .replace(',', "%2C");
    let (st, filtered_wps) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/work-packages?project_id={proj1_id}&filters={filters_encoded}"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "executing migrated query filters: {filtered_wps}");
    assert_eq!(filtered_wps["total"], 1);
    assert_eq!(filtered_wps["items"][0]["id"], 1234);

    // 7. All 8 canonical relation types + lag
    let rel_rows = sqlx::query(
        "SELECT from_id, to_id, relation_type, lag FROM work_package_relations WHERE org_id = 1 ORDER BY relation_type, from_id",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(rel_rows.len(), 8);
    let rels: Vec<(i64, i64, String, Option<i32>)> = rel_rows
        .into_iter()
        .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
        .collect();
    assert!(rels.contains(&(1234, 1240, "blocks".to_string(), None)));
    assert!(rels.contains(&(1240, 1250, "duplicates".to_string(), None)));
    assert!(rels.contains(&(1234, 1250, "requires".to_string(), None)));
    assert!(rels.contains(&(1245, 102, "follows".to_string(), Some(2))));
    assert!(rels.contains(&(102, 1240, "precedes".to_string(), Some(3))));
    assert!(rels.contains(&(102, 101, "relates".to_string(), None)));
    assert!(rels.contains(&(1245, 101, "includes".to_string(), None)));
    assert!(rels.contains(&(1245, 1250, "partof".to_string(), None)));

    let (st, wp1234_rels) = send_json(
        &app,
        Method::GET,
        "/api/v1/work-packages/1234/relations",
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wp1234_rels.as_array().unwrap().len(), 2);

    // 8. Internal Comments (restricted=true) + DeletedUser + Markdown + journal_changes
    let (st, alice_j101) = send_json(
        &app,
        Method::GET,
        "/api/v1/work-packages/101/journals",
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let alice_j101_arr = alice_j101.as_array().unwrap();
    assert_eq!(alice_j101_arr.len(), 3, "Manager sees all 3 journals incl. internal");
    assert_eq!(alice_j101_arr[0]["user_login"], "deleted_user_6");
    assert!(alice_j101_arr[1]["notes"]
        .as_str()
        .unwrap()
        .contains("**risk**"));
    assert_eq!(alice_j101_arr[2]["is_internal"], true);
    let v2_changes = alice_j101_arr[1]["changes"].as_array().unwrap();
    assert!(v2_changes
        .iter()
        .any(|c| c["field_name"] == "custom_field:risk_level" && c["new_value"] == "High"));

    // Bob (Legacy Developer, lacks view_internal_comments) must NOT see restricted=true v3
    let (st, bob_j101) = send_json(
        &app,
        Method::GET,
        "/api/v1/work-packages/101/journals",
        Some(&bob_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let bob_j101_arr = bob_j101.as_array().unwrap();
    assert_eq!(bob_j101_arr.len(), 2);
    assert!(bob_j101_arr.iter().all(|j| j["is_internal"] == false));

    // 9. Attachment SHA-256 download parity across all 3 migrated WorkPackage attachments
    let expected_files = [
        (
            101_i64,
            "architecture-spec.txt",
            source_files.join("attachment/file/1/architecture-spec.txt"),
        ),
        (
            1234_i64,
            "release-checklist.md",
            source_files.join("attachment/file/2/release-checklist.md"),
        ),
        (
            1240_i64,
            "sample-binary.bin",
            source_files.join("attachment/file/3/sample-binary.bin"),
        ),
    ];

    // Admin has access across all projects (including proj 2)
    let (_, adm_login) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "login": "admin", "password": "OpenHelmAdmin123!" })),
    )
    .await;
    let adm_tok = adm_login["access_token"].as_str().unwrap();

    for (wp_id, fname, src_path) in expected_files {
        let (st, atts) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/work-packages/{wp_id}/attachments"),
            Some(adm_tok),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let arr = atts.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["filename"], fname);
        let att_id = arr[0]["id"].as_i64().unwrap();
        let expected_sha = sha256_file_hex(&src_path);
        assert_eq!(arr[0]["sha256"], expected_sha);

        let (dst, clen, bytes) =
            download_bytes(&app, &format!("/api/v1/attachments/{att_id}/download"), adm_tok).await;
        assert_eq!(dst, StatusCode::OK);
        let src_bytes = std::fs::read(&src_path).unwrap();
        assert_eq!(clen, Some(src_bytes.len() as u64));
        assert_eq!(bytes, src_bytes);
        let dl_sha = hex::encode(Sha256::digest(&bytes));
        assert_eq!(dl_sha, expected_sha);
    }

    // 10. M3.2 Working Days, Multi-Active Sprints, Burndown & Kanban Boards parity
    let (st, wd_json) = send_json(
        &app,
        Method::GET,
        "/api/v1/working-days?from=2026-01-01&to=2026-12-31",
        Some(adm_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wd_json["working_days"], json!([1, 2, 3, 4, 6]));
    assert_eq!(wd_json["non_working_days"].as_array().unwrap().len(), 2);

    let active_sprint_cnt: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sprints WHERE org_id = 1 AND status = 'active'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(active_sprint_cnt, 2);

    let (st, bd_json) = send_json(
        &app,
        Method::GET,
        "/api/v1/sprints/1/burndown",
        Some(adm_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(!bd_json["remaining"].as_array().unwrap().is_empty());
    assert!(!bd_json["guideline"].as_array().unwrap().is_empty());

    let (st, boards_json) = send_json(
        &app,
        Method::GET,
        "/api/v1/projects/1/boards",
        Some(adm_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(boards_json.as_array().unwrap().len(), 2);

    // 11. M4.2 v3 Wiki parity (tree, DeletedUser, #id macros, revisions, redirect, SHA-256 attachment, watcher)
    let (st, wiki_pages_json) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{proj1_id}/wiki/pages"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "wiki pages: {wiki_pages_json}");
    let wp_arr = wiki_pages_json.as_array().unwrap();
    assert_eq!(wp_arr.len(), 2);
    let arch_page = wp_arr
        .iter()
        .find(|p| p["slug"] == "architecture-guide")
        .expect("architecture-guide wiki page");
    let arch_page_id = arch_page["id"].as_i64().unwrap();

    // Redirect old-arch -> architecture-guide
    let (st, redir_page) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{proj1_id}/wiki/pages/old-arch"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "wiki redirect: {redir_page}");
    assert_eq!(redir_page["slug"], "architecture-guide");
    assert_eq!(redir_page["redirected_from"], "old-arch");
    assert!(redir_page["content"].as_str().unwrap().contains("#1234"));

    // Revisions & diff
    let (st, revs_json) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/wiki-pages/{arch_page_id}/revisions"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(revs_json.as_array().unwrap().len(), 2);

    // Wiki attachment SHA-256 parity
    let (st, wiki_atts) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/wiki-pages/{arch_page_id}/attachments"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let w_atts = wiki_atts.as_array().unwrap();
    assert_eq!(w_atts.len(), 1);
    assert_eq!(w_atts[0]["filename"], "wiki-diagram.txt");
    let wiki_src_path = source_files.join("attachment/file/6/wiki-diagram.txt");
    let expected_wiki_sha = sha256_file_hex(&wiki_src_path);
    assert_eq!(w_atts[0]["sha256"], expected_wiki_sha);
    let wiki_att_id = w_atts[0]["id"].as_i64().unwrap();
    let (dst, _, w_bytes) = download_bytes(
        &app,
        &format!("/api/v1/attachments/{wiki_att_id}/download"),
        &alice_tok,
    )
    .await;
    assert_eq!(dst, StatusCode::OK);
    assert_eq!(w_bytes, std::fs::read(&wiki_src_path).unwrap());

    // WikiPage watcher migrated
    let wiki_watch_cnt: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM watchers WHERE org_id = 1 AND watchable_type = 'WikiPage' AND watchable_id = $1",
    )
    .bind(arch_page_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(wiki_watch_cnt, 1);

    // 12. M4.2 v3 Time & Costs parity (activities, rates, currency HKD, start_time TZ, TimeEntry custom_data, soft-deleted cost_type, report totals)
    let (st, tc_rep) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/reports/time-costs?project_id={proj1_id}"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "tc report: {tc_rep}");
    assert_eq!(tc_rep["entries"].as_array().unwrap().len(), 4);
    assert_eq!(tc_rep["totals"]["total_hours"], 4.0);
    assert_eq!(tc_rep["totals"]["total_units"], 5.0);
    assert_eq!(tc_rep["totals"]["total_labor_cost"], 695.0); // 2.5*150 + 320
    assert_eq!(tc_rep["totals"]["total_material_cost"], 199.0); // 4*25 + 99
    assert_eq!(tc_rep["totals"]["total_cost"], 894.0);

    // Verify TimeEntry start_time UTC (09:30 Asia/Hong_Kong -> 01:30 UTC) + custom_data billing_tag
    let (st, te_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/time-entries?project_id={proj1_id}"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let te_items = te_list["items"].as_array().unwrap();
    assert_eq!(te_items.len(), 2);
    let te_arch = te_items
        .iter()
        .find(|t| t["comments"] == "Architecture review")
        .unwrap();
    assert!(te_arch["start_time"].as_str().unwrap().contains("01:30:00"));
    assert_eq!(te_arch["custom_data"]["billing_tag"], "BILL-ALPHA");

    // 13. M4.2 v3 Dashboards (MyPage & ProjectOverview) with OOS widgets skipped
    let (st, my_page) = send_json(
        &app,
        Method::GET,
        "/api/v1/dashboards/my-page",
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "my-page: {my_page}");
    let mp_widgets = my_page["widgets"].as_array().unwrap();
    assert_eq!(mp_widgets.len(), 2);
    assert!(mp_widgets.iter().any(|w| w["identifier"] == "my_work_packages"));
    assert!(mp_widgets
        .iter()
        .any(|w| w["identifier"] == "custom_text" && w["options"]["markdown"] == "Hello **Team**"));
    assert!(!mp_widgets.iter().any(|w| w["identifier"] == "documents"));

    let (st, proj_ov) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/projects/{proj1_id}/overview"),
        Some(&alice_tok),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "project overview: {proj_ov}");
    let ov_widgets = proj_ov["widgets"].as_array().unwrap();
    assert_eq!(ov_widgets.len(), 2);
    assert!(ov_widgets.iter().any(|w| w["identifier"] == "project_description"));
    assert!(ov_widgets.iter().any(|w| w["identifier"] == "subprojects"));
    assert!(!ov_widgets.iter().any(|w| w["identifier"] == "news"));

    // 14. Post-migration v3 sequence continuity (POST new wiki page + time entry + cost entry)
    let (st, new_wiki) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/projects/{proj1_id}/wiki/pages"),
        Some(&alice_tok),
        Some(json!({
            "title": "Post Migration Page",
            "text": "Created after sequence calibration"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "post-migrate wiki: {new_wiki}");

    let act_id: i64 = sqlx::query_scalar(
        "SELECT id FROM time_entry_activities WHERE org_id = 1 AND active = TRUE ORDER BY id ASC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let (st, new_te) = send_json(
        &app,
        Method::POST,
        "/api/v1/time-entries",
        Some(&alice_tok),
        Some(json!({
            "project_id": proj1_id,
            "work_package_id": 1234,
            "activity_id": act_id,
            "hours": 1.0,
            "spent_on": "2026-12-20",
            "comments": "Post-migrate seq test"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "post-migrate time entry: {new_te}");

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_handles_deleted_historical_journal_status_without_panic() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_del_jstatus").await;
    let source_files = fixture_dir().join("files");

    // Simulate deleted historical status_id = 999 and type_id = 999 in work_package_journals
    sqlx::query("UPDATE work_package_journals SET status_id = 999 WHERE id = 1")
        .execute(legacy.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE work_package_journals SET type_id = 999 WHERE id = 4")
        .execute(legacy.pool())
        .await
        .unwrap();

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .expect("execute openhelm-migrate with deleted historical journal status");

    assert!(
        out.status.success(),
        "migration with deleted historical journal status_id must succeed without panic: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let report_str = std::fs::read_to_string(&target.report_path).unwrap();
    let report: Value = serde_json::from_str(&report_str).unwrap();
    assert_eq!(report["status"], "live_ok");
    assert_eq!(report["tables"]["journals"]["migrated_count"], 9);

    let warnings = report["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("status_id=999")),
        "expected warning for deleted status_id=999, got {warnings:?}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("type_id=999")),
        "expected warning for deleted type_id=999, got {warnings:?}"
    );

    let journal_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM journals WHERE org_id = 1")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(journal_count, 9);

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_rejects_invalid_source_files_and_missing_attachments_in_live_mode() {
    let legacy = EphemeralLegacyDb::create(true).await;
    let target = EphemeralTargetDb::create("openhelm_test_bad_files").await;
    let missing_dir = std::env::temp_dir().join(format!("nonexistent-files-{}", Uuid::new_v4().simple()));
    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");

    // 1. Nonexistent --source-files in --dry-run must fail non-zero
    let dry_bad = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            missing_dir.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(
        !dry_bad.status.success(),
        "expected non-zero exit for nonexistent --source-files in --dry-run"
    );
    let dry_err = String::from_utf8_lossy(&dry_bad.stderr);
    assert!(
        dry_err.contains("Source files directory does not exist"),
        "unexpected error message: {dry_err}"
    );

    // 2. Nonexistent --source-files in live mode must fail non-zero
    let live_bad = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            missing_dir.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        !live_bad.status.success(),
        "expected non-zero exit for nonexistent --source-files in live mode"
    );

    // 3. Valid --source-files with missing attachment id=99 in live mode must fail cleanly & roll back
    let valid_files = fixture_dir().join("files");
    let live_missing = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            valid_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        !live_missing.status.success(),
        "live migration with missing attachment id=99 must fail instead of returning live_ok"
    );
    let live_err = String::from_utf8_lossy(&live_missing.stderr);
    assert!(
        live_err.contains("missing-file.png") && live_err.contains("id=99"),
        "expected missing attachment error details, got: {live_err}"
    );

    let wp_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_packages")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(wp_count, 0, "failed live migration must roll back target DB");
    assert!(
        !target.files_dir.exists() || std::fs::read_dir(&target.files_dir).unwrap().next().is_none(),
        "failed live migration must remove copied partial files"
    );

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_org_id_2_calibrates_organizations_sequence_and_isolates_tenant() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_org2").await;
    let source_files = fixture_dir().join("files");

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "2",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "live migration with --org-id 2 failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert!(report["sequences_calibrated"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s == "organizations"));

    // Inserting a new organization without explicit ID must succeed with id=3 (not collide with id=2)
    let next_org_id: i64 = sqlx::query_scalar(
        "INSERT INTO organizations (slug, name) VALUES ('org-3', 'Organization 3') RETURNING id",
    )
    .fetch_one(target.pool())
    .await
    .expect("organizations_id_seq must be calibrated so new org insert succeeds");
    assert_eq!(next_org_id, 3);

    let org2_wps: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM work_packages WHERE org_id = 2")
            .fetch_one(target.pool())
            .await
            .unwrap();
    assert_eq!(org2_wps, 6);

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_guards_optional_columns_unknown_status_layout_and_empty_db() {
    let source_files = fixture_dir().join("files");
    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");

    // 1. Empty source DB must fail --dry-run non-zero
    let empty_legacy = EphemeralLegacyDb::create_empty().await;
    let target_empty = EphemeralTargetDb::create("openhelm_test_empty_src").await;
    let empty_dry = Command::new(bin)
        .args([
            "--source-pg",
            &empty_legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target_empty.db_url,
            "--target-files",
            target_empty.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(
        !empty_dry.status.success(),
        "empty source DB must fail --dry-run instead of returning dry_run_ok"
    );
    let empty_err = String::from_utf8_lossy(&empty_dry.stderr);
    assert!(
        empty_err.contains("missing required legacy table"),
        "unexpected empty DB error: {empty_err}"
    );
    target_empty.cleanup().await;
    empty_legacy.cleanup().await;

    // 2. Missing optional OP columns must migrate cleanly
    let legacy_old = EphemeralLegacyDb::create(false).await;
    let target_old = EphemeralTargetDb::create("openhelm_test_old_cols").await;
    for ddl in [
        "ALTER TABLE statuses DROP COLUMN excluded_from_totals, DROP COLUMN is_readonly",
        "ALTER TABLE work_packages DROP COLUMN derived_remaining_hours, DROP COLUMN derived_done_ratio, DROP COLUMN ignore_non_working_days",
        "ALTER TABLE journals DROP COLUMN restricted, DROP COLUMN cause",
        "ALTER TABLE custom_fields DROP COLUMN admin_only",
    ] {
        sqlx::query(ddl).execute(legacy_old.pool()).await.unwrap();
    }
    let old_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy_old.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target_old.db_url,
            "--target-files",
            target_old.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
        ])
        .output()
        .unwrap();
    assert!(
        old_out.status.success(),
        "migration with missing optional OP columns failed: {}",
        String::from_utf8_lossy(&old_out.stderr)
    );

    // 3. Unknown status layout (neither is_closed nor category) must fail cleanly in live mode
    let target_unk = EphemeralTargetDb::create("openhelm_test_unk_stat").await;
    sqlx::query("ALTER TABLE statuses DROP COLUMN is_closed")
        .execute(legacy_old.pool())
        .await
        .unwrap();
    let unk_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy_old.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target_unk.db_url,
            "--target-files",
            target_unk.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
        ])
        .output()
        .unwrap();
    assert!(!unk_out.status.success());
    let unk_err = String::from_utf8_lossy(&unk_out.stderr);
    assert!(
        unk_err.contains("status_layout=unknown"),
        "expected descriptive unknown status_layout error, got: {unk_err}"
    );

    target_unk.cleanup().await;
    target_old.cleanup().await;
    legacy_old.cleanup().await;
}

#[tokio::test]
async fn t_migrate_disambiguates_case_variant_logins_warns_group_assignee_and_reconciles_counts() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_case_login").await;
    let source_files = fixture_dir().join("files");

    // Add case-variant duplicate login + assign WP #1250 to Group id=10
    sqlx::query(
        "INSERT INTO users (id, login, firstname, lastname, mail, admin, status, language, type)
         VALUES (99, 'LEGACY_ALICE', 'Alice2', 'Case', 'alice2@legacy.example.org', FALSE, 1, 'en', 'User')",
    )
    .execute(legacy.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE work_packages SET assigned_to_id = 10 WHERE id = 1250")
        .execute(legacy.pool())
        .await
        .unwrap();

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "migration failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();

    // Case-variant user must be disambiguated to legacy_alice_99 and actually inserted
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE org_id = 1")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(user_count, 7);
    let disambig_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE org_id = 1 AND login = 'legacy_alice_99')",
    )
    .fetch_one(target.pool())
    .await
    .unwrap();
    assert!(disambig_exists);

    // Group assignee warning emitted and assigned_to_id nulled
    let warnings = report["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap_or("").contains("assigned_to_id=10")),
        "expected Group assignee warning, got {warnings:?}"
    );

    // Every table in report.tables must satisfy migrated_count + skipped_count == source_count
    let tables = report["tables"].as_object().unwrap();
    for (name, entry) in tables {
        let src = entry["source_count"].as_i64().unwrap();
        let mig = entry["migrated_count"].as_i64().unwrap();
        let skip = entry["skipped_count"].as_i64().unwrap();
        assert_eq!(
            mig + skip,
            src,
            "table '{name}' accounting mismatch: migrated({mig}) + skipped({skip}) != source({src})"
        );
    }

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_classic_version_settings_sprints_and_optional_agile_tables_absent() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_classic_sprints").await;
    let source_files = fixture_dir().join("files");

    // Simulate a classic schema where modern sprints/grids tables are absent
    // and sprint backlogs use `version_settings` (display IN (2, 3)).
    for stmt in [
        "DROP TABLE IF EXISTS ordered_work_packages, grid_widgets, grids, sprint_goals CASCADE",
        "ALTER TABLE work_packages DROP COLUMN IF EXISTS sprint_id",
        "ALTER TABLE work_package_journals DROP COLUMN IF EXISTS sprint_id",
        "DROP TABLE IF EXISTS sprints CASCADE",
        "DELETE FROM queries WHERE COALESCE(hidden, FALSE) = TRUE",
        "INSERT INTO version_settings (project_id, version_id, display) VALUES (1, 1, 2), (1, 2, 3)",
    ] {
        sqlx::query(stmt).execute(legacy.pool()).await.unwrap();
    }

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "classic version_settings migration failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert_eq!(report["status"], "live_ok");
    assert_eq!(report["tables"]["sprints"]["migrated_count"], 2);
    assert_eq!(report["tables"]["boards"]["migrated_count"], 0);
    assert_eq!(report["tables"]["board_columns"]["migrated_count"], 0);
    assert_eq!(report["tables"]["board_cards"]["migrated_count"], 0);

    let sprint_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sprints WHERE org_id = 1")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(sprint_count, 2);

    // WPs #101, #102, #1234 had version_id = 1, so classic fallback links them to migrated sprint 'v1.0-legacy'
    let linked_to_v1_sprint: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM work_packages wp
         JOIN sprints s ON s.id = wp.sprint_id
         WHERE wp.org_id = 1 AND s.name = 'v1.0-legacy'",
    )
    .fetch_one(target.pool())
    .await
    .unwrap();
    assert_eq!(linked_to_v1_sprint, 3);

    for (name, entry) in report["tables"].as_object().unwrap() {
        let src = entry["source_count"].as_i64().unwrap();
        let mig = entry["migrated_count"].as_i64().unwrap();
        let skip = entry["skipped_count"].as_i64().unwrap();
        assert_eq!(mig + skip, src, "table '{name}' accounting mismatch");
    }

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_empty_sprints_table_falls_back_to_version_settings_in_dry_run_and_live() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_empty_sprints_vs").await;
    let source_files = fixture_dir().join("files");

    // Keep `sprints` table present with 0 rows while `version_settings` has display IN (2, 3)
    for stmt in [
        "UPDATE work_packages SET sprint_id = NULL",
        "UPDATE work_package_journals SET sprint_id = NULL",
        "DELETE FROM sprints",
        "DELETE FROM queries WHERE COALESCE(hidden, FALSE) = TRUE",
        "INSERT INTO version_settings (project_id, version_id, display) VALUES (1, 1, 2), (1, 2, 3)",
    ] {
        sqlx::query(stmt).execute(legacy.pool()).await.unwrap();
    }

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");

    let dry_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--dry-run",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        dry_out.status.success(),
        "dry-run failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&dry_out.stdout),
        String::from_utf8_lossy(&dry_out.stderr)
    );
    let dry_report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert_eq!(dry_report["status"], "dry_run_ok");
    assert_eq!(dry_report["tables"]["sprints"]["source_count"], 2);
    assert_eq!(dry_report["tables"]["sprints"]["migrated_count"], 2);

    let live_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        live_out.status.success(),
        "live migration failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&live_out.stdout),
        String::from_utf8_lossy(&live_out.stderr)
    );
    let live_report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert_eq!(live_report["status"], "live_ok");
    assert_eq!(live_report["tables"]["sprints"]["source_count"], 2);
    assert_eq!(live_report["tables"]["sprints"]["migrated_count"], 2);
    assert_eq!(live_report["tables"]["sprints"]["skipped_count"], 0);

    let sprint_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sprints WHERE org_id = 1")
        .fetch_one(target.pool())
        .await
        .unwrap();
    assert_eq!(sprint_count, 2);

    for (name, entry) in live_report["tables"].as_object().unwrap() {
        let src = entry["source_count"].as_i64().unwrap();
        let mig = entry["migrated_count"].as_i64().unwrap();
        let skip = entry["skipped_count"].as_i64().unwrap();
        assert_eq!(mig + skip, src, "table '{name}' accounting mismatch");
    }

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_v3_schema_drift_classic_wiki_and_modern_entity_entries() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_v3_drift").await;
    let source_files = fixture_dir().join("files");

    // 1. Transform Wiki to classic `wiki_contents` + `wiki_content_versions` (drop `wiki_pages.text` & `wiki_page_journals`)
    // 2. Transform `time_entries` & `cost_entries` to 2026.09+ `entity_type`/`entity_id` layout (drop `work_package_id`)
    for stmt in [
        "CREATE TABLE wiki_contents (
            id BIGSERIAL PRIMARY KEY,
            page_id BIGINT NOT NULL REFERENCES wiki_pages(id) ON DELETE CASCADE,
            author_id BIGINT NOT NULL REFERENCES users(id),
            text TEXT NOT NULL DEFAULT '',
            comments VARCHAR(255),
            version INTEGER NOT NULL DEFAULT 1,
            lock_version INTEGER NOT NULL DEFAULT 0,
            updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
        )",
        "CREATE TABLE wiki_content_versions (
            id BIGSERIAL PRIMARY KEY,
            wiki_content_id BIGINT NOT NULL,
            page_id BIGINT NOT NULL REFERENCES wiki_pages(id) ON DELETE CASCADE,
            author_id BIGINT NOT NULL REFERENCES users(id),
            data BYTEA NOT NULL,
            comments VARCHAR(255),
            version INTEGER NOT NULL DEFAULT 1,
            updated_at TIMESTAMP WITHOUT TIME ZONE NOT NULL DEFAULT NOW()
        )",
        "INSERT INTO wiki_contents (id, page_id, author_id, text, comments, version) VALUES
            (10, 1, 6, '<p>Classic Home Content #101</p>', 'Classic v1', 1),
            (11, 2, 2, 'Classic Architecture v2 #1234', 'Classic v2', 2)",
        "INSERT INTO wiki_content_versions (id, wiki_content_id, page_id, author_id, data, comments, version) VALUES
            (1, 10, 1, 6, convert_to('<p>Classic Home Content #101</p>', 'UTF8'), 'Classic v1', 1),
            (2, 11, 2, 2, convert_to('Classic Arch v1', 'UTF8'), 'Classic v1', 1),
            (3, 11, 2, 2, convert_to('Classic Architecture v2 #1234', 'UTF8'), 'Classic v2', 2)",
        "DELETE FROM journals WHERE journable_type = 'WikiPage'",
        "DROP TABLE wiki_page_journals",
        "ALTER TABLE wiki_pages DROP COLUMN text",
        "UPDATE attachments SET container_type = 'WikiContent', container_id = 11 WHERE id = 6",
        "UPDATE time_entries SET entity_type = 'WorkPackage', entity_id = work_package_id WHERE work_package_id IS NOT NULL",
        "UPDATE cost_entries SET entity_type = 'WorkPackage', entity_id = work_package_id WHERE work_package_id IS NOT NULL",
        "ALTER TABLE time_entries DROP COLUMN work_package_id",
        "ALTER TABLE cost_entries DROP COLUMN work_package_id",
    ] {
        sqlx::query(stmt).execute(legacy.pool()).await.unwrap();
    }

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "v3 drift migration failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert_eq!(report["status"], "live_ok");
    assert_eq!(report["tables"]["wiki_contents"]["migrated_count"], 2);
    assert_eq!(report["tables"]["wiki_content_revisions"]["migrated_count"], 3);
    assert_eq!(report["tables"]["attachments"]["migrated_count"], 4);

    let pool = target.pool();
    // Classic WikiContent attachment resolved back to WikiPage #2
    let wiki_att_cnt: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM attachments WHERE org_id = 1 AND container_type = 'WikiPage'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(wiki_att_cnt, 1);

    // Entity_type/entity_id time & cost entries still linked to #101 and #1234
    let te_wps: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT work_package_id FROM time_entries WHERE org_id = 1 ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(te_wps, vec![Some(101), Some(1234)]);

    let ce_wps: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT work_package_id FROM cost_entries WHERE org_id = 1 ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(ce_wps, vec![Some(1234), Some(101)]);

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t_migrate_v3_org_id_2_isolation() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_v3_org2").await;
    let source_files = fixture_dir().join("files");

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");
    let out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            source_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "2",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "org_id=2 migration failed: stdout={}, stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let pool = target.pool();
    for tbl in [
        "wikis",
        "wiki_pages",
        "wiki_contents",
        "wiki_content_revisions",
        "wiki_redirects",
        "time_entry_activities",
        "project_time_entry_activities",
        "hourly_rates",
        "cost_types",
        "cost_rates",
        "time_entries",
        "cost_entries",
        "grids",
        "grid_widgets",
    ] {
        let org2_cnt: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM {tbl} WHERE org_id = 2"
        ))
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(org2_cnt > 0, "Expected org_id=2 rows in {tbl}");

        let org1_cnt: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM {tbl} WHERE org_id = 1"
        ))
        .fetch_one(pool)
        .await
        .unwrap();
        // org_id=1 only has pre-seeded 5 global time_entry_activities (everything else 0)
        if tbl == "time_entry_activities" {
            assert_eq!(org1_cnt, 5);
        } else {
            assert_eq!(org1_cnt, 0, "Leak into org_id=1 detected for {tbl}");
        }
    }

    target.cleanup().await;
    legacy.cleanup().await;
}

#[tokio::test]
async fn t5_mig_01_size_mismatch_and_setval_sequences_and_attribute_groups() {
    let legacy = EphemeralLegacyDb::create(false).await;
    let target = EphemeralTargetDb::create("openhelm_test_t5_mig").await;

    // Copy fixture files to a temp source_files dir and corrupt attachment #1 (truncate to 5 bytes)
    let tmp_src_files =
        std::env::temp_dir().join(format!("openhelm-t5-src-files-{}", Uuid::new_v4().simple()));
    fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let dst_path = dst.join(entry.file_name());
            if ty.is_dir() {
                copy_dir_all(&entry.path(), &dst_path)?;
            } else {
                std::fs::copy(entry.path(), dst_path)?;
            }
        }
        Ok(())
    }
    copy_dir_all(&fixture_dir().join("files"), &tmp_src_files).expect("copy fixture files");

    let att1_path = tmp_src_files.join("attachment/file/1/architecture-spec.txt");
    std::fs::write(&att1_path, b"short").expect("corrupt attachment 1");

    // Also inject YAML attribute_groups into legacy types id=4 ('Legacy Custom Type', not pre-seeded) to verify T5-MIG-03 pipeline parity
    sqlx::query(
        "UPDATE types SET attribute_groups = $1 WHERE id = 4",
    )
    .bind("---\n- - Details\n  - - :subject\n    - :description\n")
    .execute(legacy.pool())
    .await
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_openhelm-migrate");

    // 1. --dry-run must return dry_run_warnings with size_mismatches >= 1
    let dry_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            tmp_src_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--dry-run",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(dry_out.status.success(), "dry-run failed: {}", String::from_utf8_lossy(&dry_out.stderr));
    let dry_report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert_eq!(dry_report["status"], "dry_run_warnings");
    assert!(dry_report["attachments_audit"]["size_mismatches"].as_i64().unwrap() >= 1);
    assert!(!dry_report["warnings"].as_array().unwrap().is_empty());

    // 2. Live run WITHOUT --allow-size-mismatch MUST fail and leave target work_packages empty
    let fail_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            tmp_src_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
        ])
        .output()
        .unwrap();
    assert!(!fail_out.status.success(), "Expected live migration to abort on size mismatch");
    let wp_cnt_after_abort: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM work_packages WHERE org_id = 1")
            .fetch_one(target.pool())
            .await
            .unwrap();
    assert_eq!(wp_cnt_after_abort, 0, "Aborted migration must roll back DB writes");

    // 3. Live run WITH --allow-size-mismatch succeeds with warning and preserves YAML attribute_groups
    let allow_out = Command::new(bin)
        .args([
            "--source-pg",
            &legacy.db_url,
            "--source-files",
            tmp_src_files.to_str().unwrap(),
            "--target-pg",
            &target.db_url,
            "--target-files",
            target.files_dir.to_str().unwrap(),
            "--org-id",
            "1",
            "--allow-size-mismatch",
            "--report-json",
            target.report_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        allow_out.status.success(),
        "Allowed size mismatch live run failed: {}",
        String::from_utf8_lossy(&allow_out.stderr)
    );
    let allow_report: Value =
        serde_json::from_str(&std::fs::read_to_string(&target.report_path).unwrap()).unwrap();
    assert_eq!(allow_report["status"], "live_ok");
    assert!(allow_report["attachments_audit"]["size_mismatches"].as_i64().unwrap() >= 1);
    assert!(allow_report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap_or("").contains("size mismatch")));

    let attr_groups: Value = sqlx::query_scalar(
        "SELECT attribute_groups FROM wp_types WHERE org_id = 1 AND name = 'Legacy Custom Type' LIMIT 1",
    )
    .fetch_one(target.pool())
    .await
    .unwrap();
    assert_ne!(attr_groups, json!([]), "Legacy YAML attribute_groups must be preserved");

    // 4. Post-migration setval sequence verification across custom_fields, journals, boards, wiki_pages, time_entries
    let pool = target.pool();
    let max_cf: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM custom_fields")
        .fetch_one(pool)
        .await
        .unwrap();
    let new_cf_id: i64 = sqlx::query_scalar(
        "INSERT INTO custom_fields (org_id, customized_type, field_key, name, field_format)
         VALUES (1, 'WorkPackage', 't5_post_mig_cf', 'T5 CF', 'text')
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(new_cf_id > max_cf);

    let max_j: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM journals")
        .fetch_one(pool)
        .await
        .unwrap();
    let some_user: i64 = sqlx::query_scalar("SELECT id FROM users WHERE org_id = 1 ORDER BY id LIMIT 1")
        .fetch_one(pool)
        .await
        .unwrap();
    let new_j_id: i64 = sqlx::query_scalar(
        "INSERT INTO journals (org_id, journable_type, journable_id, user_id, version, notes, validity_period)
         VALUES (
             1,
             'WorkPackage',
             999999,
             $1,
             99,
             'Post-migration sequence test',
             tstzrange('1999-01-01 00:00:00Z'::timestamptz, '1999-01-02 00:00:00Z'::timestamptz, '[)')
         )
         RETURNING id",
    )
    .bind(some_user)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(new_j_id > max_j);

    let max_b: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM boards")
        .fetch_one(pool)
        .await
        .unwrap();
    let some_proj: i64 = sqlx::query_scalar("SELECT id FROM projects WHERE org_id = 1 ORDER BY id LIMIT 1")
        .fetch_one(pool)
        .await
        .unwrap();
    let new_b_id: i64 = sqlx::query_scalar(
        "INSERT INTO boards (org_id, project_id, name, board_mode)
         VALUES (1, $1, 'Post-migration Board', 'free')
         RETURNING id",
    )
    .bind(some_proj)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(new_b_id > max_b);

    let max_wiki_p: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM wiki_pages")
        .fetch_one(pool)
        .await
        .unwrap();
    let (some_wiki, some_wiki_proj): (i64, i64) = sqlx::query_as(
        "SELECT id, project_id FROM wikis WHERE org_id = 1 ORDER BY id LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let new_wiki_p_id: i64 = sqlx::query_scalar(
        "INSERT INTO wiki_pages (org_id, wiki_id, project_id, title, slug, author_id)
         VALUES (1, $1, $2, 'Post Mig Wiki', 'post-mig-wiki', $3)
         RETURNING id",
    )
    .bind(some_wiki)
    .bind(some_wiki_proj)
    .bind(some_user)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(new_wiki_p_id > max_wiki_p);

    let max_te: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM time_entries")
        .fetch_one(pool)
        .await
        .unwrap();
    let some_act: i64 = sqlx::query_scalar("SELECT id FROM time_entry_activities WHERE org_id = 1 ORDER BY id LIMIT 1")
        .fetch_one(pool)
        .await
        .unwrap();
    let new_te_id: i64 = sqlx::query_scalar(
        "INSERT INTO time_entries (org_id, project_id, user_id, logged_by_id, activity_id, hours, spent_on)
         VALUES (1, $1, $2, $2, $3, 1.5, '2026-12-25'::date)
         RETURNING id",
    )
    .bind(some_proj)
    .bind(some_user)
    .bind(some_act)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(new_te_id > max_te);

    let _ = std::fs::remove_dir_all(&tmp_src_files);
    target.cleanup().await;
    legacy.cleanup().await;
}
