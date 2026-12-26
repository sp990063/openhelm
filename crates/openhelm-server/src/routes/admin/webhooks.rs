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
    let parsed = url::Url::parse(url)
        .map_err(|_| ApiError(CoreError::validation("invalid webhook url")))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(ApiError(CoreError::validation(
            "webhook url must start with http:// or https://",
        )));
    }
    // SSRF guard: block loopback / link-local / private targets unless the
    // operator explicitly opts in (e.g. internal automation on a LAN).
    let allow_private = std::env::var("OPENHELM_WEBHOOK_ALLOW_PRIVATE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if !allow_private {
        if let Some(host) = parsed.host_str() {
            let h = host.trim_matches(|c| c == '[' || c == ']');
            let blocked_name = h.eq_ignore_ascii_case("localhost")
                || h.ends_with(".local")
                || h.ends_with(".internal");
            let blocked_ip = h
                .parse::<std::net::IpAddr>()
                .map(|ip| match ip {
                    std::net::IpAddr::V4(v4) => {
                        v4.is_loopback()
                            || v4.is_private()
                            || v4.is_link_local()
                            || v4.is_unspecified()
                    }
                    std::net::IpAddr::V6(v6) => {
                        v6.is_loopback() || v6.is_unspecified()
                    }
                })
                .unwrap_or(false);
            if blocked_name || blocked_ip {
                return Err(ApiError(CoreError::validation(
                    "webhook url points to a private/loopback address;                      set OPENHELM_WEBHOOK_ALLOW_PRIVATE=1 to allow internal targets",
                )));
            }
        }
    }
    Ok(())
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

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWebhookRequest {
    pub name: Option<String>,
    pub url: Option<String>,
    pub secret: Option<String>,
    pub events: Option<Vec<String>>,
    pub active: Option<bool>,
}

#[utoipa::path(patch, path = "/webhooks/{id}", tag = "admin", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    request_body = UpdateWebhookRequest,
    responses((status = 200, body = WebhookDto)))]
pub async fn update_webhook(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateWebhookRequest>,
) -> ApiResult<Json<WebhookDto>> {
    if let Some(u) = &req.url {
        validate_url(u)?;
    }
    let row = sqlx::query_as::<_, WebhookDto>(
        "UPDATE webhooks SET
            name = COALESCE($3, name), url = COALESCE($4, url),
            secret = COALESCE($5, secret), events = COALESCE($6, events),
            active = COALESCE($7, active), updated_at = NOW()
         WHERE org_id = $1 AND id = $2
         RETURNING id, org_id, name, url, events, active",
    )
    .bind(admin.0.org_id)
    .bind(id)
    .bind(&req.name)
    .bind(&req.url)
    .bind(&req.secret)
    .bind(&req.events)
    .bind(req.active)
    .fetch_optional(&state.0.pool)
    .await
    .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?
    .ok_or(ApiError(CoreError::NotFound { entity: "Webhook" }))?;
    Ok(Json(row))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WebhookDeliveryDto {
    pub id: i64,
    pub webhook_id: i64,
    pub event: String,
    pub status_code: Option<i32>,
    pub error: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[utoipa::path(get, path = "/webhooks/{id}/deliveries", tag = "admin", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    responses((status = 200, body = Vec<WebhookDeliveryDto>)))]
pub async fn list_webhook_deliveries(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<WebhookDeliveryDto>>> {
    let rows = sqlx::query_as::<_, WebhookDeliveryDto>(
        "SELECT id, webhook_id, event, status_code, error, created_at
         FROM webhook_deliveries WHERE org_id = $1 AND webhook_id = $2
         ORDER BY id DESC LIMIT 100",
    )
    .bind(admin.0.org_id)
    .bind(id)
    .fetch_all(&state.0.pool)
    .await
    .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/webhooks/{id}/test", tag = "admin", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Webhook ID")),
    responses((status = 200, description = "Test ping dispatched")))]
pub async fn test_webhook(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM webhooks WHERE org_id = $1 AND id = $2")
            .bind(admin.0.org_id)
            .bind(id)
            .fetch_optional(&state.0.pool)
            .await
            .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    if exists.is_none() {
        return Err(ApiError(CoreError::NotFound { entity: "Webhook" }));
    }
    crate::webhooks::dispatch(
        state.0.pool.clone(),
        admin.0.org_id,
        "webhook.test",
        serde_json::json!({ "webhook_id": id }),
    );
    Ok(Json(serde_json::json!({ "status": "dispatched" })))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_webhooks, create_webhook))
        .routes(routes!(delete_webhook, update_webhook))
        .routes(routes!(list_webhook_deliveries))
        .routes(routes!(test_webhook))
}
