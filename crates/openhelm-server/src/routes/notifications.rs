use crate::error::{ApiError, ApiResult};
use crate::extractors::{authenticate_bearer_token, AuthUser};
use crate::state::{AppState, NotificationDto};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header::AUTHORIZATION, HeaderMap};
use axum::response::Response;
use axum::Json;
use openhelm_core::CoreError;
use openhelm_db::NotificationRepo;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationListResponse {
    pub items: Vec<NotificationDto>,
    pub unread_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct ListNotificationsQuery {
    pub unread_only: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MarkAllReadResponse {
    pub updated: u64,
}

#[derive(Debug, Deserialize)]
pub struct WsAuthQuery {
    pub token: Option<String>,
}

#[utoipa::path(
    get, path = "/notifications", tag = "notifications", security(("bearer_auth" = [])),
    responses((status = 200, body = NotificationListResponse))
)]
pub async fn list_notifications(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListNotificationsQuery>,
) -> ApiResult<Json<NotificationListResponse>> {
    let res = NotificationRepo::list_for_user(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        q.unread_only.unwrap_or(false),
        q.limit.unwrap_or(50),
    )
    .await?;
    Ok(Json(NotificationListResponse {
        items: res.items.into_iter().map(NotificationDto::from).collect(),
        unread_count: res.unread_count,
    }))
}

#[utoipa::path(
    post, path = "/notifications/{id}/read", tag = "notifications", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Notification ID")),
    responses((status = 200, body = NotificationDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn mark_notification_read(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<NotificationDto>> {
    let row = NotificationRepo::mark_read(&state.0.pool, auth.org_id, auth.user_id, id).await?;
    Ok(Json(NotificationDto::from(row)))
}

#[utoipa::path(
    post, path = "/notifications/read-all", tag = "notifications", security(("bearer_auth" = [])),
    responses((status = 200, body = MarkAllReadResponse))
)]
pub async fn mark_all_notifications_read(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<MarkAllReadResponse>> {
    let updated = NotificationRepo::mark_all_read(&state.0.pool, auth.org_id, auth.user_id).await?;
    Ok(Json(MarkAllReadResponse { updated }))
}

fn extract_ws_token(headers: &HeaderMap, q: &WsAuthQuery) -> Option<String> {
    if let Some(auth_hdr) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        let mut split = auth_hdr.splitn(2, ' ');
        if let (Some(scheme), Some(tok)) = (split.next(), split.next()) {
            let trimmed = tok.trim();
            if scheme.eq_ignore_ascii_case("bearer") && !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    q.token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[utoipa::path(
    get, path = "/ws/notifications", tag = "notifications", security(("bearer_auth" = [])),
    responses((status = 101, description = "WebSocket notification stream"), (status = 401, body = openhelm_core::ErrorResponse))
)]
pub async fn ws_notifications(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<WsAuthQuery>,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let token = extract_ws_token(&headers, &q)
        .ok_or_else(|| ApiError(CoreError::Unauthorized("Missing WebSocket token".into())))?;
    let auth = authenticate_bearer_token(&state, &token, true).await?;

    Ok(ws.on_upgrade(move |socket| handle_ws_socket(socket, state, auth)))
}

async fn handle_ws_socket(mut socket: WebSocket, state: AppState, auth: AuthUser) {
    let mut rx = state.0.notification_tx.subscribe();
    loop {
        tokio::select! {
            recv_res = rx.recv() => {
                match recv_res {
                    Ok(evt) => {
                        if evt.org_id == auth.org_id && evt.recipient_id == auth.user_id {
                            if let Ok(json_str) = serde_json::to_string(&evt.notification) {
                                if socket.send(Message::Text(json_str.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                }
            }
            ws_msg = socket.recv() => {
                match ws_msg {
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_notifications))
        .routes(routes!(mark_notification_read))
        .routes(routes!(mark_all_notifications_read))
        .routes(routes!(ws_notifications))
}
