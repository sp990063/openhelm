use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::routes::deserialize_double_option;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{CoreError, CustomActionActions, CustomActionConditions};
use openhelm_db::{CreateCustomAction, CustomActionRepo, CustomActionRow, UpdateCustomAction};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomActionDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub position: i32,
    pub conditions: CustomActionConditions,
    pub actions: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<CustomActionRow> for CustomActionDto {
    fn from(r: CustomActionRow) -> Self {
        let conditions = r.parsed_conditions();
        Self {
            id: r.id,
            org_id: r.org_id,
            name: r.name,
            description: r.description,
            position: r.position,
            conditions,
            actions: r.actions,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCustomActionRequest {
    pub name: String,
    pub description: Option<String>,
    pub position: Option<i32>,
    pub conditions: Option<CustomActionConditions>,
    pub actions: serde_json::Value,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCustomActionRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub description: Option<Option<String>>,
    pub position: Option<i32>,
    pub conditions: Option<CustomActionConditions>,
    pub actions: Option<serde_json::Value>,
}

#[utoipa::path(
    get,
    path = "/custom-actions",
    tag = "admin-custom-actions",
    security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<CustomActionDto>))
)]
pub async fn list_custom_actions(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<CustomActionDto>>> {
    let rows = CustomActionRepo::list(&state.0.pool, admin.org_id).await?;
    Ok(Json(rows.into_iter().map(CustomActionDto::from).collect()))
}

#[utoipa::path(
    post,
    path = "/custom-actions",
    tag = "admin-custom-actions",
    security(("bearer_auth" = [])),
    request_body = CreateCustomActionRequest,
    responses(
        (status = 201, body = CustomActionDto),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn create_custom_action(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateCustomActionRequest>,
) -> ApiResult<(StatusCode, Json<CustomActionDto>)> {
    let parsed_actions = CustomActionActions::from_json_value(&req.actions).map_err(ApiError)?;
    let row = CustomActionRepo::create(
        &state.0.pool,
        admin.org_id,
        CreateCustomAction {
            name: req.name,
            description: req.description,
            position: req.position.unwrap_or(0),
            conditions: req.conditions.unwrap_or_default(),
            actions: parsed_actions,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(CustomActionDto::from(row))))
}

#[utoipa::path(
    get,
    path = "/custom-actions/{id}",
    tag = "admin-custom-actions",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Custom Action ID")),
    responses(
        (status = 200, body = CustomActionDto),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn get_custom_action(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<CustomActionDto>> {
    let row = CustomActionRepo::get_by_id(&state.0.pool, admin.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "CustomAction",
        }))?;
    Ok(Json(CustomActionDto::from(row)))
}

#[utoipa::path(
    patch,
    path = "/custom-actions/{id}",
    tag = "admin-custom-actions",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Custom Action ID")),
    request_body = UpdateCustomActionRequest,
    responses(
        (status = 200, body = CustomActionDto),
        (status = 404, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn update_custom_action(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCustomActionRequest>,
) -> ApiResult<Json<CustomActionDto>> {
    let actions = match req.actions {
        Some(val) => Some(CustomActionActions::from_json_value(&val).map_err(ApiError)?),
        None => None,
    };
    let row = CustomActionRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateCustomAction {
            name: req.name,
            description: req.description,
            position: req.position,
            conditions: req.conditions,
            actions,
        },
    )
    .await?;
    Ok(Json(CustomActionDto::from(row)))
}

#[utoipa::path(
    delete,
    path = "/custom-actions/{id}",
    tag = "admin-custom-actions",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Custom Action ID")),
    responses((status = 204), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_custom_action(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    CustomActionRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_custom_actions, create_custom_action))
        .routes(routes!(
            get_custom_action,
            update_custom_action,
            delete_custom_action
        ))
}
