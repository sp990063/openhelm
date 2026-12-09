use crate::error::{ApiError, ApiResult};
use crate::extractors::{authorize_project_by_id, require_module_enabled, AuthUser};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{CoreError, EnabledModule, Permission};
use openhelm_db::{
    CreateSavedQuery, ProjectRbacRepo, SavedQueryRepo, SavedQueryRow, UpdateSavedQuery,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct SavedQueryDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: Option<i64>,
    pub user_id: i64,
    pub name: String,
    pub is_public: bool,
    pub starred: bool,
    pub include_subprojects: bool,
    pub show_hierarchies: bool,
    pub display_sums: bool,
    pub filters: serde_json::Value,
    pub columns: serde_json::Value,
    pub sort_by: serde_json::Value,
    pub group_by: Option<String>,
    pub timeline_visible: bool,
    pub timeline_zoom_level: Option<String>,
    pub timestamps: serde_json::Value,
    pub options: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<SavedQueryRow> for SavedQueryDto {
    fn from(q: SavedQueryRow) -> Self {
        Self {
            id: q.id,
            org_id: q.org_id,
            project_id: q.project_id,
            user_id: q.user_id,
            name: q.name,
            is_public: q.is_public,
            starred: q.starred,
            include_subprojects: q.include_subprojects,
            show_hierarchies: q.show_hierarchies,
            display_sums: q.display_sums,
            filters: q.filters,
            columns: q.columns,
            sort_by: q.sort_by,
            group_by: q.group_by,
            timeline_visible: q.timeline_visible,
            timeline_zoom_level: q.timeline_zoom_level,
            timestamps: q.timestamps,
            options: q.options,
            created_at: q.created_at,
            updated_at: q.updated_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListQueriesParams {
    pub project_id: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateSavedQueryRequest {
    pub project_id: Option<i64>,
    pub name: String,
    pub is_public: Option<bool>,
    pub starred: Option<bool>,
    pub include_subprojects: Option<bool>,
    pub show_hierarchies: Option<bool>,
    pub display_sums: Option<bool>,
    pub filters: Option<serde_json::Value>,
    pub columns: Option<serde_json::Value>,
    pub sort_by: Option<serde_json::Value>,
    pub group_by: Option<String>,
    pub timeline_visible: Option<bool>,
    pub timeline_zoom_level: Option<String>,
    pub timestamps: Option<serde_json::Value>,
    pub options: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateSavedQueryRequest {
    pub name: Option<String>,
    pub is_public: Option<bool>,
    pub starred: Option<bool>,
    pub include_subprojects: Option<bool>,
    pub show_hierarchies: Option<bool>,
    pub display_sums: Option<bool>,
    pub filters: Option<serde_json::Value>,
    pub columns: Option<serde_json::Value>,
    pub sort_by: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub group_by: Option<Option<String>>,
    pub timeline_visible: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub timeline_zoom_level: Option<Option<String>>,
    pub timestamps: Option<serde_json::Value>,
    pub options: Option<serde_json::Value>,
}

#[utoipa::path(
    get, path = "", tag = "queries", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<SavedQueryDto>))
)]
pub async fn list_queries(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQueriesParams>,
) -> ApiResult<Json<Vec<SavedQueryDto>>> {
    let rows = if let Some(pid) = q.project_id {
        let (project, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewQueries).await?;
        require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
        SavedQueryRepo::list_visible(&state.0.pool, auth.org_id, auth.user_id, Some(pid), None)
            .await?
    } else {
        let visible_pids = ProjectRbacRepo::list_visible_project_ids(
            &state.0.pool,
            auth.org_id,
            auth.user_id,
            auth.is_admin,
            Permission::ViewQueries.as_str(),
            Some(EnabledModule::WorkPackageTracking.as_str()),
        )
        .await?;
        SavedQueryRepo::list_visible(
            &state.0.pool,
            auth.org_id,
            auth.user_id,
            None,
            Some(&visible_pids),
        )
        .await?
    };
    Ok(Json(rows.into_iter().map(SavedQueryDto::from).collect()))
}

#[utoipa::path(
    post, path = "", tag = "queries", security(("bearer_auth" = [])),
    request_body = CreateSavedQueryRequest,
    responses((status = 201, body = SavedQueryDto), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn create_query(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateSavedQueryRequest>,
) -> ApiResult<(StatusCode, Json<SavedQueryDto>)> {
    let is_public = req.is_public.unwrap_or(false);
    if let Some(pid) = req.project_id {
        let required = if is_public {
            Permission::ManagePublicQueries
        } else {
            Permission::SaveQueries
        };
        let (project, _) = authorize_project_by_id(&state.0.pool, &auth, pid, required).await?;
        require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    } else if is_public && !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "Only administrators may create global public queries".into(),
        )));
    }

    let created = SavedQueryRepo::create(
        &state.0.pool,
        auth.org_id,
        CreateSavedQuery {
            project_id: req.project_id,
            user_id: auth.user_id,
            name: req.name,
            is_public,
            starred: req.starred.unwrap_or(false),
            include_subprojects: req.include_subprojects.unwrap_or(true),
            show_hierarchies: req.show_hierarchies.unwrap_or(true),
            display_sums: req.display_sums.unwrap_or(false),
            filters: req.filters.unwrap_or_else(|| serde_json::json!([])),
            columns: req.columns.unwrap_or_else(|| {
                serde_json::json!(["id", "subject", "type", "status", "priority", "assigned_to", "updated_at"])
            }),
            sort_by: req
                .sort_by
                .unwrap_or_else(|| serde_json::json!([["id", "desc"]])),
            group_by: req.group_by,
            timeline_visible: req.timeline_visible.unwrap_or(false),
            timeline_zoom_level: req.timeline_zoom_level,
            timestamps: req.timestamps.unwrap_or_else(|| serde_json::json!([])),
            options: req.options.unwrap_or_else(|| serde_json::json!({})),
        },
    )
    .await?;

    Ok((StatusCode::CREATED, Json(SavedQueryDto::from(created))))
}

#[utoipa::path(
    get, path = "/{id}", tag = "queries", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Query ID")),
    responses((status = 200, body = SavedQueryDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn get_query(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<SavedQueryDto>> {
    let row = SavedQueryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "SavedQuery",
        }))?;
    if !row.is_public && row.user_id != auth.user_id && !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "You do not have access to this private query".into(),
        )));
    }
    if let Some(pid) = row.project_id {
        let (project, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewQueries).await?;
        require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    }
    Ok(Json(SavedQueryDto::from(row)))
}

#[utoipa::path(
    patch, path = "/{id}", tag = "queries", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Query ID")),
    request_body = UpdateSavedQueryRequest,
    responses((status = 200, body = SavedQueryDto), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn update_query(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateSavedQueryRequest>,
) -> ApiResult<Json<SavedQueryDto>> {
    let existing = SavedQueryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "SavedQuery",
        }))?;

    let making_public = req.is_public.unwrap_or(existing.is_public);
    if let Some(pid) = existing.project_id {
        let required = if existing.is_public || making_public {
            Permission::ManagePublicQueries
        } else {
            Permission::SaveQueries
        };
        let (project, _) = authorize_project_by_id(&state.0.pool, &auth, pid, required).await?;
        require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
        if existing.user_id != auth.user_id && !auth.is_admin && !(existing.is_public && making_public)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Only the query owner or an administrator may edit this query".into(),
            )));
        }
    } else {
        if existing.user_id != auth.user_id && !auth.is_admin {
            return Err(ApiError(CoreError::Forbidden(
                "Only the query owner or an administrator may edit this global query".into(),
            )));
        }
        if making_public && !existing.is_public && !auth.is_admin {
            return Err(ApiError(CoreError::Forbidden(
                "Only administrators may publish a global public query".into(),
            )));
        }
    }

    let updated = SavedQueryRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        UpdateSavedQuery {
            name: req.name,
            is_public: req.is_public,
            starred: req.starred,
            include_subprojects: req.include_subprojects,
            show_hierarchies: req.show_hierarchies,
            display_sums: req.display_sums,
            filters: req.filters,
            columns: req.columns,
            sort_by: req.sort_by,
            group_by: req.group_by,
            timeline_visible: req.timeline_visible,
            timeline_zoom_level: req.timeline_zoom_level,
            timestamps: req.timestamps,
            options: req.options,
        },
    )
    .await?;

    Ok(Json(SavedQueryDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id}", tag = "queries", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Query ID")),
    responses((status = 204), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_query(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let existing = SavedQueryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "SavedQuery",
        }))?;
    if existing.user_id != auth.user_id && !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "Only the query owner or an administrator may delete this query".into(),
        )));
    }
    SavedQueryRepo::delete(&state.0.pool, auth.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_queries, create_query))
        .routes(routes!(get_query, update_query, delete_query))
}
