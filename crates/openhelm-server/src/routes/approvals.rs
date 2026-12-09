use crate::error::{ApiError, ApiResult};
use crate::extractors::{authorize_project_by_id, require_module_enabled, AuthUser};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{ApprovalDecisionType, CoreError, EnabledModule, Permission};
use openhelm_db::{
    ApprovalDecisionDetail, ApprovalEngineRepo, ApprovalRequestDetail, PendingApprovalItem,
    ProjectRbacRepo, WorkPackageRepo,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct ApprovalDecisionDto {
    pub id: i64,
    pub request_id: i64,
    pub step_id: i64,
    pub step_order: i32,
    pub approver_type: String,
    pub step_name: Option<String>,
    pub role_id: Option<i64>,
    pub expected_approver_id: Option<i64>,
    pub expected_approver_login: Option<String>,
    pub actual_approver_id: Option<i64>,
    pub actual_approver_login: Option<String>,
    pub delegation_id: Option<i64>,
    pub delegation_note: Option<String>,
    pub decision: String,
    pub reason: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<ApprovalDecisionDetail> for ApprovalDecisionDto {
    fn from(d: ApprovalDecisionDetail) -> Self {
        Self {
            id: d.decision.id,
            request_id: d.decision.request_id,
            step_id: d.decision.step_id,
            step_order: d.decision.step_order,
            approver_type: d.approver_type,
            step_name: d.step_name,
            role_id: d.role_id,
            expected_approver_id: d.decision.expected_approver_id,
            expected_approver_login: d.expected_approver_login,
            actual_approver_id: d.decision.actual_approver_id,
            actual_approver_login: d.actual_approver_login,
            delegation_id: d.decision.delegation_id,
            delegation_note: d.decision.delegation_note,
            decision: d.decision.decision,
            reason: d.decision.reason,
            decided_at: d.decision.decided_at,
            created_at: d.decision.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApprovalRequestDetailDto {
    pub id: i64,
    pub org_id: i64,
    pub work_package_id: i64,
    pub gate_id: i64,
    pub gate_name: String,
    pub require_comment_on_approve: bool,
    pub from_status_id: i64,
    pub target_status_id: i64,
    pub reject_to_status_id: i64,
    pub requested_by_id: i64,
    pub current_step_order: i32,
    pub total_steps: i32,
    pub status: String,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub decisions: Vec<ApprovalDecisionDto>,
}

impl From<ApprovalRequestDetail> for ApprovalRequestDetailDto {
    fn from(a: ApprovalRequestDetail) -> Self {
        Self {
            id: a.request.id,
            org_id: a.request.org_id,
            work_package_id: a.request.work_package_id,
            gate_id: a.request.gate_id,
            gate_name: a.gate_name,
            require_comment_on_approve: a.require_comment_on_approve,
            from_status_id: a.request.from_status_id,
            target_status_id: a.request.target_status_id,
            reject_to_status_id: a.request.reject_to_status_id,
            requested_by_id: a.request.requested_by_id,
            current_step_order: a.request.current_step_order,
            total_steps: a.request.total_steps,
            status: a.request.status,
            resolved_at: a.request.resolved_at,
            created_at: a.request.created_at,
            updated_at: a.request.updated_at,
            decisions: a.decisions.into_iter().map(ApprovalDecisionDto::from).collect(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PendingApprovalItemDto {
    pub request_id: i64,
    pub work_package_id: i64,
    pub work_package_subject: String,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub gate_id: i64,
    pub gate_name: String,
    pub from_status_id: i64,
    pub from_status_name: String,
    pub target_status_id: i64,
    pub target_status_name: String,
    pub current_step_order: i32,
    pub total_steps: i32,
    pub approver_type: String,
    pub expected_approver_id: Option<i64>,
    pub delegated_for_user_id: Option<i64>,
    pub delegated_for_login: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<PendingApprovalItem> for PendingApprovalItemDto {
    fn from(p: PendingApprovalItem) -> Self {
        Self {
            request_id: p.request.id,
            work_package_id: p.request.work_package_id,
            work_package_subject: p.work_package_subject,
            project_id: p.project_id,
            project_identifier: p.project_identifier,
            project_name: p.project_name,
            gate_id: p.request.gate_id,
            gate_name: p.gate_name,
            from_status_id: p.request.from_status_id,
            from_status_name: p.from_status_name,
            target_status_id: p.request.target_status_id,
            target_status_name: p.target_status_name,
            current_step_order: p.current_step_order,
            total_steps: p.request.total_steps,
            approver_type: p.approver_type,
            expected_approver_id: p.expected_approver_id,
            delegated_for_user_id: p.delegated_for_user_id,
            delegated_for_login: p.delegated_for_login,
            created_at: p.request.created_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequestApprovalPayload {
    pub target_status_id: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ApprovePayload {
    #[serde(alias = "comment")]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RejectPayload {
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApprovalActionResponse {
    pub approval: ApprovalRequestDetailDto,
    pub new_wp_status_id: i64,
    pub journal_id: i64,
}

fn parse_accept_language(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[utoipa::path(
    get, path = "/work-packages/{id}/approvals", tag = "approvals", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = Vec<ApprovalRequestDetailDto>))
)]
pub async fn list_wp_approvals(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(wp_id): Path<i64>,
) -> ApiResult<Json<Vec<ApprovalRequestDetailDto>>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, wp_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ViewWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    let list = ApprovalEngineRepo::list_for_wp(&state.0.pool, auth.org_id, wp_id).await?;
    Ok(Json(
        list.into_iter().map(ApprovalRequestDetailDto::from).collect(),
    ))
}

#[utoipa::path(
    post, path = "/work-packages/{id}/approvals/request", tag = "approvals", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = RequestApprovalPayload,
    responses((status = 201, body = ApprovalActionResponse), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn request_wp_approval(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(wp_id): Path<i64>,
    Json(req): Json<RequestApprovalPayload>,
) -> ApiResult<(StatusCode, Json<ApprovalActionResponse>)> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, wp_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::EditWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    let role_ids = ProjectRbacRepo::effective_role_ids_with_public_fallback(
        &state.0.pool,
        auth.org_id,
        project.id,
        project.public,
        auth.user_id,
    )
    .await?;

    let (detail, journal_id, notifs) = ApprovalEngineRepo::request_approval(
        &state.0.pool,
        auth.org_id,
        wp_id,
        auth.user_id,
        auth.is_admin,
        req.target_status_id,
        &role_ids,
    )
    .await?;

    state.broadcast_notifications(&notifs);
    Ok((
        StatusCode::CREATED,
        Json(ApprovalActionResponse {
            new_wp_status_id: wp.status_id,
            journal_id,
            approval: ApprovalRequestDetailDto::from(detail),
        }),
    ))
}

#[utoipa::path(
    post, path = "/work-packages/{id}/approvals/approve", tag = "approvals", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = ApprovePayload,
    responses((status = 200, body = ApprovalActionResponse), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn approve_wp(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Path(wp_id): Path<i64>,
    body: Option<Json<ApprovePayload>>,
) -> ApiResult<Json<ApprovalActionResponse>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, wp_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ViewWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let reason = body.and_then(|Json(p)| p.reason);
    let locale = parse_accept_language(&headers);

    let res = ApprovalEngineRepo::decide(
        &state.0.pool,
        auth.org_id,
        wp_id,
        auth.user_id,
        ApprovalDecisionType::Approve,
        reason.as_deref(),
        locale,
    )
    .await?;

    state.broadcast_notifications(&res.notifications);
    Ok(Json(ApprovalActionResponse {
        approval: ApprovalRequestDetailDto::from(res.request),
        new_wp_status_id: res.new_wp_status_id,
        journal_id: res.journal_id,
    }))
}

#[utoipa::path(
    post, path = "/work-packages/{id}/approvals/reject", tag = "approvals", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = RejectPayload,
    responses((status = 200, body = ApprovalActionResponse), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn reject_wp(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Path(wp_id): Path<i64>,
    Json(req): Json<RejectPayload>,
) -> ApiResult<Json<ApprovalActionResponse>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, wp_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ViewWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let locale = parse_accept_language(&headers);
    let res = ApprovalEngineRepo::decide(
        &state.0.pool,
        auth.org_id,
        wp_id,
        auth.user_id,
        ApprovalDecisionType::Reject,
        Some(&req.reason),
        locale,
    )
    .await?;

    state.broadcast_notifications(&res.notifications);
    Ok(Json(ApprovalActionResponse {
        approval: ApprovalRequestDetailDto::from(res.request),
        new_wp_status_id: res.new_wp_status_id,
        journal_id: res.journal_id,
    }))
}

#[utoipa::path(
    get, path = "/approvals/pending", tag = "approvals", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<PendingApprovalItemDto>))
)]
pub async fn list_pending_approvals(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<PendingApprovalItemDto>>> {
    let rows =
        ApprovalEngineRepo::list_pending_for_user(&state.0.pool, auth.org_id, auth.user_id).await?;
    let mut project_allowed: HashMap<i64, bool> = HashMap::new();
    let mut visible = Vec::with_capacity(rows.len());
    for item in rows {
        let allowed = if let Some(&cached) = project_allowed.get(&item.project_id) {
            cached
        } else {
            let ok = match authorize_project_by_id(
                &state.0.pool,
                &auth,
                item.project_id,
                Permission::ViewWorkPackages,
            )
            .await
            {
                Ok((project, _)) => {
                    require_module_enabled(&project, EnabledModule::WorkPackageTracking).is_ok()
                }
                Err(_) => false,
            };
            project_allowed.insert(item.project_id, ok);
            ok
        };
        if allowed {
            visible.push(PendingApprovalItemDto::from(item));
        }
    }
    Ok(Json(visible))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_wp_approvals))
        .routes(routes!(request_wp_approval))
        .routes(routes!(approve_wp))
        .routes(routes!(reject_wp))
        .routes(routes!(list_pending_approvals))
}
