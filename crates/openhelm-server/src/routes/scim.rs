use crate::extractors::{scim_error_response, ScimClientAuth, SCIM_CONTENT_TYPE};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_TYPE, LOCATION};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_auth::{
    apply_scim_patch_ops, parse_scim_user_filter, parse_scim_user_payload, ScimPatchOperation,
    ScimUserState,
};
use openhelm_core::CoreError;
use openhelm_db::{DbError, ScimUserRecord, ScimUserRepo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

const SCIM_USER_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
const SCIM_LIST_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:ListResponse";
const SCIM_PATCH_OP_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:PatchOp";

struct ScimJson<T>(T);

impl<T: Serialize> IntoResponse for ScimJson<T> {
    fn into_response(self) -> Response {
        match serde_json::to_vec(&self.0) {
            Ok(bytes) => Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, SCIM_CONTENT_TYPE)
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            Err(_) => scim_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                None,
                "Failed to serialize SCIM response",
            ),
        }
    }
}

fn map_db_err_to_scim(err: DbError) -> Response {
    match err {
        DbError::NotFound(_) => {
            scim_error_response(StatusCode::NOT_FOUND, None, "SCIM resource not found")
        }
        DbError::Conflict(msg) => {
            scim_error_response(StatusCode::CONFLICT, Some("uniqueness"), msg)
        }
        DbError::Validation(msg) => {
            scim_error_response(StatusCode::BAD_REQUEST, Some("invalidValue"), msg)
        }
        DbError::Core(c) => map_core_err_to_scim(c),
        other => scim_error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
            format!("Internal error: {other}"),
        ),
    }
}

fn map_core_err_to_scim(err: CoreError) -> Response {
    match err {
        CoreError::BadRequest(msg) | CoreError::Validation { message: msg, .. } => {
            let scim_type = if msg.to_ascii_lowercase().contains("filter") {
                Some("invalidFilter")
            } else {
                Some("invalidValue")
            };
            scim_error_response(StatusCode::BAD_REQUEST, scim_type, msg)
        }
        CoreError::Conflict(msg) => {
            scim_error_response(StatusCode::CONFLICT, Some("uniqueness"), msg)
        }
        CoreError::NotFound { .. } => {
            scim_error_response(StatusCode::NOT_FOUND, None, "SCIM resource not found")
        }
        CoreError::Unauthorized(msg) => scim_error_response(StatusCode::UNAUTHORIZED, None, msg),
        other => scim_error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
            other.to_string(),
        ),
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct ScimNameDto {
    formatted: String,
    given_name: String,
    family_name: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct ScimEmailDto {
    value: String,
    primary: bool,
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct ScimMetaDto {
    resource_type: &'static str,
    created: DateTime<Utc>,
    last_modified: DateTime<Utc>,
    location: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct ScimUserResourceDto {
    schemas: [&'static str; 1],
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    external_id: Option<String>,
    user_name: String,
    name: ScimNameDto,
    display_name: String,
    emails: Vec<ScimEmailDto>,
    active: bool,
    meta: ScimMetaDto,
}

impl ScimUserResourceDto {
    fn from_record(rec: ScimUserRecord, base_url: &str) -> Self {
        let formatted = format!("{} {}", rec.firstname, rec.lastname).trim().to_string();
        let display_name = if formatted.is_empty() {
            rec.login.clone()
        } else {
            formatted.clone()
        };
        let location = format!(
            "{}/scim/v2/Users/{}",
            base_url.trim_end_matches('/'),
            rec.id
        );
        Self {
            schemas: [SCIM_USER_SCHEMA],
            id: rec.id.to_string(),
            external_id: rec.external_subject,
            user_name: rec.login,
            name: ScimNameDto {
                formatted: display_name.clone(),
                given_name: rec.firstname,
                family_name: rec.lastname,
            },
            display_name,
            emails: if rec.mail.trim().is_empty() {
                Vec::new()
            } else {
                vec![ScimEmailDto {
                    value: rec.mail,
                    primary: true,
                    kind: "work",
                }]
            },
            active: rec.status == "active",
            meta: ScimMetaDto {
                resource_type: "User",
                created: rec.created_at,
                last_modified: rec.updated_at,
                location,
            },
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct ScimListResponseDto {
    schemas: [&'static str; 1],
    total_results: i64,
    start_index: i64,
    items_per_page: usize,
    #[serde(rename = "Resources")]
    resources: Vec<ScimUserResourceDto>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ScimListQuery {
    pub filter: Option<String>,
    pub start_index: Option<i64>,
    pub count: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ScimPatchRequest {
    #[serde(default)]
    pub schemas: Vec<String>,
    #[serde(rename = "Operations", default)]
    #[schema(value_type = Vec<Value>)]
    pub operations: Vec<ScimPatchOperation>,
}

#[utoipa::path(
    get,
    path = "/ServiceProviderConfig",
    tag = "scim",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "SCIM 2.0 ServiceProviderConfig", body = Value, content_type = "application/scim+json")
    )
)]
async fn service_provider_config(_auth: ScimClientAuth) -> impl IntoResponse {
    ScimJson(json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig"],
        "patch": { "supported": true },
        "bulk": { "supported": false, "maxOperations": 0, "maxPayloadSize": 0 },
        "filter": { "supported": true, "maxResults": 200 },
        "changePassword": { "supported": false },
        "sort": { "supported": false },
        "etag": { "supported": false },
        "authenticationSchemes": [
            {
                "type": "oauthbearertoken",
                "name": "OAuth Bearer Token",
                "description": "SCIM 2.0 Bearer Token authentication"
            }
        ]
    }))
}

#[utoipa::path(
    get,
    path = "/ResourceTypes",
    tag = "scim",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "SCIM 2.0 ResourceTypes", body = Value, content_type = "application/scim+json")
    )
)]
async fn resource_types(_auth: ScimClientAuth) -> impl IntoResponse {
    ScimJson(json!({
        "schemas": [SCIM_LIST_SCHEMA],
        "totalResults": 1,
        "startIndex": 1,
        "itemsPerPage": 1,
        "Resources": [
            {
                "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ResourceType"],
                "id": "User",
                "name": "User",
                "endpoint": "/Users",
                "description": "OpenHelm SCIM User Account",
                "schema": SCIM_USER_SCHEMA
            }
        ]
    }))
}

#[utoipa::path(
    get,
    path = "/Schemas",
    tag = "scim",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "SCIM 2.0 Schemas", body = Value, content_type = "application/scim+json")
    )
)]
async fn schemas(_auth: ScimClientAuth) -> impl IntoResponse {
    ScimJson(json!({
        "schemas": [SCIM_LIST_SCHEMA],
        "totalResults": 1,
        "startIndex": 1,
        "itemsPerPage": 1,
        "Resources": [
            {
                "id": SCIM_USER_SCHEMA,
                "name": "User",
                "description": "SCIM 2.0 Core User Schema",
                "attributes": [
                    { "name": "userName", "type": "string", "multiValued": false, "required": true, "uniqueness": "server" },
                    { "name": "externalId", "type": "string", "multiValued": false, "required": false },
                    { "name": "name", "type": "complex", "multiValued": false, "required": false },
                    { "name": "displayName", "type": "string", "multiValued": false, "required": false },
                    { "name": "emails", "type": "complex", "multiValued": true, "required": false },
                    { "name": "active", "type": "boolean", "multiValued": false, "required": false }
                ]
            }
        ]
    }))
}

#[utoipa::path(
    get,
    path = "/Users",
    tag = "scim",
    security(("bearer_auth" = [])),
    params(ScimListQuery),
    responses(
        (status = 200, description = "SCIM 2.0 User list", body = ScimListResponseDto, content_type = "application/scim+json")
    )
)]
async fn list_users(
    State(state): State<AppState>,
    auth: ScimClientAuth,
    Query(query): Query<ScimListQuery>,
) -> Response {
    let filter = match parse_scim_user_filter(query.filter.as_deref()) {
        Ok(f) => f,
        Err(e) => return map_core_err_to_scim(e),
    };
    let start_index = query.start_index.unwrap_or(1).max(1);
    let count = query.count.unwrap_or(100).clamp(0, 200);

    match ScimUserRepo::list_users(
        &state.0.pool,
        auth.org_id,
        auth.auth_provider_id,
        &filter,
        start_index,
        count,
    )
    .await
    {
        Ok((rows, total)) => {
            let resources: Vec<ScimUserResourceDto> = rows
                .into_iter()
                .map(|r| ScimUserResourceDto::from_record(r, &state.0.config.base_url))
                .collect();
            let items_per_page = resources.len();
            ScimJson(ScimListResponseDto {
                schemas: [SCIM_LIST_SCHEMA],
                total_results: total,
                start_index,
                items_per_page,
                resources,
            })
            .into_response()
        }
        Err(e) => map_db_err_to_scim(e),
    }
}

#[utoipa::path(
    post,
    path = "/Users",
    tag = "scim",
    security(("bearer_auth" = [])),
    request_body(content = Value, content_type = "application/scim+json"),
    responses(
        (status = 201, description = "SCIM 2.0 User created", body = ScimUserResourceDto, content_type = "application/scim+json")
    )
)]
async fn create_user(
    State(state): State<AppState>,
    auth: ScimClientAuth,
    Json(payload): Json<Value>,
) -> Response {
    let input = match parse_scim_user_payload(&payload, true) {
        Ok(i) => i,
        Err(e) => return map_core_err_to_scim(e),
    };
    match ScimUserRepo::create_user(&state.0.pool, auth.org_id, auth.auth_provider_id, &input)
        .await
    {
        Ok(rec) => {
            let dto = ScimUserResourceDto::from_record(rec, &state.0.config.base_url);
            let loc = dto.meta.location.clone();
            let bytes = serde_json::to_vec(&dto).unwrap_or_else(|_| b"{}".to_vec());
            Response::builder()
                .status(StatusCode::CREATED)
                .header(CONTENT_TYPE, SCIM_CONTENT_TYPE)
                .header(LOCATION, loc)
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(e) => map_db_err_to_scim(e),
    }
}

#[utoipa::path(
    get,
    path = "/Users/{id}",
    tag = "scim",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "SCIM User ID")),
    responses(
        (status = 200, description = "SCIM 2.0 User", body = ScimUserResourceDto, content_type = "application/scim+json"),
        (status = 404, description = "Not found")
    )
)]
async fn get_user(
    State(state): State<AppState>,
    auth: ScimClientAuth,
    Path(id): Path<String>,
) -> Response {
    let Ok(user_id) = id.parse::<i64>() else {
        return scim_error_response(StatusCode::NOT_FOUND, None, "SCIM user not found");
    };
    match ScimUserRepo::get_user_by_id(&state.0.pool, auth.org_id, auth.auth_provider_id, user_id)
        .await
    {
        Ok(Some(rec)) => ScimJson(ScimUserResourceDto::from_record(rec, &state.0.config.base_url))
            .into_response(),
        Ok(None) => scim_error_response(StatusCode::NOT_FOUND, None, "SCIM user not found"),
        Err(e) => map_db_err_to_scim(e),
    }
}

#[utoipa::path(
    put,
    path = "/Users/{id}",
    tag = "scim",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "SCIM User ID")),
    request_body(content = Value, content_type = "application/scim+json"),
    responses(
        (status = 200, description = "SCIM 2.0 User replaced", body = ScimUserResourceDto, content_type = "application/scim+json"),
        (status = 404, description = "Not found")
    )
)]
async fn replace_user(
    State(state): State<AppState>,
    auth: ScimClientAuth,
    Path(id): Path<String>,
    Json(payload): Json<Value>,
) -> Response {
    let Ok(user_id) = id.parse::<i64>() else {
        return scim_error_response(StatusCode::NOT_FOUND, None, "SCIM user not found");
    };
    let input = match parse_scim_user_payload(&payload, true) {
        Ok(i) => i,
        Err(e) => return map_core_err_to_scim(e),
    };
    match ScimUserRepo::replace_user(
        &state.0.pool,
        auth.org_id,
        auth.auth_provider_id,
        user_id,
        &input,
    )
    .await
    {
        Ok(rec) => ScimJson(ScimUserResourceDto::from_record(rec, &state.0.config.base_url))
            .into_response(),
        Err(e) => map_db_err_to_scim(e),
    }
}

#[utoipa::path(
    patch,
    path = "/Users/{id}",
    tag = "scim",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "SCIM User ID")),
    request_body(content = ScimPatchRequest, content_type = "application/scim+json"),
    responses(
        (status = 200, description = "SCIM 2.0 User patched", body = ScimUserResourceDto, content_type = "application/scim+json"),
        (status = 404, description = "Not found")
    )
)]
async fn patch_user(
    State(state): State<AppState>,
    auth: ScimClientAuth,
    Path(id): Path<String>,
    Json(req): Json<ScimPatchRequest>,
) -> Response {
    let Ok(user_id) = id.parse::<i64>() else {
        return scim_error_response(StatusCode::NOT_FOUND, None, "SCIM user not found");
    };
    if !req.schemas.is_empty() && !req.schemas.iter().any(|s| s == SCIM_PATCH_OP_SCHEMA) {
        return scim_error_response(
            StatusCode::BAD_REQUEST,
            Some("invalidSyntax"),
            "SCIM PATCH requires PatchOp schema",
        );
    }

    let current = match ScimUserRepo::get_user_by_id(
        &state.0.pool,
        auth.org_id,
        auth.auth_provider_id,
        user_id,
    )
    .await
    {
        Ok(Some(u)) => u,
        Ok(None) => return scim_error_response(StatusCode::NOT_FOUND, None, "SCIM user not found"),
        Err(e) => return map_db_err_to_scim(e),
    };

    let state_in = ScimUserState {
        external_id: current.external_subject,
        user_name: current.login,
        email: current.mail,
        firstname: current.firstname,
        lastname: current.lastname,
        active: current.status == "active",
    };

    let updated_input = match apply_scim_patch_ops(state_in, &req.operations) {
        Ok(i) => i,
        Err(e) => return map_core_err_to_scim(e),
    };

    match ScimUserRepo::replace_user(
        &state.0.pool,
        auth.org_id,
        auth.auth_provider_id,
        user_id,
        &updated_input,
    )
    .await
    {
        Ok(rec) => ScimJson(ScimUserResourceDto::from_record(rec, &state.0.config.base_url))
            .into_response(),
        Err(e) => map_db_err_to_scim(e),
    }
}

#[utoipa::path(
    delete,
    path = "/Users/{id}",
    tag = "scim",
    security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "SCIM User ID")),
    responses(
        (status = 204, description = "SCIM 2.0 User deleted"),
        (status = 404, description = "Not found")
    )
)]
async fn delete_user(
    State(state): State<AppState>,
    auth: ScimClientAuth,
    Path(id): Path<String>,
) -> Response {
    let Ok(user_id) = id.parse::<i64>() else {
        return scim_error_response(StatusCode::NOT_FOUND, None, "SCIM user not found");
    };
    match ScimUserRepo::delete_user(&state.0.pool, auth.org_id, auth.auth_provider_id, user_id)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => map_db_err_to_scim(e),
    }
}

pub fn not_found_response() -> Response {
    scim_error_response(StatusCode::NOT_FOUND, None, "SCIM endpoint not found")
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(service_provider_config))
        .routes(routes!(resource_types))
        .routes(routes!(schemas))
        .routes(routes!(list_users, create_user))
        .routes(routes!(get_user, replace_user, patch_user, delete_user))
}
