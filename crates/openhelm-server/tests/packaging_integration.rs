use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use openhelm_db::{create_pool, run_migrations, DbConfig};
use openhelm_server::build_router_and_openapi;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use serde_json::Value;
use std::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

static ENV_LOCK: Mutex<()> = Mutex::new(());

async fn setup_state() -> AppState {
    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://openhelm:openhelm_dev_pw@localhost:5432/openhelm".to_string()
    });
    let pool = create_pool(&DbConfig::from_url(db_url)).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let cfg = ServerConfig::from_env();
    AppState::new(pool, cfg).unwrap()
}

#[tokio::test]
async fn t_m5_2_spa_fallback_mime_cache_head_and_precedence() {
    let state = setup_state().await;

    let tmp_dir = std::env::temp_dir().join(format!("openhelm_pkg_test_{}", Uuid::new_v4()));
    std::fs::create_dir_all(tmp_dir.join("i18n")).unwrap();
    std::fs::create_dir_all(tmp_dir.join("media")).unwrap();

    let index_html = "<!doctype html><html><body><oh-root></oh-root></body></html>";
    let main_js = "console.log('openhelm-bundle');";
    let styles_css = "body { color: #111; }";
    let zh_json = r#"{"app":{"title":"OpenHelm"}}"#;
    let woff2_bytes = b"wOF2mockfontbytes";
    let eot_bytes = b"mockeot";
    let wasm_bytes = b"\0asm\x01\0\0\0";
    let manifest_json = r#"{"name":"OpenHelm"}"#;
    let ico_bytes = b"\0\0\x01\0";

    std::fs::write(tmp_dir.join("index.html"), index_html).unwrap();
    std::fs::write(tmp_dir.join("main-ABC12345.js"), main_js).unwrap();
    std::fs::write(tmp_dir.join("styles-XYZ98765.css"), styles_css).unwrap();
    std::fs::write(tmp_dir.join("i18n/zh-HK.json"), zh_json).unwrap();
    std::fs::write(tmp_dir.join("media/primeicons-12345678.woff2"), woff2_bytes).unwrap();
    std::fs::write(tmp_dir.join("media/primeicons-12345678.eot"), eot_bytes).unwrap();
    std::fs::write(tmp_dir.join("worker.wasm"), wasm_bytes).unwrap();
    std::fs::write(tmp_dir.join("app.webmanifest"), manifest_json).unwrap();
    std::fs::write(tmp_dir.join("favicon.ico"), ico_bytes).unwrap();

    let (app, api) = {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var("OPENHELM_FRONTEND_DIR", &tmp_dir);
        let built = build_router_and_openapi(state);
        std::env::remove_var("OPENHELM_FRONTEND_DIR");
        built
    };

    // 1. OpenAPI route parity includes /healthz, /api/v1/*, and /scim/v2/*
    let openapi_json: Value = serde_json::to_value(&api).unwrap();
    let paths = openapi_json["paths"].as_object().unwrap();
    assert!(paths.contains_key("/healthz"));
    assert!(paths.contains_key("/api/v1/work-packages"));
    assert!(paths.contains_key("/scim/v2/Users"));
    assert!(paths.contains_key("/scim/v2/Users/{id}"));
    assert!(paths.contains_key("/scim/v2/ServiceProviderConfig"));
    assert!(paths.contains_key("/scim/v2/ResourceTypes"));
    assert!(paths.contains_key("/scim/v2/Schemas"));

    // Live /api-docs/openapi.json matches
    let resp_oa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api-docs/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_oa.status(), StatusCode::OK);
    let oa_bytes = resp_oa.into_body().collect().await.unwrap().to_bytes();
    let oa_live: Value = serde_json::from_slice(&oa_bytes).unwrap();
    assert!(oa_live["paths"]["/scim/v2/Users"].is_object());

    // 2. SPA client deep-links return 200 text/html; charset=utf-8 + Cache-Control: no-cache
    for route in [
        "/",
        "/projects",
        "/my/page",
        "/projects/demo/work-packages/details/1/overview",
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(route)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "GET {route}");
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap(),
            "text/html; charset=utf-8"
        );
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .unwrap()
                .to_str()
                .unwrap(),
            "no-cache"
        );
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body.as_ref(), index_html.as_bytes());
    }

    // 3. HEAD requests return 200 with Content-Length and empty body
    let head_spa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::HEAD)
                .uri("/projects")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(head_spa.status(), StatusCode::OK);
    assert_eq!(
        head_spa
            .headers()
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap(),
        index_html.len().to_string()
    );
    assert!(head_spa
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .is_empty());

    let head_js = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::HEAD)
                .uri("/main-ABC12345.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(head_js.status(), StatusCode::OK);
    assert_eq!(
        head_js
            .headers()
            .get(header::CONTENT_LENGTH)
            .unwrap()
            .to_str()
            .unwrap(),
        main_js.len().to_string()
    );
    assert!(head_js
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .is_empty());

    // 4. Static assets MIME + Cache-Control rules
    for (uri, expected_mime, expected_cc) in [
        (
            "/main-ABC12345.js",
            "application/javascript; charset=utf-8",
            "public, max-age=31536000, immutable",
        ),
        (
            "/styles-XYZ98765.css",
            "text/css; charset=utf-8",
            "public, max-age=31536000, immutable",
        ),
        (
            "/media/primeicons-12345678.woff2",
            "font/woff2",
            "public, max-age=31536000, immutable",
        ),
        (
            "/media/primeicons-12345678.eot",
            "application/vnd.ms-fontobject",
            "public, max-age=31536000, immutable",
        ),
        (
            "/worker.wasm",
            "application/wasm",
            "public, max-age=3600",
        ),
        (
            "/app.webmanifest",
            "application/manifest+json",
            "public, max-age=3600",
        ),
        (
            "/i18n/zh-HK.json",
            "application/json; charset=utf-8",
            "no-cache",
        ),
        ("/favicon.ico", "image/x-icon", "public, max-age=3600"),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "GET {uri}");
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap(),
            expected_mime,
            "MIME for {uri}"
        );
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .unwrap()
                .to_str()
                .unwrap(),
            expected_cc,
            "Cache-Control for {uri}"
        );
    }

    // 5. Missing i18n/media, non-GET SPA, and reserved prefixes return JSON 404 (never index.html)
    for (uri, expected_ct_substr) in [
        ("/api/v1/does-not-exist", "application/json"),
        ("/api-docs/nope", "application/json"),
        ("/scim/v2/does-not-exist", "application/scim+json"),
        ("/i18n/missing.json", "application/json"),
        ("/media/missing.woff2", "application/json"),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "404 for {uri}");
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(
            ct.contains(expected_ct_substr),
            "expected {expected_ct_substr} for {uri}, got {ct}"
        );
    }

    let post_spa = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/projects")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(post_spa.status(), StatusCode::NOT_FOUND);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn t_m5_2_embedded_frontend_serves_built_angular_bundle() {
    let state = setup_state().await;

    let (app, _) = {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var("OPENHELM_FRONTEND_DIR");
        build_router_and_openapi(state)
    };

    // Only assert embedded assets if Angular dist/openhelm/browser exists at build/run time
    let dist_index = std::path::Path::new("../../frontend/dist/openhelm/browser/index.html");
    if dist_index.is_file() {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/projects")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap(),
            "text/html; charset=utf-8"
        );
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert!(String::from_utf8_lossy(&body).contains("<oh-root></oh-root>"));

        let resp_i18n = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/i18n/zh-HK.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_i18n.status(), StatusCode::OK);
        assert_eq!(
            resp_i18n
                .headers()
                .get(header::CACHE_CONTROL)
                .unwrap()
                .to_str()
                .unwrap(),
            "no-cache"
        );
    }
}
