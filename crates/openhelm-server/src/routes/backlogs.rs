use crate::error::{ApiError, ApiResult};
use crate::extractors::{authorize_project_by_id, require_module_enabled, AuthUser};
use crate::routes::work_packages::WorkPackageDto;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{BurndownPoint, BurndownStep, BurndownUnit, CoreError, EnabledModule, NonWorkingInterval, Permission};
use openhelm_db::{
    BacklogBucketRow, BacklogRepo, CompleteSprintInput, CreateSprint, MoveBacklogItemInput,
    SprintRepo, SprintSummaryRow, UnfinishedSprintAction, UpdateSprint,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct SprintDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub goal: Option<String>,
    pub status: String,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub sharing: String,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub total_points: i64,
    pub completed_points: i64,
    pub work_package_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<SprintSummaryRow> for SprintDto {
    fn from(s: SprintSummaryRow) -> Self {
        Self {
            id: s.id,
            org_id: s.org_id,
            project_id: s.project_id,
            name: s.name,
            goal: s.goal,
            status: s.status,
            start_date: s.start_date,
            finish_date: s.finish_date,
            sharing: s.sharing,
            started_at: s.started_at,
            completed_at: s.completed_at,
            total_points: s.total_points,
            completed_points: s.completed_points,
            work_package_count: s.work_package_count,
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BacklogBucketDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<BacklogBucketRow> for BacklogBucketDto {
    fn from(b: BacklogBucketRow) -> Self {
        Self {
            id: b.id,
            org_id: b.org_id,
            project_id: b.project_id,
            name: b.name,
            position: b.position,
            created_at: b.created_at,
            updated_at: b.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BacklogOverviewResponse {
    pub sprints: Vec<SprintDto>,
    pub buckets: Vec<BacklogBucketDto>,
    pub backlog_items: Vec<WorkPackageDto>,
    pub sprint_items: HashMap<String, Vec<WorkPackageDto>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateSprintRequest {
    pub name: String,
    pub goal: Option<String>,
    pub start_date: Option<NaiveDate>,
    #[serde(alias = "end_date")]
    pub finish_date: Option<NaiveDate>,
    pub sharing: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateSprintRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub goal: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub start_date: Option<Option<NaiveDate>>,
    #[serde(
        default,
        alias = "end_date",
        deserialize_with = "crate::routes::deserialize_double_option"
    )]
    pub finish_date: Option<Option<NaiveDate>>,
    pub sharing: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StartSprintRequest {
    pub start_date: Option<NaiveDate>,
    #[serde(alias = "end_date")]
    pub finish_date: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CompleteSprintRequest {
    pub unfinished_action: Option<String>,
    pub move_incomplete_to_sprint_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct BurndownQuery {
    pub unit: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SprintBurndownDto {
    pub sprint_id: i64,
    pub sprint_name: String,
    pub status: String,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub unit: BurndownUnit,
    pub step: BurndownStep,
    pub charted_from: DateTime<Utc>,
    pub charted_until: DateTime<Utc>,
    pub measured_until: DateTime<Utc>,
    pub planned_finish: DateTime<Utc>,
    pub initial_value: f64,
    pub remaining_value: f64,
    pub completed_value: f64,
    pub remaining: Vec<BurndownPoint>,
    pub guideline: Vec<BurndownPoint>,
    pub projection: Vec<BurndownPoint>,
    pub non_working_intervals: Vec<NonWorkingInterval>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateBacklogItemRequest {
    pub work_package_id: i64,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: Option<i32>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub story_points: Option<Option<i32>>,
    pub lock_version: Option<i32>,
    pub ordered_ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateBacklogBucketRequest {
    pub name: String,
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateBacklogBucketRequest {
    pub name: Option<String>,
    pub position: Option<i32>,
}

#[utoipa::path(
    get, path = "/{id}/sprints", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = [SprintDto]))
)]
pub async fn list_sprints(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<SprintDto>>> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ViewWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let rows = SprintRepo::list_for_project(&state.0.pool, auth.org_id, project_id).await?;
    Ok(Json(rows.into_iter().map(SprintDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/sprints", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateSprintRequest,
    responses((status = 201, body = SprintDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_sprint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<CreateSprintRequest>,
) -> ApiResult<(StatusCode, Json<SprintDto>)> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let created = SprintRepo::create(
        &state.0.pool,
        auth.org_id,
        project_id,
        CreateSprint {
            name: req.name,
            goal: req.goal,
            start_date: req.start_date,
            finish_date: req.finish_date,
            sharing: req.sharing,
        },
    )
    .await?;

    Ok((StatusCode::CREATED, Json(SprintDto::from(created))))
}

#[utoipa::path(
    get, path = "/{id}", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Sprint ID")),
    responses((status = 200, body = SprintDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn get_sprint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(sprint_id): Path<i64>,
) -> ApiResult<Json<SprintDto>> {
    let row = SprintRepo::get_summary_by_id(&state.0.pool, auth.org_id, sprint_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Sprint" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewWorkPackages)
            .await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;
    Ok(Json(SprintDto::from(row)))
}

#[utoipa::path(
    patch, path = "/{id}", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Sprint ID")),
    request_body = UpdateSprintRequest,
    responses((status = 200, body = SprintDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn update_sprint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(sprint_id): Path<i64>,
    Json(req): Json<UpdateSprintRequest>,
) -> ApiResult<Json<SprintDto>> {
    let row = SprintRepo::get_row_by_id(&state.0.pool, auth.org_id, sprint_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Sprint" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let updated = SprintRepo::update(
        &state.0.pool,
        auth.org_id,
        sprint_id,
        UpdateSprint {
            name: req.name,
            goal: req.goal,
            start_date: req.start_date,
            finish_date: req.finish_date,
            sharing: req.sharing,
        },
    )
    .await?;

    Ok(Json(SprintDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id}", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Sprint ID")),
    responses((status = 204))
)]
pub async fn delete_sprint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(sprint_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = SprintRepo::get_row_by_id(&state.0.pool, auth.org_id, sprint_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Sprint" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    SprintRepo::delete(&state.0.pool, auth.org_id, sprint_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/{id}/start", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Sprint ID")),
    request_body = Option<StartSprintRequest>,
    responses((status = 200, body = SprintDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn start_sprint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(sprint_id): Path<i64>,
    body: Option<Json<StartSprintRequest>>,
) -> ApiResult<Json<SprintDto>> {
    let row = SprintRepo::get_row_by_id(&state.0.pool, auth.org_id, sprint_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Sprint" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let (start_date, finish_date) = match body {
        Some(Json(req)) => (req.start_date, req.finish_date),
        None => (None, None),
    };
    let started = SprintRepo::start(&state.0.pool, auth.org_id, sprint_id, start_date, finish_date).await?;
    Ok(Json(SprintDto::from(started)))
}

#[utoipa::path(
    post, path = "/{id}/complete", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Sprint ID")),
    request_body = Option<CompleteSprintRequest>,
    responses((status = 200, body = SprintDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn complete_sprint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(sprint_id): Path<i64>,
    body: Option<Json<CompleteSprintRequest>>,
) -> ApiResult<Json<SprintDto>> {
    let row = SprintRepo::get_row_by_id(&state.0.pool, auth.org_id, sprint_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Sprint" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let req = body.map(|Json(r)| r);
    let action = if let Some(ref r) = req {
        if let Some(target_sid) = r.move_incomplete_to_sprint_id {
            UnfinishedSprintAction::MoveToSprint(target_sid)
        } else {
            match r.unfinished_action.as_deref().map(str::trim) {
                Some("move_to_bottom_of_backlog") => UnfinishedSprintAction::MoveToBottomOfBacklog,
                Some("leave") => UnfinishedSprintAction::Leave,
                Some("move_to_top_of_backlog") | None | Some("") => {
                    UnfinishedSprintAction::MoveToTopOfBacklog
                }
                Some(other) => {
                    return Err(ApiError(CoreError::validation(format!(
                        "Invalid unfinished_action: {other}"
                    ))))
                }
            }
        }
    } else {
        UnfinishedSprintAction::MoveToTopOfBacklog
    };

    let completed = SprintRepo::complete(
        &state.0.pool,
        auth.org_id,
        sprint_id,
        auth.user_id,
        CompleteSprintInput {
            unfinished_action: action,
        },
    )
    .await?;

    Ok(Json(SprintDto::from(completed)))
}

#[utoipa::path(
    get, path = "/{id}/burndown", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Sprint ID")),
    responses((status = 200, body = SprintBurndownDto))
)]
pub async fn get_sprint_burndown(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(sprint_id): Path<i64>,
    Query(q): Query<BurndownQuery>,
) -> ApiResult<Json<SprintBurndownDto>> {
    let row = SprintRepo::get_row_by_id(&state.0.pool, auth.org_id, sprint_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Sprint" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewWorkPackages)
            .await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let unit_opt = BurndownUnit::from_opt(q.unit.as_deref());
    let (sprint, data) =
        SprintRepo::compute_burndown(&state.0.pool, auth.org_id, sprint_id, unit_opt).await?;

    Ok(Json(SprintBurndownDto {
        sprint_id: sprint.id,
        sprint_name: sprint.name,
        status: sprint.status,
        start_date: sprint.start_date,
        finish_date: sprint.finish_date,
        unit: data.unit,
        step: data.step,
        charted_from: data.charted_from,
        charted_until: data.charted_until,
        measured_until: data.measured_until,
        planned_finish: data.planned_finish,
        initial_value: data.initial_value,
        remaining_value: data.remaining_value,
        completed_value: data.completed_value,
        remaining: data.remaining,
        guideline: data.guideline,
        projection: data.projection,
        non_working_intervals: data.non_working_intervals,
    }))
}

#[utoipa::path(
    get, path = "/{id}/backlog", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = BacklogOverviewResponse))
)]
pub async fn get_backlog(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<BacklogOverviewResponse>> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ViewWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let ov = BacklogRepo::get_project_backlog(&state.0.pool, auth.org_id, project_id).await?;
    let sprint_items = ov
        .sprint_items
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.into_iter().map(WorkPackageDto::from).collect()))
        .collect();

    Ok(Json(BacklogOverviewResponse {
        sprints: ov.sprints.into_iter().map(SprintDto::from).collect(),
        buckets: ov.buckets.into_iter().map(BacklogBucketDto::from).collect(),
        backlog_items: ov.backlog_items.into_iter().map(WorkPackageDto::from).collect(),
        sprint_items,
    }))
}

async fn update_backlog_internal(
    state: &AppState,
    auth: &AuthUser,
    project_id: i64,
    req: UpdateBacklogItemRequest,
) -> ApiResult<Json<WorkPackageDto>> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, auth, project_id, Permission::EditWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let updated = BacklogRepo::reorder_and_assign(
        &state.0.pool,
        auth.org_id,
        project_id,
        auth.user_id,
        MoveBacklogItemInput {
            work_package_id: req.work_package_id,
            sprint_id: req.sprint_id,
            backlog_bucket_id: req.backlog_bucket_id,
            position: req.position,
            story_points: req.story_points,
            lock_version: req.lock_version,
            ordered_ids: req.ordered_ids,
        },
    )
    .await?;

    Ok(Json(WorkPackageDto::from(updated)))
}

#[utoipa::path(
    put, path = "/{id}/backlog", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = UpdateBacklogItemRequest,
    responses((status = 200, body = WorkPackageDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn put_backlog(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<UpdateBacklogItemRequest>,
) -> ApiResult<Json<WorkPackageDto>> {
    update_backlog_internal(&state, &auth, project_id, req).await
}

#[utoipa::path(
    patch, path = "/{id}/backlog", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = UpdateBacklogItemRequest,
    responses((status = 200, body = WorkPackageDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn patch_backlog(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<UpdateBacklogItemRequest>,
) -> ApiResult<Json<WorkPackageDto>> {
    update_backlog_internal(&state, &auth, project_id, req).await
}

#[utoipa::path(
    post, path = "/{id}/backlog/move", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = UpdateBacklogItemRequest,
    responses((status = 200, body = WorkPackageDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn move_backlog_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<UpdateBacklogItemRequest>,
) -> ApiResult<Json<WorkPackageDto>> {
    update_backlog_internal(&state, &auth, project_id, req).await
}

#[utoipa::path(
    post, path = "/{id}/backlog/buckets", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateBacklogBucketRequest,
    responses((status = 201, body = BacklogBucketDto))
)]
pub async fn create_backlog_bucket(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<CreateBacklogBucketRequest>,
) -> ApiResult<(StatusCode, Json<BacklogBucketDto>)> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let created =
        BacklogRepo::create_bucket(&state.0.pool, auth.org_id, project_id, &req.name, req.position)
            .await?;
    Ok((StatusCode::CREATED, Json(BacklogBucketDto::from(created))))
}

#[utoipa::path(
    patch, path = "/{id}/backlog/buckets/{bucket_id}", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID"), ("bucket_id" = i64, Path, description = "Bucket ID")),
    request_body = UpdateBacklogBucketRequest,
    responses((status = 200, body = BacklogBucketDto))
)]
pub async fn update_backlog_bucket(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, bucket_id)): Path<(i64, i64)>,
    Json(req): Json<UpdateBacklogBucketRequest>,
) -> ApiResult<Json<BacklogBucketDto>> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    let updated = BacklogRepo::update_bucket(
        &state.0.pool,
        auth.org_id,
        project_id,
        bucket_id,
        req.name.as_deref(),
        req.position,
    )
    .await?;
    Ok(Json(BacklogBucketDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id}/backlog/buckets/{bucket_id}", tag = "backlogs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID"), ("bucket_id" = i64, Path, description = "Bucket ID")),
    responses((status = 204))
)]
pub async fn delete_backlog_bucket(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, bucket_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ManageSprints).await?;
    require_module_enabled(&project, EnabledModule::Backlogs)?;

    BacklogRepo::delete_bucket(&state.0.pool, auth.org_id, project_id, bucket_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn sprints_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_sprint, update_sprint, delete_sprint))
        .routes(routes!(start_sprint))
        .routes(routes!(complete_sprint))
        .routes(routes!(get_sprint_burndown))
}

pub fn project_scoped_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_sprints, create_sprint))
        .routes(routes!(get_backlog, put_backlog, patch_backlog))
        .routes(routes!(move_backlog_item))
        .routes(routes!(create_backlog_bucket))
        .routes(routes!(update_backlog_bucket, delete_backlog_bucket))
}
