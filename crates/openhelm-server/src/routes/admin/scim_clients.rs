use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_auth::generate_scim_token;
use openhelm_core::CoreError;
use openhelm_db::{ScimClientRepo, ScimClientRow};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct ScimClientDto {
    pub id: i64,
    pub org_id: i64,
    pub auth_provider_id: i64,
    pub name: String,
    pub token_prefix: String,
    pub enabled: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ScimClientRow> for ScimClientDto {
    fn from(r: ScimClientRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            auth_provider_id: r.auth_provider_id,
            name: r.name,
            token_prefix: r.token_prefix,
            enabled: r.enabled,
            last_used_at: r.last_used_at,
            created_by: r.created_by,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateScimClientRequest {
    pub name: String,
    pub auth_provider_id: Option<i64>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateScimClientResponse {
    pub client: ScimClientDto,
    pub token: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateScimClientRequest {
    pub name: Option<String>,
    pub enabled: Option<bool>,
}

#[utoipa::path(
    get,
    path = "/scim-clients",
    tag = "admin-scim",
    security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<ScimClientDto>))
)]
pub async fn list_scim_clients(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<ScimClientDto>>> {
    let rows = ScimClientRepo::list(&state.0.pool, admin.org_id).await?;
    Ok(Json(rows.into_iter().map(ScimClientDto::from).collect()))
}

#[utoipa::path(
    post,
    path = "/scim-clients",
    tag = "admin-scim",
    security(("bearer_auth" = [])),
    request_body = CreateScimClientRequest,
    responses(
        (status = 201, body = CreateScimClientResponse),
        (status = 409, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn create_scim_client(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateScimClientRequest>,
) -> ApiResult<(StatusCode, Json<CreateScimClientResponse>)> {
    let generated = generate_scim_token();
    let row = ScimClientRepo::create(
        &state.0.pool,
        admin.org_id,
        admin.user_id,
        &req.name,
        req.auth_provider_id,
        &generated.token_prefix,
        &generated.token_hash,
        req.enabled.unwrap_or(true),
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateScimClientResponse {
            client: ScimClientDto::from(row),
            token: generated.plaintext,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/scim-clients/{id}",
    tag = "admin-scim",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "SCIM Client ID")),
    request_body = UpdateScimClientRequest,
    responses(
        (status = 200, body = ScimClientDto),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn update_scim_client(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateScimClientRequest>,
) -> ApiResult<Json<ScimClientDto>> {
    if req.name.is_none() && req.enabled.is_none() {
        return Err(ApiError(CoreError::validation(
            "Provide at least one field to update",
        )));
    }
    let row =
        ScimClientRepo::update(&state.0.pool, admin.org_id, id, req.name, req.enabled).await?;
    Ok(Json(ScimClientDto::from(row)))
}

#[utoipa::path(
    delete,
    path = "/scim-clients/{id}",
    tag = "admin-scim",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "SCIM Client ID")),
    responses((status = 204), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_scim_client(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    ScimClientRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/scim-clients/{id}/rotate",
    tag = "admin-scim",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "SCIM Client ID")),
    responses(
        (status = 200, body = CreateScimClientResponse),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn rotate_scim_client_token(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<CreateScimClientResponse>> {
    let generated = generate_scim_token();
    let row = ScimClientRepo::rotate_token(
        &state.0.pool,
        admin.org_id,
        id,
        &generated.token_prefix,
        &generated.token_hash,
    )
    .await?;
    Ok(Json(CreateScimClientResponse {
        client: ScimClientDto::from(row),
        token: generated.plaintext,
    }))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_scim_clients, create_scim_client))
        .routes(routes!(update_scim_client, delete_scim_client))
        .routes(routes!(rotate_scim_client_token))
}
