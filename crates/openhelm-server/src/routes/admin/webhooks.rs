use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use openhelm_core::CoreError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WebhookDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub url: String,
    pub events: Vec<String>,
    pub active: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWebhookRequest {
    pub name: String,
    pub url: String,
    pub secret: Option<String>,
    pub events: Option<Vec<String>>,
}

fn validate_url(url: &str) -> Result<(), ApiError> {
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(())
    } else {
        Err(ApiError(CoreError::validation(
            "webhook url must start with http:// or https://",
        )))
    }
}

#[utoipa::path(get, path = "/webhooks", tag = "admin", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WebhookDto>)))]
pub async fn list_webhooks(
    State(state): State<AppState>,
    admin: AdminUser,
) -> ApiResult<Json<Vec<WebhookDto>>> {
    let rows = sqlx::query_as::<_, WebhookDto>(
        "SELECT id, org_id, name, url, events, active FROM webhooks
         WHERE org_id = $1 ORDER BY id",
    )
    .bind(admin.0.org_id)
    .fetch_all(&state.0.pool)
    .await
    .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/webhooks", tag = "admin", security(("bearer_auth" = [])),
    request_body = CreateWebhookRequest,
    responses((status = 201, body = WebhookDto)))]
pub async fn create_webhook(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(req): Json<CreateWebhookRequest>,
) -> ApiResult<(StatusCode, Json<WebhookDto>)> {
    validate_url(&req.url)?;
    let row = sqlx::query_as::<_, WebhookDto>(
        "INSERT INTO webhooks (org_id, name, url, secret, events)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, org_id, name, url, events, active",
    )
    .bind(admin.0.org_id)
    .bind(&req.name)
    .bind(&req.url)
    .bind(req.secret.as_deref().unwrap_or(""))
    .bind(req.events.unwrap_or_default())
    .fetch_one(&state.0.pool)
    .await
    .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[utoipa::path(delete, path = "/webhooks/{id}", tag = "admin", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    responses((status = 204, description = "Deleted")))]
pub async fn delete_webhook(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let res = sqlx::query("DELETE FROM webhooks WHERE org_id = $1 AND id = $2")
        .bind(admin.0.org_id)
        .bind(id)
        .execute(&state.0.pool)
        .await
        .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    if res.rows_affected() == 0 {
        return Err(ApiError(CoreError::NotFound { entity: "Webhook" }));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_webhooks, create_webhook))
        .routes(routes!(delete_webhook))
}
