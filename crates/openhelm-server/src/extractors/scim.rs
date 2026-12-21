use crate::state::AppState;
use axum::extract::FromRequestParts;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use openhelm_auth::{hash_scim_token, SCIM_TOKEN_PREFIX};
use openhelm_db::ScimClientRepo;
use serde::Serialize;

pub const SCIM_CONTENT_TYPE: &str = "application/scim+json; charset=utf-8";
pub const SCIM_ERROR_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:Error";

#[derive(Debug, Clone)]
pub struct ScimClientAuth {
    pub client_id: i64,
    pub org_id: i64,
    pub auth_provider_id: i64,
}

#[derive(Debug, Serialize)]
pub struct ScimErrorBody {
    pub schemas: [&'static str; 1],
    pub status: String,
    #[serde(rename = "scimType", skip_serializing_if = "Option::is_none")]
    pub scim_type: Option<&'static str>,
    pub detail: String,
}

pub fn scim_error_response(
    status: StatusCode,
    scim_type: Option<&'static str>,
    detail: impl Into<String>,
) -> Response {
    let body = ScimErrorBody {
        schemas: [SCIM_ERROR_SCHEMA],
        status: status.as_u16().to_string(),
        scim_type,
        detail: detail.into(),
    };
    let json = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, SCIM_CONTENT_TYPE)
        .body(axum::body::Body::from(json))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

impl FromRequestParts<AppState> for ScimClientAuth {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let header_val = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                scim_error_response(
                    StatusCode::UNAUTHORIZED,
                    None,
                    "Missing Authorization Bearer token",
                )
            })?;

        let mut split = header_val.splitn(2, ' ');
        let scheme = split.next().unwrap_or("");
        let token = split.next().unwrap_or("").trim();
        if !scheme.eq_ignore_ascii_case("bearer")
            || token.is_empty()
            || !token.starts_with(SCIM_TOKEN_PREFIX)
        {
            return Err(scim_error_response(
                StatusCode::UNAUTHORIZED,
                None,
                "Invalid or missing SCIM Bearer token",
            ));
        }

        let digest = hash_scim_token(token);
        let record = ScimClientRepo::find_active_by_hash(&state.0.pool, &digest)
            .await
            .map_err(|_| {
                scim_error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    None,
                    "Database error while verifying SCIM token",
                )
            })?
            .ok_or_else(|| {
                scim_error_response(
                    StatusCode::UNAUTHORIZED,
                    None,
                    "SCIM token is invalid or disabled",
                )
            })?;

        let _ = ScimClientRepo::touch_last_used(&state.0.pool, record.org_id, record.client_id).await;

        Ok(Self {
            client_id: record.client_id,
            org_id: record.org_id,
            auth_provider_id: record.auth_provider_id,
        })
    }
}
