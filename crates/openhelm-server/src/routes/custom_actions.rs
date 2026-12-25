use crate::error::{ApiError, ApiResult};
use crate::extractors::{authorize_project_by_id, require_module_enabled, AuthUser};
use crate::routes::admin::custom_actions::CustomActionDto;
use crate::routes::approvals::ApprovalRequestDetailDto;
use crate::routes::deserialize_double_option;
use crate::routes::work_packages::{WorkPackageDto, WorkPackageMutationResponse};
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::NaiveDate;
use openhelm_core::{BulkWorkPackageAction, CoreError, EnabledModule, Permission};
use openhelm_db::{
    BulkExecuteInput, CustomActionRepo, ProjectRbacRepo, UpdateWorkPackage, WorkPackageRepo,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Deserialize)]
pub struct ListPublicCustomActionsQuery {
    pub work_package_id: Option<i64>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct ExecuteCustomActionRequest {
    pub lock_version: Option<i32>,
    pub initiate_approval: Option<bool>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct BulkWorkPackageUpdates {
    pub project_id: Option<i64>,
    pub type_id: Option<i64>,
    pub status_id: Option<i64>,
    pub initiate_approval: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub priority_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub category_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub version_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub assigned_to_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub responsible_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_id: Option<Option<i64>>,
    pub subject: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub start_date: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub due_date: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub duration: Option<Option<i32>>,
    pub done_ratio: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub estimated_hours: Option<Option<f64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub remaining_hours: Option<Option<f64>>,
    pub schedule_manually: Option<bool>,
    pub ignore_non_working_days: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub story_points: Option<Option<i32>>,
    pub custom_data: Option<serde_json::Value>,
    pub comment: Option<String>,
    pub is_internal: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkWorkPackagesRequest {
    pub action: String,
    pub work_package_ids: Vec<i64>,
    pub target_project_id: Option<i64>,
    pub updates: Option<BulkWorkPackageUpdates>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BulkWorkPackagesResponse {
    pub action: String,
    pub updated_count: usize,
    pub deleted_count: usize,
    pub work_package_ids: Vec<i64>,
    pub work_packages: Vec<WorkPackageDto>,
}

#[utoipa::path(
    get,
    path = "/custom-actions",
    tag = "custom-actions",
    security(("bearer_auth" = [])),
    params(("work_package_id" = Option<i64>, Query, description = "Optional work package filter")),
    responses((status = 200, body = Vec<CustomActionDto>))
)]
pub async fn list_available_custom_actions(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListPublicCustomActionsQuery>,
) -> ApiResult<Json<Vec<CustomActionDto>>> {
    if let Some(wp_id) = query.work_package_id {
        return list_custom_actions_for_wp(State(state), auth, Path(wp_id)).await;
    }
    if !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "Administrator privileges required to list custom actions without work_package_id"
                .into(),
        )));
    }
    let rows = CustomActionRepo::list(&state.0.pool, auth.org_id).await?;
    Ok(Json(rows.into_iter().map(CustomActionDto::from).collect()))
}

#[utoipa::path(
    get,
    path = "/work-packages/{id}/custom-actions",
    tag = "custom-actions",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = Vec<CustomActionDto>), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn list_custom_actions_for_wp(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<CustomActionDto>>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ViewWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    if !auth.is_admin && !perms.contains(Permission::EditWorkPackages) {
        return Ok(Json(Vec::new()));
    }

    let role_ids = ProjectRbacRepo::effective_role_ids_with_public_fallback(
        &state.0.pool,
        auth.org_id,
        project.id,
        project.public,
        auth.user_id,
    )
    .await?;

    let rows = CustomActionRepo::list_matching_for_wp(
        &state.0.pool,
        auth.org_id,
        &wp,
        &role_ids,
        auth.is_admin,
    )
    .await?;
    Ok(Json(rows.into_iter().map(CustomActionDto::from).collect()))
}

#[utoipa::path(
    post,
    path = "/work-packages/{id}/custom-actions/{action_id}/execute",
    tag = "custom-actions",
    security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Work Package ID"),
        ("action_id" = i64, Path, description = "Custom Action ID")
    ),
    request_body = Option<ExecuteCustomActionRequest>,
    responses(
        (status = 200, body = WorkPackageMutationResponse),
        (status = 403, body = openhelm_core::ErrorResponse),
        (status = 404, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn execute_custom_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, action_id)): Path<(i64, i64)>,
    body: Bytes,
) -> ApiResult<Json<WorkPackageMutationResponse>> {
    let req: ExecuteCustomActionRequest = if body.iter().all(|b| b.is_ascii_whitespace()) {
        ExecuteCustomActionRequest::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| ApiError(CoreError::BadRequest(format!("Invalid JSON payload: {e}"))))?
    };

    let outcome = CustomActionRepo::execute_for_wp(
        &state.0.pool,
        auth.org_id,
        id,
        action_id,
        auth.user_id,
        auth.is_admin,
        req.lock_version,
        req.initiate_approval,
    )
    .await?;

    state.broadcast_notifications(&outcome.notifications);

    Ok(Json(WorkPackageMutationResponse {
        work_package: WorkPackageDto::from(outcome.wp),
        pending_approval: outcome.pending_approval.map(ApprovalRequestDetailDto::from),
        approval_locked_initiated: outcome.approval_locked_initiated,
        cascaded_work_packages: outcome
            .cascaded_work_packages
            .into_iter()
            .map(WorkPackageDto::from)
            .collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/work-packages/bulk",
    tag = "work-packages",
    security(("bearer_auth" = [])),
    request_body = BulkWorkPackagesRequest,
    responses(
        (status = 200, body = BulkWorkPackagesResponse),
        (status = 403, body = openhelm_core::ErrorResponse),
        (status = 404, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn bulk_work_packages(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BulkWorkPackagesRequest>,
) -> ApiResult<Json<BulkWorkPackagesResponse>> {
    let action = BulkWorkPackageAction::try_from(req.action.as_str()).map_err(ApiError)?;
    let updates_raw = req.updates.unwrap_or_default();
    if let (Some(tp), Some(up)) = (req.target_project_id, updates_raw.project_id) {
        if tp != up {
            return Err(ApiError(CoreError::validation(
                "target_project_id and updates.project_id cannot differ",
            )));
        }
    }
    let target_project_id = req.target_project_id.or(updates_raw.project_id);

    let updates = UpdateWorkPackage {
        lock_version: None,
        project_id: target_project_id,
        type_id: updates_raw.type_id,
        status_id: updates_raw.status_id,
        initiate_approval: updates_raw.initiate_approval,
        priority_id: updates_raw.priority_id,
        category_id: updates_raw.category_id,
        version_id: updates_raw.version_id,
        assigned_to_id: updates_raw.assigned_to_id,
        responsible_id: updates_raw.responsible_id,
        parent_id: updates_raw.parent_id,
        subject: updates_raw.subject,
        description: updates_raw.description,
        start_date: updates_raw.start_date,
        due_date: updates_raw.due_date,
        duration: updates_raw.duration,
        done_ratio: updates_raw.done_ratio,
        estimated_hours: updates_raw.estimated_hours,
        remaining_hours: updates_raw.remaining_hours,
        schedule_manually: updates_raw.schedule_manually,
        ignore_non_working_days: updates_raw.ignore_non_working_days,
        story_points: updates_raw.story_points,
        sprint_id: None,
        backlog_bucket_id: None,
        position: None,
        custom_data: updates_raw.custom_data,
        comment: updates_raw.comment,
        comment_is_internal: updates_raw.is_internal.unwrap_or(false),
    };

    let outcome = WorkPackageRepo::bulk_execute(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        auth.is_admin,
        BulkExecuteInput {
            action,
            work_package_ids: req.work_package_ids,
            target_project_id,
            updates,
        },
    )
    .await?;

    state.broadcast_notifications(&outcome.notifications);

    let action_str = match outcome.action {
        BulkWorkPackageAction::Edit => "edit",
        BulkWorkPackageAction::Move => "move",
        BulkWorkPackageAction::Delete => "delete",
    };

    Ok(Json(BulkWorkPackagesResponse {
        action: action_str.to_string(),
        updated_count: outcome.updated_count,
        deleted_count: outcome.deleted_count,
        work_package_ids: outcome.work_package_ids,
        work_packages: outcome
            .work_packages
            .into_iter()
            .map(WorkPackageDto::from)
            .collect(),
    }))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_available_custom_actions))
        .routes(routes!(list_custom_actions_for_wp))
        .routes(routes!(execute_custom_action))
        .routes(routes!(bulk_work_packages))
}
