pub mod config;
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
use state::AppState;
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

fn resolve_frontend_dir() -> Option<PathBuf> {
    let candidate = std::env::var("OPENHELM_FRONTEND_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("frontend/dist/openhelm/browser"));

    if candidate.is_dir() && candidate.join("index.html").is_file() {
        std::fs::canonicalize(&candidate).ok()
    } else {
        None
    }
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
        Some("txt") => "text/plain; charset=utf-8",
        Some("map") => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn serve_static_file(file_path: &StdPath, method: &Method, is_index: bool) -> Option<Response> {
    let meta = tokio::fs::metadata(file_path).await.ok()?;
    if !meta.is_file() {
        return None;
    }
    let bytes = if *method == Method::HEAD {
        Vec::new()
    } else {
        tokio::fs::read(file_path).await.ok()?
    };
    let content_type = content_type_for_path(file_path);
    let cache_control = if is_index {
        "no-cache"
    } else {
        "public, max-age=3600"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, meta.len())
        .header(header::CACHE_CONTROL, cache_control)
        .body(Body::from(bytes))
        .ok()
}

async fn spa_or_not_found(frontend_dir: Option<PathBuf>, req: Request<Body>) -> Response {
    let path = req.uri().path();
    if is_reserved_non_spa_path(path) {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    }

    let Some(root) = frontend_dir else {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    };

    let method = req.method();
    if *method != Method::GET && *method != Method::HEAD {
        return ApiError(CoreError::NotFound { entity: "Endpoint" }).into_response();
    }

    let trimmed = path.trim_start_matches('/');
    if !trimmed.is_empty() {
        let rel = PathBuf::from(trimmed);
        let safe_rel = rel.components().all(|c| matches!(c, Component::Normal(_)));
        if safe_rel {
            let candidate = root.join(&rel);
            if let Ok(canon) = tokio::fs::canonicalize(&candidate).await {
                if canon.starts_with(&root) {
                    if let Some(resp) = serve_static_file(&canon, method, false).await {
                        return resp;
                    }
                }
            }
        }
    }

    let index_path = root.join("index.html");
    if let Some(resp) = serve_static_file(&index_path, method, true).await {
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
        .split_for_parts();

    let frontend_dir = resolve_frontend_dir();
    let app = router
        .nest("/scim/v2", routes::scim::router())
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api.clone()))
        .fallback(move |req: Request<Body>| {
            let dir = frontend_dir.clone();
            async move { spa_or_not_found(dir, req).await }
        })
        .layer(middleware::from_fn(ensure_api_404_json))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
        .with_state(state);

    (app, api)
}

pub fn build_router(state: AppState) -> Router {
    build_router_and_openapi(state).0
}
