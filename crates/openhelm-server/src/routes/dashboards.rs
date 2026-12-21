use crate::error::ApiResult;
use crate::extractors::{authorize_project, AuthUser};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{widget_catalog_for, GridType, Permission, WidgetCatalogItem};
use openhelm_db::{
    default_my_page_widgets, default_project_overview_widgets, DashboardRepo, DashboardRow,
    UpsertDashboard,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardDto {
    pub id: Option<i64>,
    pub org_id: i64,
    pub dashboard_type: String,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub name: String,
    pub row_count: i32,
    pub column_count: i32,
    pub widgets: serde_json::Value,
    pub updated_at: Option<DateTime<Utc>>,
}

impl From<DashboardRow> for DashboardDto {
    fn from(d: DashboardRow) -> Self {
        Self {
            id: Some(d.id),
            org_id: d.org_id,
            dashboard_type: d.dashboard_type,
            project_id: d.project_id,
            user_id: d.user_id,
            name: d.name,
            row_count: d.row_count,
            column_count: d.column_count,
            widgets: d.widgets,
            updated_at: Some(d.updated_at),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateDashboardRequest {
    pub name: Option<String>,
    pub row_count: Option<i32>,
    pub column_count: Option<i32>,
    pub widgets: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct WidgetCatalogQuery {
    #[serde(rename = "type")]
    pub grid_type: Option<String>,
}

#[utoipa::path(
    get, path = "/dashboards/widgets", tag = "dashboards", security(("bearer_auth" = [])),
    params(("type" = Option<String>, Query, description = "Grid type: my_page or project_overview")),
    responses((status = 200, body = Vec<WidgetCatalogItem>))
)]
pub async fn list_dashboard_widgets(
    _auth: AuthUser,
    Query(query): Query<WidgetCatalogQuery>,
) -> ApiResult<Json<Vec<WidgetCatalogItem>>> {
    let grid_type = match query.grid_type.as_deref() {
        Some(raw) => GridType::try_from(raw)?,
        None => GridType::MyPage,
    };
    Ok(Json(widget_catalog_for(grid_type)))
}

#[utoipa::path(
    get, path = "/dashboards/my-page", tag = "dashboards", security(("bearer_auth" = [])),
    responses((status = 200, body = DashboardDto))
)]
pub async fn get_my_page(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<DashboardDto>> {
    if let Some(row) =
        DashboardRepo::get_my_page(&state.0.pool, auth.org_id, auth.user_id).await?
    {
        return Ok(Json(DashboardDto::from(row)));
    }
    Ok(Json(DashboardDto {
        id: None,
        org_id: auth.org_id,
        dashboard_type: "my_page".to_string(),
        project_id: None,
        user_id: Some(auth.user_id),
        name: "My Page".to_string(),
        row_count: 6,
        column_count: 4,
        widgets: default_my_page_widgets(),
        updated_at: None,
    }))
}

#[utoipa::path(
    put, path = "/dashboards/my-page", tag = "dashboards", security(("bearer_auth" = [])),
    request_body = UpdateDashboardRequest,
    responses((status = 200, body = DashboardDto))
)]
pub async fn put_my_page(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateDashboardRequest>,
) -> ApiResult<Json<DashboardDto>> {
    let row = DashboardRepo::upsert_my_page(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        UpsertDashboard {
            name: req.name,
            row_count: req.row_count,
            column_count: req.column_count,
            widgets: req.widgets,
        },
    )
    .await?;
    Ok(Json(DashboardDto::from(row)))
}

#[utoipa::path(
    get, path = "/projects/{id}/overview", tag = "dashboards", security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Project ID or identifier")),
    responses((status = 200, body = DashboardDto))
)]
pub async fn get_project_overview(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<DashboardDto>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewProject).await?;
    if let Some(row) =
        DashboardRepo::get_project_overview(&state.0.pool, auth.org_id, project.id).await?
    {
        return Ok(Json(DashboardDto::from(row)));
    }
    Ok(Json(DashboardDto {
        id: None,
        org_id: auth.org_id,
        dashboard_type: "project_overview".to_string(),
        project_id: Some(project.id),
        user_id: None,
        name: "Overview".to_string(),
        row_count: 6,
        column_count: 4,
        widgets: default_project_overview_widgets(),
        updated_at: None,
    }))
}

#[utoipa::path(
    put, path = "/projects/{id}/overview", tag = "dashboards", security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Project ID or identifier")),
    request_body = UpdateDashboardRequest,
    responses((status = 200, body = DashboardDto))
)]
pub async fn put_project_overview(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateDashboardRequest>,
) -> ApiResult<Json<DashboardDto>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id, Permission::EditProject).await?;
    let row = DashboardRepo::upsert_project_overview(
        &state.0.pool,
        auth.org_id,
        project.id,
        UpsertDashboard {
            name: req.name,
            row_count: req.row_count,
            column_count: req.column_count,
            widgets: req.widgets,
        },
    )
    .await?;
    Ok(Json(DashboardDto::from(row)))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_dashboard_widgets))
        .routes(routes!(get_my_page, put_my_page))
        .routes(routes!(get_project_overview, put_project_overview))
}
