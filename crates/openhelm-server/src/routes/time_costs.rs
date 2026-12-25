use crate::error::{ApiError, ApiResult};
use crate::extractors::{
    authorize_loaded_project, authorize_project, authorize_project_by_id, require_module_enabled,
    AdminUser, AuthUser,
};
use crate::routes::deserialize_double_option;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{CoreError, EnabledModule, Permission, PermissionSet};
use openhelm_db::{
    ActivityRepo, CostEntryDetailRow, CostEntryFilter, CostEntryRepo, CostRateRow, CostTypeRepo,
    CostTypeRow, CreateActivity, CreateCostEntry, CreateCostType, CreateTimeEntry,
    HourlyRateRepo, HourlyRateRow, PageParams, ProjectActivityRow, ProjectActivitySetting,
    ProjectListFilter, ProjectRbacRepo, ProjectRepo, TimeCostReportQuery, TimeCostReportRepo,
    TimeCostReportResult, TimeEntryActivityRow, TimeEntryDetailRow, TimeEntryFilter,
    TimeEntryRepo, UpdateActivity, UpdateCostEntry, UpdateCostType, UpdateHourlyRate,
    UpdateTimeEntry, UpsertCostRate, UpsertHourlyRate, WorkPackageRepo,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

// =========================================================================
// DTOs
// =========================================================================

#[derive(Debug, Serialize, ToSchema)]
pub struct TimeEntryActivityDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: Option<i64>,
    pub name: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
    pub is_project_override: bool,
}

impl From<TimeEntryActivityRow> for TimeEntryActivityDto {
    fn from(r: TimeEntryActivityRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            project_id: r.project_id,
            name: r.name,
            position: r.position,
            is_default: r.is_default,
            active: r.active,
            is_project_override: r.project_id.is_some(),
        }
    }
}

impl From<ProjectActivityRow> for TimeEntryActivityDto {
    fn from(r: ProjectActivityRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            project_id: r.project_id,
            name: r.name,
            position: r.position,
            is_default: r.is_default,
            active: r.active,
            is_project_override: r.is_project_override,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TimeEntryDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub work_package_id: Option<i64>,
    pub work_package_subject: Option<String>,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub logged_by_id: i64,
    pub activity_id: i64,
    pub activity_name: String,
    pub hours: f64,
    pub comments: Option<String>,
    pub spent_on: NaiveDate,
    pub start_time: Option<DateTime<Utc>>,
    pub end_time: Option<DateTime<Utc>>,
    pub ongoing: bool,
    pub overridden_costs: Option<f64>,
    pub effective_hourly_rate: Option<f64>,
    pub computed_cost: Option<f64>,
    pub currency: Option<String>,
    pub custom_data: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn time_entry_to_dto(r: TimeEntryDetailRow, can_view_rates: bool) -> TimeEntryDto {
    TimeEntryDto {
        id: r.id,
        org_id: r.org_id,
        project_id: r.project_id,
        project_identifier: r.project_identifier,
        project_name: r.project_name,
        work_package_id: r.work_package_id,
        work_package_subject: r.work_package_subject,
        user_id: r.user_id,
        user_login: r.user_login,
        user_name: r.user_name,
        logged_by_id: r.logged_by_id,
        activity_id: r.activity_id,
        activity_name: r.activity_name,
        hours: r.hours,
        comments: r.comments,
        spent_on: r.spent_on,
        start_time: r.start_time,
        end_time: r.end_time,
        ongoing: r.ongoing,
        overridden_costs: if can_view_rates {
            r.overridden_costs
        } else {
            None
        },
        effective_hourly_rate: if can_view_rates {
            r.effective_hourly_rate
        } else {
            None
        },
        computed_cost: if can_view_rates {
            r.computed_cost
        } else {
            None
        },
        currency: if can_view_rates { r.currency } else { None },
        custom_data: r.custom_data,
        created_at: r.created_at,
        updated_at: r.updated_at,
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedTimeEntriesDto {
    pub items: Vec<TimeEntryDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CostRateDto {
    pub id: i64,
    pub cost_type_id: i64,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<CostRateRow> for CostRateDto {
    fn from(r: CostRateRow) -> Self {
        Self {
            id: r.id,
            cost_type_id: r.cost_type_id,
            valid_from: r.valid_from,
            rate: r.rate,
            currency: r.currency,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CostTypeDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub unit: String,
    pub unit_plural: String,
    pub is_default: bool,
    pub deleted_at: Option<DateTime<Utc>>,
    pub current_rate: Option<f64>,
    pub currency: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn cost_type_to_dto(r: CostTypeRow, can_view_rates: bool) -> CostTypeDto {
    CostTypeDto {
        id: r.id,
        org_id: r.org_id,
        name: r.name,
        unit: r.unit,
        unit_plural: r.unit_plural,
        is_default: r.is_default,
        deleted_at: r.deleted_at,
        current_rate: if can_view_rates { r.current_rate } else { None },
        currency: if can_view_rates { r.currency } else { None },
        created_at: r.created_at,
        updated_at: r.updated_at,
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CostEntryDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub work_package_id: Option<i64>,
    pub work_package_subject: Option<String>,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub logged_by_id: i64,
    pub cost_type_id: i64,
    pub cost_type_name: String,
    pub cost_unit: String,
    pub cost_unit_plural: String,
    pub units: f64,
    pub spent_on: NaiveDate,
    pub comments: Option<String>,
    pub overridden_costs: Option<f64>,
    pub effective_unit_rate: Option<f64>,
    pub computed_cost: Option<f64>,
    pub currency: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn cost_entry_to_dto(r: CostEntryDetailRow, can_view_rates: bool) -> CostEntryDto {
    CostEntryDto {
        id: r.id,
        org_id: r.org_id,
        project_id: r.project_id,
        project_identifier: r.project_identifier,
        project_name: r.project_name,
        work_package_id: r.work_package_id,
        work_package_subject: r.work_package_subject,
        user_id: r.user_id,
        user_login: r.user_login,
        user_name: r.user_name,
        logged_by_id: r.logged_by_id,
        cost_type_id: r.cost_type_id,
        cost_type_name: r.cost_type_name,
        cost_unit: r.cost_unit,
        cost_unit_plural: r.cost_unit_plural,
        units: r.units,
        spent_on: r.spent_on,
        comments: r.comments,
        overridden_costs: if can_view_rates {
            r.overridden_costs
        } else {
            None
        },
        effective_unit_rate: if can_view_rates {
            r.effective_unit_rate
        } else {
            None
        },
        computed_cost: if can_view_rates {
            r.computed_cost
        } else {
            None
        },
        currency: if can_view_rates { r.currency } else { None },
        created_at: r.created_at,
        updated_at: r.updated_at,
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedCostEntriesDto {
    pub items: Vec<CostEntryDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HourlyRateDto {
    pub id: i64,
    pub org_id: i64,
    pub user_id: Option<i64>,
    pub user_login: Option<String>,
    pub user_name: Option<String>,
    pub project_id: Option<i64>,
    pub project_identifier: Option<String>,
    pub project_name: Option<String>,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
    pub rate_scope: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<HourlyRateRow> for HourlyRateDto {
    fn from(r: HourlyRateRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            user_id: r.user_id,
            user_login: r.user_login,
            user_name: r.user_name,
            project_id: r.project_id,
            project_identifier: r.project_identifier,
            project_name: r.project_name,
            valid_from: r.valid_from,
            rate: r.rate,
            currency: r.currency,
            rate_scope: r.rate_scope,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

// =========================================================================
// Request payloads & Query structs
// =========================================================================

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateActivityRequest {
    pub name: String,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub active: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateActivityRequest {
    pub name: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub active: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProjectActivityItemRequest {
    pub activity_id: i64,
    pub active: bool,
    pub is_default: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProjectActivitiesRequest {
    pub activity_ids: Option<Vec<i64>>,
    pub activities: Option<Vec<ProjectActivityItemRequest>>,
}

#[derive(Debug, Deserialize)]
pub struct ListTimeEntriesQuery {
    pub project_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub user_id: Option<i64>,
    pub activity_id: Option<i64>,
    #[serde(alias = "date_from")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "date_to")]
    pub to: Option<NaiveDate>,
    pub ongoing: Option<bool>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTimeEntryRequest {
    pub project_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub user_id: Option<i64>,
    pub activity_id: i64,
    pub hours: Option<f64>,
    pub comments: Option<String>,
    pub spent_on: Option<NaiveDate>,
    pub ongoing: Option<bool>,
    pub start_time: Option<DateTime<Utc>>,
    pub overridden_costs: Option<f64>,
    pub custom_data: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateTimeEntryRequest {
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub work_package_id: Option<Option<i64>>,
    pub activity_id: Option<i64>,
    pub hours: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub comments: Option<Option<String>>,
    pub spent_on: Option<NaiveDate>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub overridden_costs: Option<Option<f64>>,
    pub custom_data: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StopTimerRequest {
    pub hours: Option<f64>,
    pub comments: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCostTypeRequest {
    pub name: String,
    pub unit: String,
    pub unit_plural: String,
    pub is_default: Option<bool>,
    pub rate: Option<f64>,
    pub valid_from: Option<NaiveDate>,
    pub currency: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCostTypeRequest {
    pub name: Option<String>,
    pub unit: Option<String>,
    pub unit_plural: Option<String>,
    pub is_default: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpsertCostRateRequest {
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListCostEntriesQuery {
    pub project_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub user_id: Option<i64>,
    pub cost_type_id: Option<i64>,
    #[serde(alias = "date_from")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "date_to")]
    pub to: Option<NaiveDate>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCostEntryRequest {
    pub project_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub user_id: Option<i64>,
    pub cost_type_id: i64,
    pub units: f64,
    pub spent_on: Option<NaiveDate>,
    pub comments: Option<String>,
    pub overridden_costs: Option<f64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCostEntryRequest {
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub work_package_id: Option<Option<i64>>,
    pub cost_type_id: Option<i64>,
    pub units: Option<f64>,
    pub spent_on: Option<NaiveDate>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub comments: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub overridden_costs: Option<Option<f64>>,
}

#[derive(Debug, Deserialize)]
pub struct ListHourlyRatesQuery {
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub global_only: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateHourlyRateRequest {
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateHourlyRateRequest {
    pub valid_from: Option<NaiveDate>,
    pub rate: Option<f64>,
    pub currency: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TimeCostReportQueryParams {
    pub project_id: Option<i64>,
    pub include_subprojects: Option<bool>,
    pub user_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub activity_id: Option<i64>,
    pub cost_type_id: Option<i64>,
    #[serde(alias = "date_from")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "date_to")]
    pub to: Option<NaiveDate>,
    pub group_by: Option<String>,
    pub entry_type: Option<String>,
}

// =========================================================================
// Permission Helpers
// =========================================================================

pub(crate) async fn load_project_perms_map(
    state: &AppState,
    auth: &AuthUser,
) -> ApiResult<Vec<(openhelm_db::ProjectRow, PermissionSet)>> {
    let projects = ProjectRepo::list(
        &state.0.pool,
        auth.org_id,
        Some(auth.user_id),
        auth.is_admin,
        ProjectListFilter::default(),
    )
    .await?;
    let mut result = Vec::new();
    for p in projects {
        if !p
            .enabled_modules
            .iter()
            .any(|m| m == EnabledModule::TimeAndCosts.as_str())
        {
            continue;
        }
        let perms = if auth.is_admin {
            PermissionSet::from_iter(Permission::all().iter().copied())
        } else {
            ProjectRbacRepo::effective_permissions(
                &state.0.pool,
                auth.org_id,
                p.id,
                p.public,
                auth.user_id,
            )
            .await?
        };
        result.push((p, perms));
    }
    Ok(result)
}

fn can_view_hourly_rate(
    auth: &AuthUser,
    perms: &PermissionSet,
    entry_user_id: i64,
) -> bool {
    auth.is_admin
        || perms.contains(Permission::ViewHourlyRates)
        || (perms.contains(Permission::ViewOwnHourlyRates) && entry_user_id == auth.user_id)
}

fn can_view_cost_rate(auth: &AuthUser, perms: &PermissionSet) -> bool {
    auth.is_admin || perms.contains(Permission::ViewCostRates)
}

// =========================================================================
// Activity Handlers
// =========================================================================

#[utoipa::path(
    get, path = "/activities", tag = "time-costs", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<TimeEntryActivityDto>))
)]
pub async fn list_org_activities(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<TimeEntryActivityDto>>> {
    let rows = ActivityRepo::list_for_org(&state.0.pool, auth.org_id, true).await?;
    Ok(Json(
        rows.into_iter().map(TimeEntryActivityDto::from).collect(),
    ))
}

#[utoipa::path(
    get, path = "/activities", tag = "admin", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<TimeEntryActivityDto>))
)]
pub async fn admin_list_activities(
    State(state): State<AppState>,
    admin: AdminUser,
) -> ApiResult<Json<Vec<TimeEntryActivityDto>>> {
    let rows = ActivityRepo::list_for_org(&state.0.pool, admin.0.org_id, false).await?;
    Ok(Json(
        rows.into_iter().map(TimeEntryActivityDto::from).collect(),
    ))
}

#[utoipa::path(
    post, path = "/activities", tag = "admin", security(("bearer_auth" = [])),
    request_body = CreateActivityRequest,
    responses((status = 201, body = TimeEntryActivityDto))
)]
pub async fn admin_create_activity(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(req): Json<CreateActivityRequest>,
) -> ApiResult<(StatusCode, Json<TimeEntryActivityDto>)> {
    let row = ActivityRepo::create_activity(
        &state.0.pool,
        admin.0.org_id,
        CreateActivity {
            project_id: None,
            name: req.name,
            position: req.position.unwrap_or(10),
            is_default: req.is_default.unwrap_or(false),
            active: req.active.unwrap_or(true),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(TimeEntryActivityDto::from(row))))
}

#[utoipa::path(
    patch, path = "/activities/{id}", tag = "admin", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Activity ID")),
    request_body = UpdateActivityRequest,
    responses((status = 200, body = TimeEntryActivityDto))
)]
pub async fn admin_update_activity(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateActivityRequest>,
) -> ApiResult<Json<TimeEntryActivityDto>> {
    let row = ActivityRepo::update_activity(
        &state.0.pool,
        admin.0.org_id,
        id,
        UpdateActivity {
            name: req.name,
            position: req.position,
            is_default: req.is_default,
            active: req.active,
        },
    )
    .await?;
    Ok(Json(TimeEntryActivityDto::from(row)))
}

#[utoipa::path(
    delete, path = "/activities/{id}", tag = "admin", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Activity ID")),
    responses((status = 204))
)]
pub async fn admin_delete_activity(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    ActivityRepo::delete_activity(&state.0.pool, admin.0.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/activities", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Project ID or identifier")),
    responses((status = 200, body = Vec<TimeEntryActivityDto>))
)]
pub async fn list_project_activities(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<TimeEntryActivityDto>>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewProject).await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;
    let rows =
        ActivityRepo::list_effective_for_project(&state.0.pool, auth.org_id, project.id).await?;
    Ok(Json(
        rows.into_iter().map(TimeEntryActivityDto::from).collect(),
    ))
}

fn require_manage_activities(auth: &AuthUser, perms: &PermissionSet) -> ApiResult<()> {
    if auth.is_admin
        || perms.contains(Permission::ManageProjectActivities)
        || perms.contains(Permission::EditProject)
    {
        Ok(())
    } else {
        Err(ApiError(CoreError::Forbidden(
            "Missing required permission: manage_project_activities".into(),
        )))
    }
}

#[utoipa::path(
    put, path = "/{id}/activities", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Project ID or identifier")),
    request_body = UpdateProjectActivitiesRequest,
    responses((status = 200, body = Vec<TimeEntryActivityDto>))
)]
pub async fn update_project_activities(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateProjectActivitiesRequest>,
) -> ApiResult<Json<Vec<TimeEntryActivityDto>>> {
    let (project, perms) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewProject).await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;
    require_manage_activities(&auth, &perms)?;

    let settings: Vec<ProjectActivitySetting> = if let Some(items) = req.activities {
        items
            .into_iter()
            .map(|i| ProjectActivitySetting {
                activity_id: i.activity_id,
                active: i.active,
                is_default: i.is_default,
            })
            .collect()
    } else if let Some(active_ids) = req.activity_ids {
        let active_set: HashSet<i64> = active_ids.into_iter().collect();
        let all =
            ActivityRepo::list_effective_for_project(&state.0.pool, auth.org_id, project.id)
                .await?;
        all.into_iter()
            .map(|a| ProjectActivitySetting {
                activity_id: a.id,
                active: active_set.contains(&a.id),
                is_default: None,
            })
            .collect()
    } else {
        return Err(ApiError(CoreError::validation(
            "Either 'activities' or 'activity_ids' is required",
        )));
    };

    let rows =
        ActivityRepo::upsert_project_activities(&state.0.pool, auth.org_id, project.id, &settings)
            .await?;
    Ok(Json(
        rows.into_iter().map(TimeEntryActivityDto::from).collect(),
    ))
}

#[utoipa::path(
    post, path = "/{id}/activities", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = String, Path, description = "Project ID or identifier")),
    request_body = CreateActivityRequest,
    responses((status = 201, body = TimeEntryActivityDto))
)]
pub async fn create_project_activity(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CreateActivityRequest>,
) -> ApiResult<(StatusCode, Json<TimeEntryActivityDto>)> {
    let (project, perms) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewProject).await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;
    require_manage_activities(&auth, &perms)?;

    let row = ActivityRepo::create_activity(
        &state.0.pool,
        auth.org_id,
        CreateActivity {
            project_id: Some(project.id),
            name: req.name,
            position: req.position.unwrap_or(50),
            is_default: req.is_default.unwrap_or(false),
            active: req.active.unwrap_or(true),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(TimeEntryActivityDto::from(row))))
}

#[utoipa::path(
    patch, path = "/{id}/activities/{activity_id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(
        ("id" = String, Path, description = "Project ID or identifier"),
        ("activity_id" = i64, Path, description = "Activity ID")
    ),
    request_body = UpdateActivityRequest,
    responses((status = 200, body = Vec<TimeEntryActivityDto>))
)]
pub async fn patch_project_activity(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, activity_id)): Path<(String, i64)>,
    Json(req): Json<UpdateActivityRequest>,
) -> ApiResult<Json<Vec<TimeEntryActivityDto>>> {
    let (project, perms) =
        authorize_project(&state.0.pool, &auth, &id, Permission::ViewProject).await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;
    require_manage_activities(&auth, &perms)?;

    let current_list =
        ActivityRepo::list_effective_for_project(&state.0.pool, auth.org_id, project.id).await?;
    let target = current_list
        .into_iter()
        .find(|a| a.id == activity_id)
        .ok_or(ApiError(CoreError::NotFound {
            entity: "TimeEntryActivity",
        }))?;

    if target.project_id == Some(project.id) && (req.name.is_some() || req.position.is_some()) {
        ActivityRepo::update_activity(
            &state.0.pool,
            auth.org_id,
            activity_id,
            UpdateActivity {
                name: req.name,
                position: req.position,
                is_default: req.is_default,
                active: req.active,
            },
        )
        .await?;
    }

    let rows = ActivityRepo::upsert_project_activities(
        &state.0.pool,
        auth.org_id,
        project.id,
        &[ProjectActivitySetting {
            activity_id,
            active: req.active.unwrap_or(target.active),
            is_default: req.is_default,
        }],
    )
    .await?;
    Ok(Json(
        rows.into_iter().map(TimeEntryActivityDto::from).collect(),
    ))
}

// =========================================================================
// Time Entry Handlers
// =========================================================================

#[utoipa::path(
    get, path = "/time-entries", tag = "time-costs", security(("bearer_auth" = [])),
    responses((status = 200, body = PagedTimeEntriesDto))
)]
pub async fn list_time_entries(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListTimeEntriesQuery>,
) -> ApiResult<Json<PagedTimeEntriesDto>> {
    let proj_perms = load_project_perms_map(&state, &auth).await?;
    if let Some(pid) = query.project_id {
        let (proj, perms) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewProject).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
        if !auth.is_admin
            && !perms.contains(Permission::ViewTimeEntries)
            && !perms.contains(Permission::ViewOwnTimeEntries)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Missing required permission: view_time_entries".into(),
            )));
        }
    }

    let mut all_project_ids = Vec::new();
    let mut own_only_project_ids = Vec::new();
    let mut perms_by_proj = std::collections::HashMap::new();
    for (p, perms) in proj_perms {
        if auth.is_admin || perms.contains(Permission::ViewTimeEntries) {
            all_project_ids.push(p.id);
            perms_by_proj.insert(p.id, perms);
        } else if perms.contains(Permission::ViewOwnTimeEntries) {
            own_only_project_ids.push(p.id);
            perms_by_proj.insert(p.id, perms);
        }
    }

    let mut effective_user_filter = query.user_id;
    // If project_id is specified and caller only has ViewOwnTimeEntries, enforce own user_id
    if let Some(pid) = query.project_id {
        if let Some(perms) = perms_by_proj.get(&pid) {
            if !auth.is_admin && !perms.contains(Permission::ViewTimeEntries) {
                if let Some(req_uid) = effective_user_filter {
                    if req_uid != auth.user_id {
                        return Ok(Json(PagedTimeEntriesDto {
                            items: Vec::new(),
                            total: 0,
                            page: query.page.unwrap_or(1).max(1),
                            page_size: query.page_size.unwrap_or(50).clamp(1, 200),
                        }));
                    }
                }
                effective_user_filter = Some(auth.user_id);
            }
        }
    }

    let paged = TimeEntryRepo::list(
        &state.0.pool,
        auth.org_id,
        &all_project_ids,
        &own_only_project_ids,
        auth.user_id,
        TimeEntryFilter {
            project_id: query.project_id,
            work_package_id: query.work_package_id,
            user_id: effective_user_filter,
            activity_id: query.activity_id,
            from_date: query.from,
            to_date: query.to,
            ongoing: query.ongoing,
        },
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(50),
        },
    )
    .await?;

    let mut items = Vec::with_capacity(paged.items.len());
    for r in paged.items {
        let Some(perms) = perms_by_proj.get(&r.project_id) else {
            continue;
        };
        if !auth.is_admin
            && !perms.contains(Permission::ViewTimeEntries)
            && r.user_id != auth.user_id
        {
            continue;
        }
        let can_rates = can_view_hourly_rate(&auth, perms, r.user_id);
        items.push(time_entry_to_dto(r, can_rates));
    }

    Ok(Json(PagedTimeEntriesDto {
        items,
        total: paged.total,
        page: paged.page,
        page_size: paged.page_size,
    }))
}

#[utoipa::path(
    post, path = "/time-entries", tag = "time-costs", security(("bearer_auth" = [])),
    request_body = CreateTimeEntryRequest,
    responses((status = 201, body = TimeEntryDto))
)]
pub async fn create_time_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateTimeEntryRequest>,
) -> ApiResult<(StatusCode, Json<TimeEntryDto>)> {
    let project_id = match req.project_id {
        Some(pid) => pid,
        None => {
            let wp_id = req.work_package_id.ok_or_else(|| {
                ApiError(CoreError::validation(
                    "Either project_id or work_package_id is required",
                ))
            })?;
            let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, wp_id)
                .await?
                .ok_or(ApiError(CoreError::NotFound {
                    entity: "WorkPackage",
                }))?;
            wp.project_id
        }
    };

    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::LogTime).await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    let target_user_id = req.user_id.unwrap_or(auth.user_id);
    if target_user_id != auth.user_id && !auth.is_admin && !perms.contains(Permission::EditTimeEntries)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: edit_time_entries to log time for another user".into(),
        )));
    }

    let ongoing = req.ongoing.unwrap_or(false);
    let hours = if ongoing {
        req.hours.unwrap_or(0.0)
    } else {
        req.hours.ok_or_else(|| {
            ApiError(CoreError::validation(
                "hours is required unless ongoing is true",
            ))
        })?
    };

    let created = TimeEntryRepo::create(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        CreateTimeEntry {
            project_id,
            work_package_id: req.work_package_id,
            user_id: target_user_id,
            activity_id: req.activity_id,
            hours,
            comments: req.comments,
            spent_on: req.spent_on.unwrap_or_else(|| Utc::now().date_naive()),
            ongoing,
            start_time: req.start_time,
            overridden_costs: req.overridden_costs,
            custom_data: req.custom_data.unwrap_or_else(|| serde_json::json!({})),
        },
    )
    .await?;

    let can_rates = can_view_hourly_rate(&auth, &perms, created.user_id);
    Ok((
        StatusCode::CREATED,
        Json(time_entry_to_dto(created, can_rates)),
    ))
}

#[utoipa::path(
    get, path = "/time-entries/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Time Entry ID")),
    responses((status = 200, body = TimeEntryDto))
)]
pub async fn get_time_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<TimeEntryDto>> {
    let row = TimeEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "TimeEntry",
        }))?;
    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewProject)
            .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    if !auth.is_admin
        && !perms.contains(Permission::ViewTimeEntries)
        && !(perms.contains(Permission::ViewOwnTimeEntries) && row.user_id == auth.user_id)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: view_time_entries".into(),
        )));
    }
    let can_rates = can_view_hourly_rate(&auth, &perms, row.user_id);
    Ok(Json(time_entry_to_dto(row, can_rates)))
}

#[utoipa::path(
    patch, path = "/time-entries/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Time Entry ID")),
    request_body = UpdateTimeEntryRequest,
    responses((status = 200, body = TimeEntryDto))
)]
pub async fn update_time_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateTimeEntryRequest>,
) -> ApiResult<Json<TimeEntryDto>> {
    let current = TimeEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "TimeEntry",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        current.project_id,
        Permission::ViewProject,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    if !auth.is_admin
        && !perms.contains(Permission::EditTimeEntries)
        && !(perms.contains(Permission::EditOwnTimeEntries) && current.user_id == auth.user_id)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: edit_time_entries".into(),
        )));
    }

    if let Some(target_pid) = req.project_id {
        if target_pid != current.project_id {
            let (target_proj, _) = authorize_project_by_id(
                &state.0.pool,
                &auth,
                target_pid,
                Permission::LogTime,
            )
            .await?;
            require_module_enabled(&target_proj, EnabledModule::TimeAndCosts)?;
        }
    }

    let updated = TimeEntryRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        UpdateTimeEntry {
            project_id: req.project_id,
            work_package_id: req.work_package_id,
            activity_id: req.activity_id,
            hours: req.hours,
            comments: req.comments,
            spent_on: req.spent_on,
            overridden_costs: req.overridden_costs,
            custom_data: req.custom_data,
        },
    )
    .await?;
    let can_rates = can_view_hourly_rate(&auth, &perms, updated.user_id);
    Ok(Json(time_entry_to_dto(updated, can_rates)))
}

#[utoipa::path(
    delete, path = "/time-entries/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Time Entry ID")),
    responses((status = 204))
)]
pub async fn delete_time_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let current = TimeEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "TimeEntry",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        current.project_id,
        Permission::ViewProject,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    if !auth.is_admin
        && !perms.contains(Permission::EditTimeEntries)
        && !(perms.contains(Permission::EditOwnTimeEntries) && current.user_id == auth.user_id)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: edit_time_entries".into(),
        )));
    }

    TimeEntryRepo::delete(&state.0.pool, auth.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/time-entries/{id}/stop", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Time Entry ID")),
    request_body = StopTimerRequest,
    responses((status = 200, body = TimeEntryDto))
)]
pub async fn stop_time_entry_timer(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    body: Option<Json<StopTimerRequest>>,
) -> ApiResult<Json<TimeEntryDto>> {
    let current = TimeEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "TimeEntry",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        current.project_id,
        Permission::ViewProject,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    let is_owner_permitted = current.user_id == auth.user_id
        && (perms.contains(Permission::LogTime) || perms.contains(Permission::EditOwnTimeEntries));
    if !auth.is_admin && !perms.contains(Permission::EditTimeEntries) && !is_owner_permitted {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission to stop this timer".into(),
        )));
    }

    let req = body.map(|b| b.0);
    let updated = TimeEntryRepo::stop_timer(
        &state.0.pool,
        auth.org_id,
        id,
        req.as_ref().and_then(|r| r.hours),
        req.and_then(|r| r.comments),
    )
    .await?;
    let can_rates = can_view_hourly_rate(&auth, &perms, updated.user_id);
    Ok(Json(time_entry_to_dto(updated, can_rates)))
}

// =========================================================================
// Cost Types & Cost Rates Handlers
// =========================================================================

async fn caller_can_view_any_cost_rates(state: &AppState, auth: &AuthUser) -> ApiResult<bool> {
    if auth.is_admin {
        return Ok(true);
    }
    let proj_perms = load_project_perms_map(state, auth).await?;
    Ok(proj_perms
        .iter()
        .any(|(_, perms)| perms.contains(Permission::ViewCostRates)))
}

#[utoipa::path(
    get, path = "/cost-types", tag = "time-costs", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<CostTypeDto>))
)]
pub async fn list_cost_types(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<CostTypeDto>>> {
    let can_rates = caller_can_view_any_cost_rates(&state, &auth).await?;
    let rows = CostTypeRepo::list(&state.0.pool, auth.org_id, false).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| cost_type_to_dto(r, can_rates))
            .collect(),
    ))
}

#[utoipa::path(
    post, path = "/cost-types", tag = "time-costs", security(("bearer_auth" = [])),
    request_body = CreateCostTypeRequest,
    responses((status = 201, body = CostTypeDto))
)]
pub async fn create_cost_type(
    State(state): State<AppState>,
    admin: AdminUser,
    Json(req): Json<CreateCostTypeRequest>,
) -> ApiResult<(StatusCode, Json<CostTypeDto>)> {
    let initial_rate = req.rate.map(|r| {
        (
            req.valid_from
                .unwrap_or_else(|| NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()),
            r,
            req.currency.unwrap_or_else(|| "USD".to_string()),
        )
    });
    let created = CostTypeRepo::create(
        &state.0.pool,
        admin.0.org_id,
        CreateCostType {
            name: req.name,
            unit: req.unit,
            unit_plural: req.unit_plural,
            is_default: req.is_default.unwrap_or(false),
            initial_rate,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(cost_type_to_dto(created, true))))
}

#[utoipa::path(
    get, path = "/cost-types/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Type ID")),
    responses((status = 200, body = CostTypeDto))
)]
pub async fn get_cost_type(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<CostTypeDto>> {
    let can_rates = caller_can_view_any_cost_rates(&state, &auth).await?;
    let row = CostTypeRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "CostType" }))?;
    Ok(Json(cost_type_to_dto(row, can_rates)))
}

#[utoipa::path(
    patch, path = "/cost-types/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Type ID")),
    request_body = UpdateCostTypeRequest,
    responses((status = 200, body = CostTypeDto))
)]
pub async fn update_cost_type(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCostTypeRequest>,
) -> ApiResult<Json<CostTypeDto>> {
    let updated = CostTypeRepo::update(
        &state.0.pool,
        admin.0.org_id,
        id,
        UpdateCostType {
            name: req.name,
            unit: req.unit,
            unit_plural: req.unit_plural,
            is_default: req.is_default,
        },
    )
    .await?;
    Ok(Json(cost_type_to_dto(updated, true)))
}

#[utoipa::path(
    delete, path = "/cost-types/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Type ID")),
    responses((status = 204))
)]
pub async fn delete_cost_type(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    CostTypeRepo::soft_delete(&state.0.pool, admin.0.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/cost-types/{id}/rates", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Type ID")),
    responses((status = 200, body = Vec<CostRateDto>))
)]
pub async fn list_cost_rates(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(cost_type_id): Path<i64>,
) -> ApiResult<Json<Vec<CostRateDto>>> {
    if !caller_can_view_any_cost_rates(&state, &auth).await? {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: view_cost_rates".into(),
        )));
    }
    let rows = CostTypeRepo::list_rates(&state.0.pool, auth.org_id, cost_type_id).await?;
    Ok(Json(rows.into_iter().map(CostRateDto::from).collect()))
}

#[utoipa::path(
    post, path = "/cost-types/{id}/rates", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Type ID")),
    request_body = UpsertCostRateRequest,
    responses((status = 201, body = CostRateDto))
)]
pub async fn upsert_cost_rate(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(cost_type_id): Path<i64>,
    Json(req): Json<UpsertCostRateRequest>,
) -> ApiResult<(StatusCode, Json<CostRateDto>)> {
    let row = CostTypeRepo::upsert_rate(
        &state.0.pool,
        admin.0.org_id,
        cost_type_id,
        UpsertCostRate {
            valid_from: req.valid_from,
            rate: req.rate,
            currency: req.currency.unwrap_or_else(|| "USD".to_string()),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(CostRateDto::from(row))))
}

#[utoipa::path(
    delete, path = "/cost-types/{id}/rates/{rate_id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Cost Type ID"),
        ("rate_id" = i64, Path, description = "Cost Rate ID")
    ),
    responses((status = 204))
)]
pub async fn delete_cost_rate(
    State(state): State<AppState>,
    admin: AdminUser,
    Path((cost_type_id, rate_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    CostTypeRepo::delete_rate(&state.0.pool, admin.0.org_id, cost_type_id, rate_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// =========================================================================
// Cost Entries Handlers
// =========================================================================

#[utoipa::path(
    get, path = "/cost-entries", tag = "time-costs", security(("bearer_auth" = [])),
    responses((status = 200, body = PagedCostEntriesDto))
)]
pub async fn list_cost_entries(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListCostEntriesQuery>,
) -> ApiResult<Json<PagedCostEntriesDto>> {
    let proj_perms = load_project_perms_map(&state, &auth).await?;
    if let Some(pid) = query.project_id {
        let (proj, perms) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewProject).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
        if !auth.is_admin
            && !perms.contains(Permission::ViewCostEntries)
            && !perms.contains(Permission::ViewOwnCostEntries)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Missing required permission: view_cost_entries".into(),
            )));
        }
    }

    let mut all_project_ids = Vec::new();
    let mut own_only_project_ids = Vec::new();
    let mut perms_by_proj = std::collections::HashMap::new();
    for (p, perms) in proj_perms {
        if auth.is_admin || perms.contains(Permission::ViewCostEntries) {
            all_project_ids.push(p.id);
            perms_by_proj.insert(p.id, perms);
        } else if perms.contains(Permission::ViewOwnCostEntries) {
            own_only_project_ids.push(p.id);
            perms_by_proj.insert(p.id, perms);
        }
    }

    let mut effective_user_filter = query.user_id;
    if let Some(pid) = query.project_id {
        if let Some(perms) = perms_by_proj.get(&pid) {
            if !auth.is_admin && !perms.contains(Permission::ViewCostEntries) {
                if let Some(req_uid) = effective_user_filter {
                    if req_uid != auth.user_id {
                        return Ok(Json(PagedCostEntriesDto {
                            items: Vec::new(),
                            total: 0,
                            page: query.page.unwrap_or(1).max(1),
                            page_size: query.page_size.unwrap_or(50).clamp(1, 200),
                        }));
                    }
                }
                effective_user_filter = Some(auth.user_id);
            }
        }
    }

    let paged = CostEntryRepo::list(
        &state.0.pool,
        auth.org_id,
        &all_project_ids,
        &own_only_project_ids,
        auth.user_id,
        CostEntryFilter {
            project_id: query.project_id,
            work_package_id: query.work_package_id,
            user_id: effective_user_filter,
            cost_type_id: query.cost_type_id,
            from_date: query.from,
            to_date: query.to,
        },
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(50),
        },
    )
    .await?;

    let mut items = Vec::with_capacity(paged.items.len());
    for r in paged.items {
        let Some(perms) = perms_by_proj.get(&r.project_id) else {
            continue;
        };
        if !auth.is_admin
            && !perms.contains(Permission::ViewCostEntries)
            && r.user_id != auth.user_id
        {
            continue;
        }
        let can_rates = can_view_cost_rate(&auth, perms);
        items.push(cost_entry_to_dto(r, can_rates));
    }

    Ok(Json(PagedCostEntriesDto {
        items,
        total: paged.total,
        page: paged.page,
        page_size: paged.page_size,
    }))
}

#[utoipa::path(
    post, path = "/cost-entries", tag = "time-costs", security(("bearer_auth" = [])),
    request_body = CreateCostEntryRequest,
    responses((status = 201, body = CostEntryDto))
)]
pub async fn create_cost_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateCostEntryRequest>,
) -> ApiResult<(StatusCode, Json<CostEntryDto>)> {
    let project_id = match req.project_id {
        Some(pid) => pid,
        None => {
            let wp_id = req.work_package_id.ok_or_else(|| {
                ApiError(CoreError::validation(
                    "Either project_id or work_package_id is required",
                ))
            })?;
            let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, wp_id)
                .await?
                .ok_or(ApiError(CoreError::NotFound {
                    entity: "WorkPackage",
                }))?;
            wp.project_id
        }
    };

    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::LogCosts).await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    let target_user_id = req.user_id.unwrap_or(auth.user_id);
    if target_user_id != auth.user_id && !auth.is_admin && !perms.contains(Permission::EditCostEntries)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: edit_cost_entries".into(),
        )));
    }

    let created = CostEntryRepo::create(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        CreateCostEntry {
            project_id,
            work_package_id: req.work_package_id,
            user_id: target_user_id,
            cost_type_id: req.cost_type_id,
            units: req.units,
            spent_on: req.spent_on.unwrap_or_else(|| Utc::now().date_naive()),
            comments: req.comments,
            overridden_costs: req.overridden_costs,
        },
    )
    .await?;

    let can_rates = can_view_cost_rate(&auth, &perms);
    Ok((
        StatusCode::CREATED,
        Json(cost_entry_to_dto(created, can_rates)),
    ))
}

#[utoipa::path(
    get, path = "/cost-entries/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Entry ID")),
    responses((status = 200, body = CostEntryDto))
)]
pub async fn get_cost_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<CostEntryDto>> {
    let row = CostEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "CostEntry",
        }))?;
    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewProject)
            .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    if !auth.is_admin
        && !perms.contains(Permission::ViewCostEntries)
        && !(perms.contains(Permission::ViewOwnCostEntries) && row.user_id == auth.user_id)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: view_cost_entries".into(),
        )));
    }
    let can_rates = can_view_cost_rate(&auth, &perms);
    Ok(Json(cost_entry_to_dto(row, can_rates)))
}

#[utoipa::path(
    patch, path = "/cost-entries/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Entry ID")),
    request_body = UpdateCostEntryRequest,
    responses((status = 200, body = CostEntryDto))
)]
pub async fn update_cost_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCostEntryRequest>,
) -> ApiResult<Json<CostEntryDto>> {
    let current = CostEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "CostEntry",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        current.project_id,
        Permission::ViewProject,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    if !auth.is_admin
        && !perms.contains(Permission::EditCostEntries)
        && !(perms.contains(Permission::EditOwnCostEntries) && current.user_id == auth.user_id)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: edit_cost_entries".into(),
        )));
    }

    if let Some(target_pid) = req.project_id {
        if target_pid != current.project_id {
            let (target_proj, _) = authorize_project_by_id(
                &state.0.pool,
                &auth,
                target_pid,
                Permission::LogCosts,
            )
            .await?;
            require_module_enabled(&target_proj, EnabledModule::TimeAndCosts)?;
        }
    }

    let updated = CostEntryRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        UpdateCostEntry {
            project_id: req.project_id,
            work_package_id: req.work_package_id,
            cost_type_id: req.cost_type_id,
            units: req.units,
            spent_on: req.spent_on,
            comments: req.comments,
            overridden_costs: req.overridden_costs,
        },
    )
    .await?;
    let can_rates = can_view_cost_rate(&auth, &perms);
    Ok(Json(cost_entry_to_dto(updated, can_rates)))
}

#[utoipa::path(
    delete, path = "/cost-entries/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Cost Entry ID")),
    responses((status = 204))
)]
pub async fn delete_cost_entry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let current = CostEntryRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "CostEntry",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        current.project_id,
        Permission::ViewProject,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::TimeAndCosts)?;

    if !auth.is_admin
        && !perms.contains(Permission::EditCostEntries)
        && !(perms.contains(Permission::EditOwnCostEntries) && current.user_id == auth.user_id)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: edit_cost_entries".into(),
        )));
    }

    CostEntryRepo::delete(&state.0.pool, auth.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// =========================================================================
// Hourly Rates Handlers
// =========================================================================

#[utoipa::path(
    get, path = "/hourly-rates", tag = "time-costs", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<HourlyRateDto>))
)]
pub async fn list_hourly_rates(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListHourlyRatesQuery>,
) -> ApiResult<Json<Vec<HourlyRateDto>>> {
    if auth.is_admin {
        let rows = HourlyRateRepo::list(
            &state.0.pool,
            auth.org_id,
            query.user_id,
            query.project_id,
            query.global_only.unwrap_or(false),
        )
        .await?;
        return Ok(Json(rows.into_iter().map(HourlyRateDto::from).collect()));
    }

    if let Some(pid) = query.project_id {
        let (proj, perms) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewProject).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
        if !perms.contains(Permission::ViewHourlyRates)
            && !perms.contains(Permission::ViewOwnHourlyRates)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Missing required permission: view_hourly_rates".into(),
            )));
        }
        let rows = HourlyRateRepo::list(
            &state.0.pool,
            auth.org_id,
            if perms.contains(Permission::ViewHourlyRates) {
                query.user_id
            } else {
                Some(auth.user_id)
            },
            Some(pid),
            false,
        )
        .await?;
        return Ok(Json(rows.into_iter().map(HourlyRateDto::from).collect()));
    }

    let proj_perms = load_project_perms_map(&state, &auth).await?;
    let view_all_projects: HashSet<i64> = proj_perms
        .iter()
        .filter(|(_, perms)| perms.contains(Permission::ViewHourlyRates))
        .map(|(p, _)| p.id)
        .collect();
    let view_own_projects: HashSet<i64> = proj_perms
        .iter()
        .filter(|(_, perms)| perms.contains(Permission::ViewOwnHourlyRates))
        .map(|(p, _)| p.id)
        .collect();
    if view_all_projects.is_empty() && view_own_projects.is_empty() {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: view_hourly_rates".into(),
        )));
    }

    let rows = HourlyRateRepo::list(
        &state.0.pool,
        auth.org_id,
        query.user_id,
        None,
        query.global_only.unwrap_or(false),
    )
    .await?;
    let filtered = rows
        .into_iter()
        .filter(|r| match r.project_id {
            Some(pid) => {
                view_all_projects.contains(&pid)
                    || (view_own_projects.contains(&pid) && r.user_id == Some(auth.user_id))
            }
            None => {
                (!view_own_projects.is_empty() || !view_all_projects.is_empty())
                    && r.user_id == Some(auth.user_id)
            }
        })
        .map(HourlyRateDto::from)
        .collect();
    Ok(Json(filtered))
}

#[utoipa::path(
    post, path = "/hourly-rates", tag = "time-costs", security(("bearer_auth" = [])),
    request_body = CreateHourlyRateRequest,
    responses((status = 201, body = HourlyRateDto))
)]
pub async fn create_hourly_rate(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateHourlyRateRequest>,
) -> ApiResult<(StatusCode, Json<HourlyRateDto>)> {
    if let Some(pid) = req.project_id {
        let (proj, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::EditHourlyRates).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
    } else if !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "Administrator privileges required for global/user default hourly rates".into(),
        )));
    }

    let row = HourlyRateRepo::upsert(
        &state.0.pool,
        auth.org_id,
        UpsertHourlyRate {
            user_id: req.user_id,
            project_id: req.project_id,
            valid_from: req.valid_from,
            rate: req.rate,
            currency: req.currency.unwrap_or_else(|| "USD".to_string()),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(HourlyRateDto::from(row))))
}

#[utoipa::path(
    patch, path = "/hourly-rates/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Hourly Rate ID")),
    request_body = UpdateHourlyRateRequest,
    responses((status = 200, body = HourlyRateDto))
)]
pub async fn update_hourly_rate(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateHourlyRateRequest>,
) -> ApiResult<Json<HourlyRateDto>> {
    let existing = HourlyRateRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "HourlyRate",
        }))?;
    if let Some(pid) = existing.project_id {
        let (proj, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::EditHourlyRates).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
    } else if !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "Administrator privileges required for global/user default hourly rates".into(),
        )));
    }

    let updated = HourlyRateRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        UpdateHourlyRate {
            valid_from: req.valid_from,
            rate: req.rate,
            currency: req.currency,
        },
    )
    .await?;
    Ok(Json(HourlyRateDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/hourly-rates/{id}", tag = "time-costs", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Hourly Rate ID")),
    responses((status = 204))
)]
pub async fn delete_hourly_rate(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let existing = HourlyRateRepo::get_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "HourlyRate",
        }))?;
    if let Some(pid) = existing.project_id {
        let (proj, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::EditHourlyRates).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
    } else if !auth.is_admin {
        return Err(ApiError(CoreError::Forbidden(
            "Administrator privileges required for global/user default hourly rates".into(),
        )));
    }

    HourlyRateRepo::delete(&state.0.pool, auth.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// =========================================================================
// Reports Handler
// =========================================================================

#[utoipa::path(
    get, path = "/reports/time-costs", tag = "time-costs", security(("bearer_auth" = [])),
    responses((status = 200, body = serde_json::Value))
)]
pub async fn get_time_costs_report(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<TimeCostReportQueryParams>,
) -> ApiResult<Json<TimeCostReportResult>> {
    if let Some(pid) = query.project_id {
        let (proj, perms) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewProject).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
        if !auth.is_admin
            && !perms.contains(Permission::ViewTimeEntries)
            && !perms.contains(Permission::ViewOwnTimeEntries)
            && !perms.contains(Permission::ViewCostEntries)
            && !perms.contains(Permission::ViewOwnCostEntries)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Missing required permission to view time & costs report".into(),
            )));
        }
    }

    let proj_perms = load_project_perms_map(&state, &auth).await?;
    let mut time_all = Vec::new();
    let mut time_own = Vec::new();
    let mut cost_all = Vec::new();
    let mut cost_own = Vec::new();
    let mut hr_all = HashSet::new();
    let mut hr_own = HashSet::new();
    let mut cr_all = HashSet::new();

    for (p, perms) in proj_perms {
        if auth.is_admin || perms.contains(Permission::ViewTimeEntries) {
            time_all.push(p.id);
        } else if perms.contains(Permission::ViewOwnTimeEntries) {
            time_own.push(p.id);
        }

        if auth.is_admin || perms.contains(Permission::ViewCostEntries) {
            cost_all.push(p.id);
        } else if perms.contains(Permission::ViewOwnCostEntries) {
            cost_own.push(p.id);
        }

        if auth.is_admin || perms.contains(Permission::ViewHourlyRates) {
            hr_all.insert(p.id);
        } else if perms.contains(Permission::ViewOwnHourlyRates) {
            hr_own.insert(p.id);
        }

        if auth.is_admin || perms.contains(Permission::ViewCostRates) {
            cr_all.insert(p.id);
        }
    }

    // Ensure project exists even if module check was handled via project_id check above
    let _ = authorize_loaded_project;

    let report = TimeCostReportRepo::query_report(
        &state.0.pool,
        auth.org_id,
        &time_all,
        &time_own,
        &cost_all,
        &cost_own,
        &hr_all,
        &hr_own,
        &cr_all,
        auth.user_id,
        auth.is_admin,
        TimeCostReportQuery {
            project_id: query.project_id,
            include_subprojects: query.include_subprojects.unwrap_or(false),
            user_id: query.user_id,
            work_package_id: query.work_package_id,
            activity_id: query.activity_id,
            cost_type_id: query.cost_type_id,
            from_date: query.from,
            to_date: query.to,
            group_by: query.group_by,
            entry_type: query.entry_type,
        },
    )
    .await?;

    Ok(Json(report))
}

// =========================================================================
// Routers
// =========================================================================

pub fn admin_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(admin_list_activities, admin_create_activity))
        .routes(routes!(admin_update_activity, admin_delete_activity))
}

pub fn project_scoped_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            list_project_activities,
            update_project_activities,
            create_project_activity
        ))
        .routes(routes!(patch_project_activity))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_org_activities))
        .routes(routes!(list_time_entries, create_time_entry))
        .routes(routes!(
            get_time_entry,
            update_time_entry,
            delete_time_entry
        ))
        .routes(routes!(stop_time_entry_timer))
        .routes(routes!(list_cost_types, create_cost_type))
        .routes(routes!(get_cost_type, update_cost_type, delete_cost_type))
        .routes(routes!(list_cost_rates, upsert_cost_rate))
        .routes(routes!(delete_cost_rate))
        .routes(routes!(list_cost_entries, create_cost_entry))
        .routes(routes!(
            get_cost_entry,
            update_cost_entry,
            delete_cost_entry
        ))
        .routes(routes!(list_hourly_rates, create_hourly_rate))
        .routes(routes!(update_hourly_rate, delete_hourly_rate))
        .routes(routes!(get_time_costs_report))
}
