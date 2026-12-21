use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{
    ApproverType, AuthProviderKind, CoreError, CustomFieldFormat, CustomFieldTarget,
    StatusCategory,
};
use openhelm_db::{
    ApprovalGateWithSteps, AuthProviderRepo, AuthProviderRow, CreateApprovalGate,
    CreateApprovalStep, CreateAuthProvider, CreateCustomField, CreatePriority, CreateRole,
    CreateWorkflowRule, CreateWpStatus, CreateWpType, CustomFieldOptionRow, CustomFieldRepo,
    CustomFieldRow, CustomFieldWithOptions, PriorityRepo, PriorityRow, RoleRepo,
    RoleWithPermissions, UpdateApprovalGate, UpdateAuthProvider, UpdateCustomField,
    UpdatePriority, UpdateRole, UpdateWorkflowRule, UpdateWpStatus, UpdateWpType,
    UpsertCustomFieldOption, WorkflowApprovalGateRepo, WorkflowApprovalGateRow,
    WorkflowApprovalStepRow, WorkflowFilter, WorkflowRepo, WorkflowRow, WorkflowTransitionSpec,
    WpStatusRepo, WpStatusRow, WpTypeRepo, WpTypeRow,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

// ---- Roles ----

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub role_type: String,
    pub builtin: i32,
    pub position: i32,
    pub permissions: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<RoleWithPermissions> for RoleDto {
    fn from(r: RoleWithPermissions) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            name: r.name,
            role_type: r.role_type,
            builtin: r.builtin,
            position: r.position,
            permissions: r.permissions,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateRoleRequest {
    pub name: String,
    pub role_type: Option<String>,
    pub position: Option<i32>,
    pub permissions: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateRoleRequest {
    pub name: Option<String>,
    pub position: Option<i32>,
    pub permissions: Option<Vec<String>>,
}

#[utoipa::path(
    get, path = "/roles", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<RoleDto>))
)]
pub async fn list_roles(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<RoleDto>>> {
    let rows = RoleRepo::list(&state.0.pool, admin.org_id).await?;
    Ok(Json(rows.into_iter().map(RoleDto::from).collect()))
}

#[utoipa::path(
    post, path = "/roles", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateRoleRequest,
    responses((status = 201, body = RoleDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_role(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateRoleRequest>,
) -> ApiResult<(StatusCode, Json<RoleDto>)> {
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Role name is required")));
    }
    let role_type = req.role_type.unwrap_or_else(|| "project".to_string());
    if !matches!(role_type.as_str(), "project" | "global" | "work_package") {
        return Err(ApiError(CoreError::validation("Invalid role_type")));
    }
    let row = RoleRepo::create_with_permissions(
        &state.0.pool,
        admin.org_id,
        CreateRole {
            name: req.name,
            role_type,
            position: req.position.unwrap_or(10),
        },
        &req.permissions,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(RoleDto::from(row))))
}

#[utoipa::path(
    patch, path = "/roles/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Role ID")),
    request_body = UpdateRoleRequest,
    responses((status = 200, body = RoleDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn update_role(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateRoleRequest>,
) -> ApiResult<Json<RoleDto>> {
    let row = RoleRepo::update_with_permissions(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateRole {
            name: req.name,
            position: req.position,
        },
        req.permissions.as_deref(),
    )
    .await?;
    Ok(Json(RoleDto::from(row)))
}

#[utoipa::path(
    delete, path = "/roles/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Role ID")),
    responses((status = 204), (status = 409, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_role(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    RoleRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Types ----

#[derive(Debug, Serialize, ToSchema)]
pub struct WpTypeDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_milestone: bool,
    pub is_in_roadmap: bool,
    pub is_standard: bool,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<WpTypeRow> for WpTypeDto {
    fn from(t: WpTypeRow) -> Self {
        Self {
            id: t.id,
            org_id: t.org_id,
            name: t.name,
            color: t.color,
            position: t.position,
            is_default: t.is_default,
            is_milestone: t.is_milestone,
            is_in_roadmap: t.is_in_roadmap,
            is_standard: t.is_standard,
            description: t.description,
            created_at: t.created_at,
            updated_at: t.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWpTypeRequest {
    pub name: String,
    #[serde(alias = "color_hex")]
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub is_milestone: Option<bool>,
    pub is_in_roadmap: Option<bool>,
    pub is_standard: Option<bool>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWpTypeRequest {
    pub name: Option<String>,
    #[serde(alias = "color_hex")]
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub is_milestone: Option<bool>,
    pub is_in_roadmap: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub description: Option<Option<String>>,
}

#[utoipa::path(
    get, path = "/types", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WpTypeDto>))
)]
pub async fn list_types(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<WpTypeDto>>> {
    let rows = WpTypeRepo::list(&state.0.pool, admin.org_id).await?;
    Ok(Json(rows.into_iter().map(WpTypeDto::from).collect()))
}

#[utoipa::path(
    post, path = "/types", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateWpTypeRequest,
    responses((status = 201, body = WpTypeDto), (status = 409, body = openhelm_core::ErrorResponse))
)]
pub async fn create_type(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateWpTypeRequest>,
) -> ApiResult<(StatusCode, Json<WpTypeDto>)> {
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Type name is required")));
    }
    let row = WpTypeRepo::create(
        &state.0.pool,
        admin.org_id,
        CreateWpType {
            name: req.name,
            color: req.color.unwrap_or_else(|| "#1A67A3".to_string()),
            position: req.position.unwrap_or(10),
            is_default: req.is_default.unwrap_or(false),
            is_milestone: req.is_milestone.unwrap_or(false),
            is_in_roadmap: req.is_in_roadmap.unwrap_or(true),
            is_standard: req.is_standard.unwrap_or(false),
            description: req.description,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(WpTypeDto::from(row))))
}

#[utoipa::path(
    patch, path = "/types/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Type ID")),
    request_body = UpdateWpTypeRequest,
    responses((status = 200, body = WpTypeDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn update_type(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateWpTypeRequest>,
) -> ApiResult<Json<WpTypeDto>> {
    let row = WpTypeRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateWpType {
            name: req.name,
            color: req.color,
            position: req.position,
            is_default: req.is_default,
            is_milestone: req.is_milestone,
            is_in_roadmap: req.is_in_roadmap,
            description: req.description,
        },
    )
    .await?;
    Ok(Json(WpTypeDto::from(row)))
}

#[utoipa::path(
    delete, path = "/types/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Type ID")),
    responses((status = 204), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_type(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    WpTypeRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Statuses ----

#[derive(Debug, Serialize, ToSchema)]
pub struct WpStatusDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_closed: bool,
    pub is_readonly: bool,
    pub excluded_from_totals: bool,
    pub default_done_ratio: i32,
    pub category: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<WpStatusRow> for WpStatusDto {
    fn from(s: WpStatusRow) -> Self {
        Self {
            id: s.id,
            org_id: s.org_id,
            name: s.name,
            color: s.color,
            position: s.position,
            is_default: s.is_default,
            is_closed: s.is_closed,
            is_readonly: s.is_readonly,
            excluded_from_totals: s.excluded_from_totals,
            default_done_ratio: s.default_done_ratio,
            category: s.category,
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWpStatusRequest {
    pub name: String,
    #[serde(alias = "color_hex")]
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub is_closed: Option<bool>,
    pub is_readonly: Option<bool>,
    pub excluded_from_totals: Option<bool>,
    pub default_done_ratio: Option<i32>,
    pub category: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWpStatusRequest {
    pub name: Option<String>,
    #[serde(alias = "color_hex")]
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub is_closed: Option<bool>,
    pub is_readonly: Option<bool>,
    pub excluded_from_totals: Option<bool>,
    pub default_done_ratio: Option<i32>,
    pub category: Option<String>,
}

#[utoipa::path(
    get, path = "/statuses", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WpStatusDto>))
)]
pub async fn list_statuses(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<WpStatusDto>>> {
    let rows = WpStatusRepo::list(&state.0.pool, admin.org_id).await?;
    Ok(Json(rows.into_iter().map(WpStatusDto::from).collect()))
}

#[utoipa::path(
    post, path = "/statuses", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateWpStatusRequest,
    responses((status = 201, body = WpStatusDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_status(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateWpStatusRequest>,
) -> ApiResult<(StatusCode, Json<WpStatusDto>)> {
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Status name is required")));
    }
    let ratio = req.default_done_ratio.unwrap_or(0);
    if !(0..=100).contains(&ratio) {
        return Err(ApiError(CoreError::validation(
            "default_done_ratio must be between 0 and 100",
        )));
    }
    let category = req.category.unwrap_or_else(|| {
        if req.is_closed.unwrap_or(false) {
            "closed".to_string()
        } else {
            "in_progress".to_string()
        }
    });
    StatusCategory::try_from(category.as_str()).map_err(ApiError)?;

    let row = WpStatusRepo::create(
        &state.0.pool,
        admin.org_id,
        CreateWpStatus {
            name: req.name,
            color: req.color.unwrap_or_else(|| "#1A67A3".to_string()),
            position: req.position.unwrap_or(10),
            is_default: req.is_default.unwrap_or(false),
            is_closed: req.is_closed.unwrap_or(false),
            is_readonly: req.is_readonly.unwrap_or(false),
            excluded_from_totals: req.excluded_from_totals.unwrap_or(false),
            default_done_ratio: ratio,
            category,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(WpStatusDto::from(row))))
}

#[utoipa::path(
    patch, path = "/statuses/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Status ID")),
    request_body = UpdateWpStatusRequest,
    responses((status = 200, body = WpStatusDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn update_status(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateWpStatusRequest>,
) -> ApiResult<Json<WpStatusDto>> {
    if let Some(ratio) = req.default_done_ratio {
        if !(0..=100).contains(&ratio) {
            return Err(ApiError(CoreError::validation(
                "default_done_ratio must be between 0 and 100",
            )));
        }
    }
    if let Some(cat) = req.category.as_deref() {
        StatusCategory::try_from(cat).map_err(ApiError)?;
    }

    let row = WpStatusRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateWpStatus {
            name: req.name,
            color: req.color,
            position: req.position,
            is_default: req.is_default,
            is_closed: req.is_closed,
            is_readonly: req.is_readonly,
            excluded_from_totals: req.excluded_from_totals,
            default_done_ratio: req.default_done_ratio,
            category: req.category,
        },
    )
    .await?;
    Ok(Json(WpStatusDto::from(row)))
}

#[utoipa::path(
    delete, path = "/statuses/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Status ID")),
    responses((status = 204), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_status(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    WpStatusRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Priorities ----

#[derive(Debug, Serialize, ToSchema)]
pub struct PriorityDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<PriorityRow> for PriorityDto {
    fn from(p: PriorityRow) -> Self {
        Self {
            id: p.id,
            org_id: p.org_id,
            name: p.name,
            color: p.color,
            position: p.position,
            is_default: p.is_default,
            active: p.active,
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreatePriorityRequest {
    pub name: String,
    #[serde(alias = "color_hex")]
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub active: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdatePriorityRequest {
    pub name: Option<String>,
    #[serde(alias = "color_hex")]
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub active: Option<bool>,
}

#[utoipa::path(
    get, path = "/priorities", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<PriorityDto>))
)]
pub async fn list_priorities(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<PriorityDto>>> {
    let rows = PriorityRepo::list(&state.0.pool, admin.org_id, false).await?;
    Ok(Json(rows.into_iter().map(PriorityDto::from).collect()))
}

#[utoipa::path(
    post, path = "/priorities", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreatePriorityRequest,
    responses((status = 201, body = PriorityDto))
)]
pub async fn create_priority(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreatePriorityRequest>,
) -> ApiResult<(StatusCode, Json<PriorityDto>)> {
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Priority name is required")));
    }
    let row = PriorityRepo::create(
        &state.0.pool,
        admin.org_id,
        CreatePriority {
            name: req.name,
            color: req.color.unwrap_or_else(|| "#737373".to_string()),
            position: req.position.unwrap_or(10),
            is_default: req.is_default.unwrap_or(false),
            active: req.active.unwrap_or(true),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(PriorityDto::from(row))))
}

#[utoipa::path(
    patch, path = "/priorities/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Priority ID")),
    request_body = UpdatePriorityRequest,
    responses((status = 200, body = PriorityDto))
)]
pub async fn update_priority(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdatePriorityRequest>,
) -> ApiResult<Json<PriorityDto>> {
    let row = PriorityRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdatePriority {
            name: req.name,
            color: req.color,
            position: req.position,
            is_default: req.is_default,
            active: req.active,
        },
    )
    .await?;
    Ok(Json(PriorityDto::from(row)))
}

#[utoipa::path(
    delete, path = "/priorities/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Priority ID")),
    responses((status = 204))
)]
pub async fn delete_priority(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    PriorityRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Custom Fields ----

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CustomFieldOptionDto {
    pub id: Option<i64>,
    pub value: String,
    pub position: i32,
    pub is_default: bool,
}

impl From<CustomFieldOptionRow> for CustomFieldOptionDto {
    fn from(o: CustomFieldOptionRow) -> Self {
        Self {
            id: Some(o.id),
            value: o.value,
            position: o.position,
            is_default: o.is_default,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomFieldDto {
    pub id: i64,
    pub org_id: i64,
    pub customized_type: String,
    pub name: String,
    pub field_key: String,
    pub field_format: String,
    pub is_required: bool,
    pub is_for_all: bool,
    pub is_filter: bool,
    pub searchable: bool,
    pub editable: bool,
    pub multi_value: bool,
    pub admin_only: bool,
    pub default_value: Option<String>,
    pub position: i32,
    pub settings: serde_json::Value,
    pub options: Vec<CustomFieldOptionDto>,
    pub project_ids: Vec<i64>,
    pub type_ids: Vec<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<CustomFieldWithOptions> for CustomFieldDto {
    fn from(w: CustomFieldWithOptions) -> Self {
        let CustomFieldWithOptions {
            field,
            options,
            project_ids,
            type_ids,
        } = w;
        Self::from_parts(field, options, project_ids, type_ids)
    }
}

impl CustomFieldDto {
    fn from_parts(
        f: CustomFieldRow,
        opts: Vec<CustomFieldOptionRow>,
        project_ids: Vec<i64>,
        type_ids: Vec<i64>,
    ) -> Self {
        Self {
            id: f.id,
            org_id: f.org_id,
            customized_type: f.customized_type,
            name: f.name,
            field_key: f.field_key,
            field_format: f.field_format,
            is_required: f.is_required,
            is_for_all: f.is_for_all,
            is_filter: f.is_filter,
            searchable: f.searchable,
            editable: f.editable,
            multi_value: f.multi_value,
            admin_only: f.admin_only,
            default_value: f.default_value,
            position: f.position,
            settings: f.settings,
            options: opts.into_iter().map(CustomFieldOptionDto::from).collect(),
            project_ids,
            type_ids,
            created_at: f.created_at,
            updated_at: f.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCustomFieldOptionInput {
    pub value: String,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCustomFieldRequest {
    pub customized_type: Option<String>,
    pub name: String,
    pub field_key: Option<String>,
    pub field_format: String,
    pub is_required: Option<bool>,
    pub is_for_all: Option<bool>,
    pub is_filter: Option<bool>,
    pub searchable: Option<bool>,
    pub editable: Option<bool>,
    pub multi_value: Option<bool>,
    pub admin_only: Option<bool>,
    pub default_value: Option<String>,
    pub position: Option<i32>,
    pub settings: Option<serde_json::Value>,
    pub options: Option<Vec<CreateCustomFieldOptionInput>>,
    pub project_ids: Option<Vec<i64>>,
    pub type_ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCustomFieldRequest {
    pub name: Option<String>,
    pub is_required: Option<bool>,
    pub is_for_all: Option<bool>,
    pub is_filter: Option<bool>,
    pub searchable: Option<bool>,
    pub editable: Option<bool>,
    pub multi_value: Option<bool>,
    pub admin_only: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub default_value: Option<Option<String>>,
    pub position: Option<i32>,
    pub settings: Option<serde_json::Value>,
    pub options: Option<Vec<CreateCustomFieldOptionInput>>,
    pub project_ids: Option<Vec<i64>>,
    pub type_ids: Option<Vec<i64>>,
}

#[utoipa::path(
    get, path = "/custom-fields", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<CustomFieldDto>))
)]
pub async fn list_custom_fields(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<CustomFieldDto>>> {
    let rows = CustomFieldRepo::list(&state.0.pool, admin.org_id, None).await?;
    Ok(Json(rows.into_iter().map(CustomFieldDto::from).collect()))
}

#[utoipa::path(
    post, path = "/custom-fields", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateCustomFieldRequest,
    responses((status = 201, body = CustomFieldDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_custom_field(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateCustomFieldRequest>,
) -> ApiResult<(StatusCode, Json<CustomFieldDto>)> {
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Custom field name is required")));
    }
    let customized_type = req.customized_type.unwrap_or_else(|| "WorkPackage".to_string());
    CustomFieldTarget::try_from(customized_type.as_str()).map_err(ApiError)?;
    CustomFieldFormat::try_from(req.field_format.as_str()).map_err(ApiError)?;

    let field_key = req
        .field_key
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            req.name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect()
        });

    let opts: Vec<UpsertCustomFieldOption> = req
        .options
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, o)| UpsertCustomFieldOption {
            value: o.value,
            position: o.position.unwrap_or((i + 1) as i32),
            is_default: o.is_default.unwrap_or(false),
        })
        .collect();

    let created = CustomFieldRepo::create_with_options(
        &state.0.pool,
        admin.org_id,
        CreateCustomField {
            customized_type,
            name: req.name,
            field_key,
            field_format: req.field_format,
            is_required: req.is_required.unwrap_or(false),
            is_for_all: req.is_for_all.unwrap_or(false),
            is_filter: req.is_filter.unwrap_or(true),
            searchable: req.searchable.unwrap_or(false),
            editable: req.editable.unwrap_or(true),
            multi_value: req.multi_value.unwrap_or(false),
            admin_only: req.admin_only.unwrap_or(false),
            default_value: req.default_value,
            position: req.position.unwrap_or(1),
            settings: req.settings.unwrap_or_else(|| serde_json::json!({})),
            project_ids: req.project_ids.unwrap_or_default(),
            type_ids: req.type_ids.unwrap_or_default(),
        },
        &opts,
    )
    .await?;

    Ok((StatusCode::CREATED, Json(CustomFieldDto::from(created))))
}

#[utoipa::path(
    patch, path = "/custom-fields/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "CustomField ID")),
    request_body = UpdateCustomFieldRequest,
    responses((status = 200, body = CustomFieldDto))
)]
pub async fn update_custom_field(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCustomFieldRequest>,
) -> ApiResult<Json<CustomFieldDto>> {
    let opts: Option<Vec<UpsertCustomFieldOption>> = req.options.map(|list| {
        list.into_iter()
            .enumerate()
            .map(|(i, o)| UpsertCustomFieldOption {
                value: o.value,
                position: o.position.unwrap_or((i + 1) as i32),
                is_default: o.is_default.unwrap_or(false),
            })
            .collect()
    });

    let updated = CustomFieldRepo::update_with_options(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateCustomField {
            name: req.name,
            is_required: req.is_required,
            is_for_all: req.is_for_all,
            is_filter: req.is_filter,
            searchable: req.searchable,
            editable: req.editable,
            multi_value: req.multi_value,
            admin_only: req.admin_only,
            default_value: req.default_value,
            position: req.position,
            settings: req.settings,
            project_ids: req.project_ids,
            type_ids: req.type_ids,
        },
        opts.as_deref(),
    )
    .await?;
    Ok(Json(CustomFieldDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/custom-fields/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "CustomField ID")),
    responses((status = 204))
)]
pub async fn delete_custom_field(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    CustomFieldRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Workflows ----

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkflowDto {
    pub id: i64,
    pub org_id: i64,
    pub type_id: i64,
    pub role_id: i64,
    pub old_status_id: i64,
    pub new_status_id: i64,
    pub assignee: bool,
    pub author: bool,
    pub created_at: DateTime<Utc>,
}

impl From<WorkflowRow> for WorkflowDto {
    fn from(w: WorkflowRow) -> Self {
        Self {
            id: w.id,
            org_id: w.org_id,
            type_id: w.type_id,
            role_id: w.role_id,
            old_status_id: w.old_status_id,
            new_status_id: w.new_status_id,
            assignee: w.assignee,
            author: w.author,
            created_at: w.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListWorkflowsQuery {
    pub type_id: Option<i64>,
    pub role_id: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct WorkflowTransitionInput {
    pub old_status_id: i64,
    pub new_status_id: i64,
    pub assignee_only: Option<bool>,
    pub author_only: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum CreateWorkflowRequest {
    Batch {
        type_id: i64,
        role_id: i64,
        transitions: Vec<WorkflowTransitionInput>,
    },
    Single {
        type_id: i64,
        role_id: i64,
        old_status_id: i64,
        new_status_id: i64,
        assignee_only: Option<bool>,
        author_only: Option<bool>,
    },
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum CreateWorkflowResponse {
    Single(WorkflowDto),
    Batch(Vec<WorkflowDto>),
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWorkflowRequest {
    pub assignee_only: Option<bool>,
    pub author_only: Option<bool>,
}

#[utoipa::path(
    get, path = "/workflows", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WorkflowDto>))
)]
pub async fn list_workflows(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Query(query): Query<ListWorkflowsQuery>,
) -> ApiResult<Json<Vec<WorkflowDto>>> {
    let rows = WorkflowRepo::list(
        &state.0.pool,
        admin.org_id,
        WorkflowFilter {
            type_id: query.type_id,
            role_id: query.role_id,
        },
    )
    .await?;
    Ok(Json(rows.into_iter().map(WorkflowDto::from).collect()))
}

#[utoipa::path(
    post, path = "/workflows", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateWorkflowRequest,
    responses((status = 201, body = CreateWorkflowResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_workflow(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateWorkflowRequest>,
) -> ApiResult<(StatusCode, Json<CreateWorkflowResponse>)> {
    match req {
        CreateWorkflowRequest::Single {
            type_id,
            role_id,
            old_status_id,
            new_status_id,
            assignee_only,
            author_only,
        } => {
            let row = WorkflowRepo::create(
                &state.0.pool,
                admin.org_id,
                CreateWorkflowRule {
                    type_id,
                    role_id,
                    old_status_id,
                    new_status_id,
                    assignee: assignee_only.unwrap_or(false),
                    author: author_only.unwrap_or(false),
                },
            )
            .await?;
            Ok((
                StatusCode::CREATED,
                Json(CreateWorkflowResponse::Single(WorkflowDto::from(row))),
            ))
        }
        CreateWorkflowRequest::Batch {
            type_id,
            role_id,
            transitions,
        } => {
            let specs: Vec<WorkflowTransitionSpec> = transitions
                .into_iter()
                .map(|t| WorkflowTransitionSpec {
                    old_status_id: t.old_status_id,
                    new_status_id: t.new_status_id,
                    assignee: t.assignee_only.unwrap_or(false),
                    author: t.author_only.unwrap_or(false),
                })
                .collect();
            let rows = WorkflowRepo::replace_matrix_for_type_role(
                &state.0.pool,
                admin.org_id,
                type_id,
                role_id,
                &specs,
            )
            .await?;
            Ok((
                StatusCode::CREATED,
                Json(CreateWorkflowResponse::Batch(
                    rows.into_iter().map(WorkflowDto::from).collect(),
                )),
            ))
        }
    }
}

#[utoipa::path(
    patch, path = "/workflows/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Workflow ID")),
    request_body = UpdateWorkflowRequest,
    responses((status = 200, body = WorkflowDto))
)]
pub async fn update_workflow(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateWorkflowRequest>,
) -> ApiResult<Json<WorkflowDto>> {
    let row = WorkflowRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateWorkflowRule {
            assignee: req.assignee_only,
            author: req.author_only,
        },
    )
    .await?;
    Ok(Json(WorkflowDto::from(row)))
}

#[utoipa::path(
    delete, path = "/workflows/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Workflow ID")),
    responses((status = 204))
)]
pub async fn delete_workflow(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    WorkflowRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Workflow Approval Gates ----

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkflowApprovalStepDto {
    pub id: i64,
    pub gate_id: i64,
    pub step_order: i32,
    pub approver_type: String,
    pub role_id: Option<i64>,
    pub specific_user_id: Option<i64>,
    pub name: Option<String>,
}

impl From<WorkflowApprovalStepRow> for WorkflowApprovalStepDto {
    fn from(s: WorkflowApprovalStepRow) -> Self {
        Self {
            id: s.id,
            gate_id: s.gate_id,
            step_order: s.step_order,
            approver_type: s.approver_type,
            role_id: s.role_id,
            specific_user_id: s.specific_user_id,
            name: s.name,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkflowApprovalGateDto {
    pub id: i64,
    pub org_id: i64,
    pub type_id: i64,
    pub from_status_id: i64,
    pub to_status_id: i64,
    pub reject_to_status_id: i64,
    pub name: String,
    pub enabled: bool,
    pub require_comment_on_approve: bool,
    pub steps: Vec<WorkflowApprovalStepDto>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ApprovalGateWithSteps> for WorkflowApprovalGateDto {
    fn from(w: ApprovalGateWithSteps) -> Self {
        Self::from_parts(w.gate, w.steps)
    }
}

impl WorkflowApprovalGateDto {
    fn from_parts(g: WorkflowApprovalGateRow, steps: Vec<WorkflowApprovalStepRow>) -> Self {
        Self {
            id: g.id,
            org_id: g.org_id,
            type_id: g.type_id,
            from_status_id: g.from_status_id,
            to_status_id: g.to_status_id,
            reject_to_status_id: g.reject_to_status_id,
            name: g.name,
            enabled: g.enabled,
            require_comment_on_approve: g.require_comment_on_approve,
            steps: steps.into_iter().map(WorkflowApprovalStepDto::from).collect(),
            created_at: g.created_at,
            updated_at: g.updated_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListGatesQuery {
    pub type_id: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ApprovalStepInput {
    pub step_order: i32,
    pub approver_type: String,
    pub role_id: Option<i64>,
    pub specific_user_id: Option<i64>,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateApprovalGateRequest {
    pub type_id: i64,
    pub from_status_id: i64,
    pub to_status_id: i64,
    pub reject_to_status_id: i64,
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub require_comment_on_approve: Option<bool>,
    pub steps: Vec<ApprovalStepInput>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateApprovalGateRequest {
    pub reject_to_status_id: Option<i64>,
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub require_comment_on_approve: Option<bool>,
    pub steps: Option<Vec<ApprovalStepInput>>,
}

#[utoipa::path(
    get, path = "/workflow-approval-gates", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WorkflowApprovalGateDto>))
)]
pub async fn list_approval_gates(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Query(query): Query<ListGatesQuery>,
) -> ApiResult<Json<Vec<WorkflowApprovalGateDto>>> {
    let rows = WorkflowApprovalGateRepo::list(&state.0.pool, admin.org_id, query.type_id).await?;
    Ok(Json(
        rows.into_iter().map(WorkflowApprovalGateDto::from).collect(),
    ))
}

#[utoipa::path(
    post, path = "/workflow-approval-gates", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateApprovalGateRequest,
    responses((status = 201, body = WorkflowApprovalGateDto), (status = 409, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_approval_gate(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateApprovalGateRequest>,
) -> ApiResult<(StatusCode, Json<WorkflowApprovalGateDto>)> {
    for s in &req.steps {
        ApproverType::try_from(s.approver_type.as_str()).map_err(ApiError)?;
    }
    let steps: Vec<CreateApprovalStep> = req
        .steps
        .into_iter()
        .map(|s| CreateApprovalStep {
            step_order: s.step_order,
            approver_type: s.approver_type,
            role_id: s.role_id,
            specific_user_id: s.specific_user_id,
            name: s.name,
        })
        .collect();

    let created = WorkflowApprovalGateRepo::create_with_steps(
        &state.0.pool,
        admin.org_id,
        CreateApprovalGate {
            type_id: req.type_id,
            from_status_id: req.from_status_id,
            to_status_id: req.to_status_id,
            reject_to_status_id: req.reject_to_status_id,
            name: req.name.unwrap_or_else(|| "Approval Gate".to_string()),
            enabled: req.enabled.unwrap_or(true),
            require_comment_on_approve: req.require_comment_on_approve.unwrap_or(false),
        },
        &steps,
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(WorkflowApprovalGateDto::from(created)),
    ))
}

#[utoipa::path(
    patch, path = "/workflow-approval-gates/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Gate ID")),
    request_body = UpdateApprovalGateRequest,
    responses((status = 200, body = WorkflowApprovalGateDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn update_approval_gate(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateApprovalGateRequest>,
) -> ApiResult<Json<WorkflowApprovalGateDto>> {
    if let Some(steps) = &req.steps {
        for s in steps {
            ApproverType::try_from(s.approver_type.as_str()).map_err(ApiError)?;
        }
    }
    let steps: Option<Vec<CreateApprovalStep>> = req.steps.map(|list| {
        list.into_iter()
            .map(|s| CreateApprovalStep {
                step_order: s.step_order,
                approver_type: s.approver_type,
                role_id: s.role_id,
                specific_user_id: s.specific_user_id,
                name: s.name,
            })
            .collect()
    });

    let updated = WorkflowApprovalGateRepo::update_with_steps(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateApprovalGate {
            reject_to_status_id: req.reject_to_status_id,
            name: req.name,
            enabled: req.enabled,
            require_comment_on_approve: req.require_comment_on_approve,
        },
        steps.as_deref(),
    )
    .await?;

    Ok(Json(WorkflowApprovalGateDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/workflow-approval-gates/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Gate ID")),
    responses((status = 204))
)]
pub async fn delete_approval_gate(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    WorkflowApprovalGateRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Auth Providers ----

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthProviderDto {
    pub id: i64,
    pub org_id: i64,
    pub provider_type: String,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub limit_self_registration: bool,
    pub options: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn mask_provider_options(options: serde_json::Value) -> serde_json::Value {
    let mut obj = match options {
        serde_json::Value::Object(m) => m,
        other => return other,
    };
    for secret_key in ["client_secret", "account_password", "bind_password", "sp_private_key"] {
        if let Some(val) = obj.get_mut(secret_key) {
            if val.as_str().map(|s| !s.is_empty()).unwrap_or(false) {
                *val = serde_json::Value::String("***".to_string());
            }
        }
    }
    serde_json::Value::Object(obj)
}

impl From<AuthProviderRow> for AuthProviderDto {
    fn from(p: AuthProviderRow) -> Self {
        Self {
            id: p.id,
            org_id: p.org_id,
            provider_type: p.provider_type,
            slug: p.slug,
            display_name: p.display_name,
            enabled: p.enabled,
            limit_self_registration: p.limit_self_registration,
            options: mask_provider_options(p.options),
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateAuthProviderRequest {
    pub provider_type: String,
    pub slug: String,
    pub display_name: String,
    pub enabled: Option<bool>,
    pub limit_self_registration: Option<bool>,
    pub options: serde_json::Value,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateAuthProviderRequest {
    pub display_name: Option<String>,
    pub enabled: Option<bool>,
    pub limit_self_registration: Option<bool>,
    pub options: Option<serde_json::Value>,
}

fn validate_provider_options(kind: AuthProviderKind, options: &serde_json::Value) -> ApiResult<()> {
    let obj = options.as_object().ok_or_else(|| {
        ApiError(CoreError::validation("options must be a JSON object"))
    })?;
    match kind {
        AuthProviderKind::Oidc => {
            for key in ["issuer_url", "client_id"] {
                if obj
                    .get(key)
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_none()
                {
                    return Err(ApiError(CoreError::validation(format!(
                        "OIDC options require non-empty '{key}'"
                    ))));
                }
            }
        }
        AuthProviderKind::Ldap => {
            for key in ["host", "base_dn"] {
                if obj
                    .get(key)
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_none()
                {
                    return Err(ApiError(CoreError::validation(format!(
                        "LDAP options require non-empty '{key}'"
                    ))));
                }
            }
        }
        AuthProviderKind::Saml => {
            let sso_url = obj
                .get("idp_sso_service_url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ApiError(CoreError::validation(
                        "SAML options require non-empty 'idp_sso_service_url'",
                    ))
                })?;
            let parsed_url = url::Url::parse(sso_url).map_err(|e| {
                ApiError(CoreError::validation(format!(
                    "SAML 'idp_sso_service_url' is not a valid URL: {e}"
                )))
            })?;
            if !matches!(parsed_url.scheme(), "http" | "https") {
                return Err(ApiError(CoreError::validation(
                    "SAML 'idp_sso_service_url' must use http or https",
                )));
            }
            let cert_str = obj
                .get("idp_cert")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ApiError(CoreError::validation(
                        "SAML options require non-empty 'idp_cert'",
                    ))
                })?;
            openhelm_auth::SamlService::parse_idp_cert(cert_str).map_err(ApiError)?;
            if let Some(was) = obj.get("want_assertions_signed") {
                if !was.is_null() && was.as_bool() != Some(true) {
                    return Err(ApiError(CoreError::validation(
                        "SAML 'want_assertions_signed' cannot be disabled (must be true)",
                    )));
                }
            }
        }
        AuthProviderKind::Scim => {}
    }
    Ok(())
}

#[utoipa::path(
    get, path = "/auth-providers", tag = "admin-metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<AuthProviderDto>))
)]
pub async fn list_auth_providers(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
) -> ApiResult<Json<Vec<AuthProviderDto>>> {
    let rows = AuthProviderRepo::list(&state.0.pool, admin.org_id, true).await?;
    Ok(Json(rows.into_iter().map(AuthProviderDto::from).collect()))
}

#[utoipa::path(
    post, path = "/auth-providers", tag = "admin-metadata", security(("bearer_auth" = [])),
    request_body = CreateAuthProviderRequest,
    responses((status = 201, body = AuthProviderDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_auth_provider(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateAuthProviderRequest>,
) -> ApiResult<(StatusCode, Json<AuthProviderDto>)> {
    let kind = AuthProviderKind::try_from(req.provider_type.as_str()).map_err(ApiError)?;
    let slug = req.slug.trim().to_string();
    if slug.is_empty()
        || !slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(ApiError(CoreError::validation(
            "slug must match [a-z0-9-]+",
        )));
    }
    validate_provider_options(kind, &req.options)?;

    let row = AuthProviderRepo::create(
        &state.0.pool,
        admin.org_id,
        admin.user_id,
        CreateAuthProvider {
            provider_type: kind.as_str().to_string(),
            slug,
            display_name: req.display_name.trim().to_string(),
            enabled: req.enabled.unwrap_or(true),
            limit_self_registration: req.limit_self_registration.unwrap_or(false),
            options: req.options,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(AuthProviderDto::from(row))))
}

#[utoipa::path(
    patch, path = "/auth-providers/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "AuthProvider ID")),
    request_body = UpdateAuthProviderRequest,
    responses((status = 200, body = AuthProviderDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn update_auth_provider(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateAuthProviderRequest>,
) -> ApiResult<Json<AuthProviderDto>> {
    let merged_options = if let Some(opts) = req.options {
        let existing = AuthProviderRepo::get_by_id(&state.0.pool, admin.org_id, id)
            .await?
            .ok_or(ApiError(CoreError::NotFound {
                entity: "AuthProvider",
            }))?;
        let kind = AuthProviderKind::try_from(existing.provider_type.as_str()).map_err(ApiError)?;
        validate_provider_options(kind, &opts)?;

        let mut incoming_obj = opts.as_object().cloned().unwrap_or_default();
        if let Some(existing_obj) = existing.options.as_object() {
            for secret_key in ["client_secret", "account_password", "bind_password", "sp_private_key"] {
                let should_preserve = match incoming_obj.get(secret_key) {
                    None => true,
                    Some(serde_json::Value::String(s)) if s == "***" => true,
                    _ => false,
                };
                if should_preserve {
                    if let Some(prev_val) = existing_obj.get(secret_key) {
                        incoming_obj.insert(secret_key.to_string(), prev_val.clone());
                    }
                }
            }
        }
        Some(serde_json::Value::Object(incoming_obj))
    } else {
        None
    };

    let row = AuthProviderRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateAuthProvider {
            display_name: req.display_name,
            enabled: req.enabled,
            limit_self_registration: req.limit_self_registration,
            options: merged_options,
        },
    )
    .await?;
    Ok(Json(AuthProviderDto::from(row)))
}

#[utoipa::path(
    delete, path = "/auth-providers/{id}", tag = "admin-metadata", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "AuthProvider ID")),
    responses((status = 204))
)]
pub async fn delete_auth_provider(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    AuthProviderRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_roles, create_role))
        .routes(routes!(update_role, delete_role))
        .routes(routes!(list_types, create_type))
        .routes(routes!(update_type, delete_type))
        .routes(routes!(list_statuses, create_status))
        .routes(routes!(update_status, delete_status))
        .routes(routes!(list_priorities, create_priority))
        .routes(routes!(update_priority, delete_priority))
        .routes(routes!(list_custom_fields, create_custom_field))
        .routes(routes!(update_custom_field, delete_custom_field))
        .routes(routes!(list_workflows, create_workflow))
        .routes(routes!(update_workflow, delete_workflow))
        .routes(routes!(list_approval_gates, create_approval_gate))
        .routes(routes!(update_approval_gate, delete_approval_gate))
        .routes(routes!(list_auth_providers, create_auth_provider))
        .routes(routes!(update_auth_provider, delete_auth_provider))
}
