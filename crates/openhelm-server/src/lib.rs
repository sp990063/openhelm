pub mod config;
pub mod error;
pub mod extractors;
pub mod routes;
pub mod state;

use axum::extract::DefaultBodyLimit;
use axum::Router;
use state::AppState;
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

pub fn build_router_and_openapi(state: AppState) -> (Router, utoipa::openapi::OpenApi) {
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .merge(routes::health::router())
        .nest("/api/v1/auth", routes::auth::router())
        .nest("/api/v1/admin", routes::admin::router())
        .nest(
            "/api/v1/projects",
            routes::projects::router().merge(routes::work_packages::project_scoped_router()),
        )
        .nest("/api/v1/work-packages", routes::work_packages::router())
        .nest(
            "/api/v1/attachments",
            routes::work_packages::attachments_download_router(),
        )
        .nest("/api/v1/queries", routes::queries::router())
        .nest("/api/v1", routes::approvals::router())
        .nest("/api/v1", routes::notifications::router())
        .nest("/api/v1", routes::dashboards::router())
        .split_for_parts();

    let app = router
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api.clone()))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
        .with_state(state);

    (app, api)
}

pub fn build_router(state: AppState) -> Router {
    build_router_and_openapi(state).0
}
