pub mod config;
pub mod mail;
pub mod webhooks;
pub mod error;
pub mod exports;
pub mod extractors;
pub mod routes;
pub mod state;

use crate::error::ApiError;
use axum::body::Body;
use axum::extract::DefaultBodyLimit;
use axum::http::{header, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use openhelm_core::CoreError;
use rust_embed::RustEmbed;
use state::AppState;
use std::borrow::Cow;
use std::path::{Component, Path as StdPath, PathBuf};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

struct BearerSecurityAddon;

impl Modify for BearerSecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("JWT")
                        .build(),
                ),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "OpenHelm API",
        version = "0.1.0",
        description = "OpenHelm clean-room project management platform REST API"
    ),
    modifiers(&BearerSecurityAddon)
)]
pub struct ApiDoc;

#[derive(RustEmbed)]
#[folder = "../../frontend/dist/openhelm/browser"]
#[allow_missing = true]
struct EmbeddedFrontend;

#[derive(Clone)]
enum FrontendSource {
    Disk(PathBuf),
    Embedded,
}

fn resolve_frontend_source() -> Option<FrontendSource> {
    if let Some(dir_override) = std::env::var("OPENHELM_FRONTEND_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        let candidate = PathBuf::from(dir_override);
        if candidate.is_dir() && candidate.join("index.html").is_file() {
            return std::fs::canonicalize(&candidate).ok().map(FrontendSource::Disk);
        }
        return None;
    }

    if EmbeddedFrontend::get("index.html").is_some() {
        return Some(FrontendSource::Embedded);
    }

    let disk_fallback = PathBuf::from("frontend/dist/openhelm/browser");
    if disk_fallback.is_dir() && disk_fallback.join("index.html").is_file() {
        return std::fs::canonicalize(&disk_fallback)
            .ok()
            .map(FrontendSource::Disk);
    }

    tracing::warn!(
        "No frontend assets found (neither OPENHELM_FRONTEND_DIR nor embedded frontend/dist/openhelm/browser); SPA routes will return 404"
    );
    None
}

fn is_reserved_non_spa_path(path: &str) -> bool {
    const PREFIXES: &[&str] = &["/api", "/scim", "/healthz", "/swagger-ui", "/api-docs"];
    PREFIXES.iter().any(|p| {
        path == *p
            || path
                .strip_prefix(p)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn content_type_for_path(path: &StdPath) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("eot") => "application/vnd.ms-fontobject",
        Some("wasm") => "application/wasm",
        Some("webmanifest") => "application/manifest+json",
        Some("txt") => "text/plain; charset=utf-8",
        Some("map") => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn cache_control_for_rel(rel: &str) -> &'static str {
    if rel == "index.html" || rel.starts_with("i18n/") {
        "no-cache"
    } else if rel.ends_with(".js")
        || rel.ends_with(".mjs")
        || rel.ends_with(".css")
        || rel.starts_with("media/")
    {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    }
}

fn build_asset_response(
    rel: &str,
    bytes: Cow<'static, [u8]>,
    method: &Method,
) -> Option<Response> {
    let len = bytes.len();
    let content_type = content_type_for_path(StdPath::new(rel));
    let cache_control = cache_control_for_rel(rel);
    let body = if *method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes.into_owned())
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, len)
        .header(header::CACHE_CONTROL, cache_control)
        .body(body)
        .ok()
}

async fn serve_from_source(
    source: &FrontendSource,
    rel: &str,
    method: &Method,
) -> Option<Response> {
    match source {
        FrontendSource::Disk(root) => {
            let rel_path = PathBuf::from(rel);
            if !rel_path
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            {
                return None;
            }
            let candidate = root.join(&rel_path);
            let canon = tokio::fs::canonicalize(&candidate).await.ok()?;
            if !canon.starts_with(root) {
                return None;
            }
            let meta = tokio::fs::metadata(&canon).await.ok()?;
            if !meta.is_file() {
                return None;
            }
            let content_type = content_type_for_path(&canon);
            let cache_control = cache_control_for_rel(rel);
            let bytes = if *method == Method::HEAD {
                Vec::new()
            } else {
                tokio::fs::read(&canon).await.ok()?
            };
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::CONTENT_LENGTH, meta.len())
                .header(header::CACHE_CONTROL, cache_control)
                .body(Body::from(bytes))
                .ok()
        }
        FrontendSource::Embedded => {
            let asset = EmbeddedFrontend::get(rel)?;
            build_asset_response(rel, asset.data, method)
        }
    }
}

async fn spa_or_not_found(source: Option<FrontendSource>, req: Request<Body>) -> Response {
    let path = req.uri().path();
    if path == "/scim/v2" || path.starts_with("/scim/v2/") {
        return routes::scim::not_found_response();
    }
    if is_reserved_non_spa_path(path) {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    }

    let Some(ref src) = source else {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    };

    let method = req.method();
    if *method != Method::GET && *method != Method::HEAD {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    }

    let trimmed = path.trim_start_matches('/');
    if !trimmed.is_empty() {
        let rel_path = PathBuf::from(trimmed);
        let safe_rel = rel_path
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
        if !safe_rel {
            return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
        }
        if let Some(resp) = serve_from_source(src, trimmed, method).await {
            return resp;
        }
        if trimmed.starts_with("i18n/") || trimmed.starts_with("media/") {
            return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
        }
    }

    if let Some(resp) = serve_from_source(src, "index.html", method).await {
        return resp;
    }

    ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response()
}

async fn ensure_api_404_json(req: Request<Body>, next: Next) -> Response {
    let reserved = is_reserved_non_spa_path(req.uri().path());
    let resp = next.run(req).await;
    if reserved
        && resp.status() == StatusCode::NOT_FOUND
        && !resp.headers().contains_key(header::CONTENT_TYPE)
    {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    }
    resp
}

pub fn build_router_and_openapi(state: AppState) -> (Router, utoipa::openapi::OpenApi) {
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .merge(routes::health::router())
        .nest("/api/v1/auth", routes::auth::router())
        .nest("/api/v1/admin", routes::admin::router())
        .nest(
            "/api/v1/projects",
            routes::projects::router()
                .merge(routes::work_packages::project_scoped_router())
                .merge(routes::boards::project_scoped_router())
                .merge(routes::backlogs::project_scoped_router())
                .merge(routes::wiki::project_scoped_router())
                .merge(routes::time_costs::project_scoped_router()),
        )
        .nest("/api/v1/wiki-pages", routes::wiki::pages_router())
        .nest("/api/v1/boards", routes::boards::router())
        .nest("/api/v1/sprints", routes::backlogs::sprints_router())
        .nest("/api/v1/work-packages", routes::work_packages::router())
        .nest(
            "/api/v1/attachments",
            routes::work_packages::attachments_download_router(),
        )
        .nest("/api/v1/queries", routes::queries::router())
        .nest("/api/v1", routes::custom_actions::router())
        .nest("/api/v1", routes::approvals::router())
        .nest("/api/v1", routes::notifications::router())
        .nest("/api/v1", routes::dashboards::router())
        .nest("/api/v1", routes::metadata::router())
        .nest("/api/v1", routes::admin::working_days::public_router())
        .nest("/api/v1", routes::time_costs::router())
        .nest("/api/v1/exports", routes::exports::router())
        .nest("/scim/v2", routes::scim::router())
        .split_for_parts();

    let cors = {
        let origins = &state.0.config.cors_origins;
        if origins.is_empty() {
            // Same-origin only by default.
            CorsLayer::new()
        } else {
            let parsed: Vec<axum::http::HeaderValue> = origins
                .iter()
                .filter_map(|o| o.parse().ok())
                .collect();
            CorsLayer::new()
                .allow_origin(parsed)
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        }
    };
    let frontend_source = resolve_frontend_source();
    let app = router
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api.clone()))
        .fallback(move |req: Request<Body>| {
            let src = frontend_source.clone();
            async move { spa_or_not_found(src, req).await }
        })
        .layer(middleware::from_fn(ensure_api_404_json))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .layer(middleware::from_fn(rate_limit))
        .with_state(state);

    (app, api)
}

pub fn build_router(state: AppState) -> Router {
    build_router_and_openapi(state).0
}

/// In-memory per-IP rate limit. Key = peer address (ConnectInfo);
/// X-Forwarded-For is honoured only when OPENHELM_TRUST_PROXY=1 (i.e. a
/// trusted reverse proxy strips/sets it). Auth endpoints count only
/// FAILED attempts (successful logins are not throttled, so test suites
/// and busy UIs are unaffected); other API calls have a generous cap.
/// Limits are env-configurable; 0 disables. Buckets are pruned.
async fn rate_limit(req: Request<Body>, next: Next) -> Response {
    let peer_ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip().to_string());
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static BUCKETS: std::sync::OnceLock<Mutex<HashMap<String, (Instant, u32)>>> =
        std::sync::OnceLock::new();
    let path = req.uri().path().to_string();
    if !path.starts_with("/api/") && !path.starts_with("/scim/") {
        return next.run(req).await;
    }
    let trust_proxy = std::env::var("OPENHELM_TRUST_PROXY")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let ip = if trust_proxy {
        req.headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| peer_ip.clone().unwrap_or_else(|| "local".to_string()))
    } else {
        peer_ip.unwrap_or_else(|| "local".to_string())
    };
    // Only genuine credential failures count toward the auth bucket.
    // Session probes (GET /auth/me on every SPA bootstrap, logout) must
    // never burn the budget.
    let is_auth = req.method() == Method::POST
        && (path == "/api/v1/auth/login"
            || path == "/api/v1/auth/password-reset/confirm");
    let limit: u32 = std::env::var(if is_auth {
        "OPENHELM_RATE_LIMIT_AUTH_FAILED_PER_MIN"
    } else {
        "OPENHELM_RATE_LIMIT_API_PER_MIN"
    })
    .ok()
    .and_then(|v| v.parse().ok())
    .unwrap_or(if is_auth { 30 } else { 3000 });
    if limit == 0 {
        return next.run(req).await;
    }
    let key = format!("{ip}:{}", if is_auth { "auth" } else { "api" });
    let buckets = BUCKETS.get_or_init(|| Mutex::new(HashMap::new()));
    let now = Instant::now();
    let current = {
        let mut map = buckets.lock().unwrap();
        if map.len() > 10_000 {
            map.retain(|_, (start, _)| now.duration_since(*start) <= Duration::from_secs(60));
        }
        match map.get(&key) {
            Some((start, count)) if now.duration_since(*start) <= Duration::from_secs(60) => *count,
            _ => 0,
        }
    };
    if current >= limit {
        let mut resp = (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
        resp.headers_mut()
            .insert(header::RETRY_AFTER, "60".parse().unwrap());
        return resp;
    }
    let resp = next.run(req).await;
    // Count: every API call; for auth, only failures (401/403).
    let count_it = !is_auth
        || resp.status() == StatusCode::UNAUTHORIZED
        || resp.status() == StatusCode::FORBIDDEN;
    if count_it {
        let mut map = buckets.lock().unwrap();
        let entry = map.entry(key).or_insert((now, 0));
        if now.duration_since(entry.0) > Duration::from_secs(60) {
            *entry = (now, 0);
        }
        entry.1 += 1;
    }
    resp
}
