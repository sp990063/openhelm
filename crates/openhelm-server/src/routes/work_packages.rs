use crate::error::{ApiError, ApiResult};
use crate::extractors::{
    authorize_project_by_id, require_module_enabled, AuthUser,
};
use crate::routes::admin::custom_actions::CustomActionDto;
use crate::routes::approvals::{ApprovalRequestDetailDto};
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{
    parse_baseline_timestamp_token, resolve_baseline_timestamp, CoreError, EnabledModule,
    Permission,
};
use openhelm_db::{
    ApprovalEngineRepo, AttachmentRepo, AttachmentRow, CreateAttachment, CreateNotification,
    CreateWorkPackage, CreateWorkPackageRelation, CustomActionRepo, JournalChangeRow, JournalRepo,
    JournalWithChanges, NotificationRepo, ProjectRbacRepo, UpdateWorkPackage, WatcherRepo,
    WatcherViewRow, WorkPackageHydratedRow, WorkPackageQueryEngine, WorkPackageRelationRepo,
    WorkPackageRelationRow, WorkPackageRepo, WorkingDaysRepo, WpBaselineSnapshot, WpFilterSpec,
    WpGroupSumRow, WpQueryParams, WpSumsRow,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Component, PathBuf};
use tokio::io::AsyncWriteExt;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkPackageDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub type_id: i64,
    pub type_name: String,
    pub type_color: String,
    pub status_id: i64,
    pub status_name: String,
    pub status_color: String,
    pub status_is_closed: bool,
    pub status_is_readonly: bool,
    pub priority_id: Option<i64>,
    pub priority_name: Option<String>,
    pub priority_color: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub version_id: Option<i64>,
    pub version_name: Option<String>,
    pub author_id: i64,
    pub author_login: String,
    pub author_name: String,
    pub assigned_to_id: Option<i64>,
    pub assigned_to_login: Option<String>,
    pub assigned_to_name: Option<String>,
    pub responsible_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub hierarchy_path: String,
    pub depth: i32,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: i32,
    pub derived_done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub derived_estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub schedule_manually: bool,
    pub ignore_non_working_days: bool,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: i32,
    pub lock_version: i32,
    pub custom_data: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<WorkPackageHydratedRow> for WorkPackageDto {
    fn from(w: WorkPackageHydratedRow) -> Self {
        Self {
            id: w.id,
            org_id: w.org_id,
            project_id: w.project_id,
            project_identifier: w.project_identifier,
            project_name: w.project_name,
            type_id: w.type_id,
            type_name: w.type_name,
            type_color: w.type_color,
            status_id: w.status_id,
            status_name: w.status_name,
            status_color: w.status_color,
            status_is_closed: w.status_is_closed,
            status_is_readonly: w.status_is_readonly,
            priority_id: w.priority_id,
            priority_name: w.priority_name,
            priority_color: w.priority_color,
            category_id: w.category_id,
            category_name: w.category_name,
            version_id: w.version_id,
            version_name: w.version_name,
            author_id: w.author_id,
            author_login: w.author_login,
            author_name: w.author_name,
            assigned_to_id: w.assigned_to_id,
            assigned_to_login: w.assigned_to_login,
            assigned_to_name: w.assigned_to_name,
            responsible_id: w.responsible_id,
            parent_id: w.parent_id,
            hierarchy_path: w.hierarchy_path,
            depth: w.depth,
            subject: w.subject,
            description: w.description,
            start_date: w.start_date,
            due_date: w.due_date,
            duration: w.duration,
            done_ratio: w.done_ratio,
            derived_done_ratio: w.derived_done_ratio,
            estimated_hours: w.estimated_hours,
            derived_estimated_hours: w.derived_estimated_hours,
            remaining_hours: w.remaining_hours,
            schedule_manually: w.schedule_manually,
            ignore_non_working_days: w.ignore_non_working_days,
            story_points: w.story_points,
            sprint_id: w.sprint_id,
            backlog_bucket_id: w.backlog_bucket_id,
            position: w.position,
            lock_version: w.lock_version,
            custom_data: w.custom_data,
            created_at: w.created_at,
            updated_at: w.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkPackageMutationResponse {
    #[serde(flatten)]
    pub work_package: WorkPackageDto,
    pub pending_approval: Option<ApprovalRequestDetailDto>,
    pub approval_locked_initiated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cascaded_work_packages: Vec<WorkPackageDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkPackageDetailResponse {
    #[serde(flatten)]
    pub work_package: WorkPackageDto,
    pub pending_approval: Option<ApprovalRequestDetailDto>,
    pub relations: Vec<WorkPackageRelationDto>,
    pub journals: Vec<JournalDto>,
    pub attachments: Vec<AttachmentDto>,
    pub watchers: Vec<WatcherDto>,
    pub available_custom_actions: Vec<CustomActionDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WpSumsDto {
    pub count: i64,
    pub estimated_hours: f64,
    pub remaining_hours: f64,
    pub story_points: i64,
}

impl From<WpSumsRow> for WpSumsDto {
    fn from(s: WpSumsRow) -> Self {
        Self {
            count: s.count,
            estimated_hours: s.estimated_hours,
            remaining_hours: s.remaining_hours,
            story_points: s.story_points,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WpGroupSumDto {
    pub group_key: Option<String>,
    pub count: i64,
    pub estimated_hours: f64,
    pub remaining_hours: f64,
    pub story_points: i64,
}

impl From<WpGroupSumRow> for WpGroupSumDto {
    fn from(g: WpGroupSumRow) -> Self {
        Self {
            group_key: g.group_key,
            count: g.count,
            estimated_hours: g.estimated_hours,
            remaining_hours: g.remaining_hours,
            story_points: g.story_points,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WpBaselineSnapshotDto {
    pub timestamp: DateTime<Utc>,
    pub existed: bool,
    pub status_id: Option<i64>,
    pub type_id: Option<i64>,
    pub priority_id: Option<i64>,
    pub assigned_to_id: Option<i64>,
    pub subject: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub schedule_manually: Option<bool>,
    pub done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub custom_data: Option<serde_json::Value>,
}

impl From<WpBaselineSnapshot> for WpBaselineSnapshotDto {
    fn from(b: WpBaselineSnapshot) -> Self {
        Self {
            timestamp: b.timestamp,
            existed: b.existed,
            status_id: b.status_id,
            type_id: b.type_id,
            priority_id: b.priority_id,
            assigned_to_id: b.assigned_to_id,
            subject: b.subject,
            start_date: b.start_date,
            due_date: b.due_date,
            duration: b.duration,
            schedule_manually: b.schedule_manually,
            done_ratio: b.done_ratio,
            estimated_hours: b.estimated_hours,
            remaining_hours: b.remaining_hours,
            story_points: b.story_points,
            sprint_id: b.sprint_id,
            custom_data: b.custom_data,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkPackageListResponse {
    pub items: Vec<WorkPackageDto>,
    pub total: Option<i64>,
    pub has_more: bool,
    pub next_cursor: Option<String>,
    pub sums: Option<WpSumsDto>,
    pub group_sums: Vec<WpGroupSumDto>,
    pub baselines_by_wp: HashMap<String, Vec<WpBaselineSnapshotDto>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<WorkPackageRelationDto>,
}

#[derive(Debug, Deserialize)]
pub struct ListWorkPackagesQuery {
    pub project_id: Option<i64>,
    pub include_subprojects: Option<bool>,
    pub module: Option<String>,
    pub include_relations: Option<bool>,
    pub filters: Option<String>,
    pub sort_by: Option<String>,
    pub group_by: Option<String>,
    pub show_hierarchies: Option<bool>,
    pub show_sums: Option<bool>,
    pub timestamps: Option<String>,
    pub cursor: Option<String>,
    pub offset: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWorkPackageRequest {
    pub project_id: Option<i64>,
    pub type_id: Option<i64>,
    pub status_id: Option<i64>,
    pub priority_id: Option<i64>,
    pub category_id: Option<i64>,
    pub version_id: Option<i64>,
    pub assigned_to_id: Option<i64>,
    pub responsible_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub schedule_manually: Option<bool>,
    pub ignore_non_working_days: Option<bool>,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: Option<i32>,
    pub custom_data: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWorkPackageRequest {
    pub lock_version: Option<i32>,
    pub project_id: Option<i64>,
    pub type_id: Option<i64>,
    pub status_id: Option<i64>,
    pub initiate_approval: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub priority_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub category_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub version_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub assigned_to_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub responsible_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub parent_id: Option<Option<i64>>,
    pub subject: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub start_date: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub due_date: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub duration: Option<Option<i32>>,
    pub done_ratio: Option<i32>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub estimated_hours: Option<Option<f64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub remaining_hours: Option<Option<f64>>,
    pub schedule_manually: Option<bool>,
    pub ignore_non_working_days: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub story_points: Option<Option<i32>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub sprint_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub backlog_bucket_id: Option<Option<i64>>,
    pub position: Option<i32>,
    pub custom_data: Option<serde_json::Value>,
    pub comment: Option<String>,
    #[serde(default, alias = "restricted")]
    pub is_internal: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkPackageRelationDto {
    pub id: i64,
    pub org_id: i64,
    pub from_id: i64,
    pub to_id: i64,
    pub relation_type: String,
    pub lag: Option<i32>,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<WorkPackageRelationRow> for WorkPackageRelationDto {
    fn from(r: WorkPackageRelationRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            from_id: r.from_id,
            to_id: r.to_id,
            relation_type: r.relation_type,
            lag: r.lag,
            description: r.description,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWorkPackageRelationRequest {
    pub to_id: i64,
    pub relation_type: String,
    pub lag: Option<i32>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateWorkPackageRelationRequest {
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub lag: Option<Option<i32>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub description: Option<Option<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WorkPackageRelationMutationResponse {
    #[serde(flatten)]
    pub relation: WorkPackageRelationDto,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cascaded_work_packages: Vec<WorkPackageDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct JournalChangeDto {
    pub id: i64,
    pub field_name: String,
    pub old_value: Option<serde_json::Value>,
    pub new_value: Option<serde_json::Value>,
}

impl From<JournalChangeRow> for JournalChangeDto {
    fn from(c: JournalChangeRow) -> Self {
        Self {
            id: c.id,
            field_name: c.field_name,
            old_value: c.old_value,
            new_value: c.new_value,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct JournalDto {
    pub id: i64,
    pub org_id: i64,
    pub journable_type: String,
    pub journable_id: i64,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub version: i32,
    pub notes: Option<String>,
    pub is_internal: bool,
    pub cause: serde_json::Value,
    pub changes: Vec<JournalChangeDto>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<JournalWithChanges> for JournalDto {
    fn from(j: JournalWithChanges) -> Self {
        Self {
            id: j.journal.id,
            org_id: j.journal.org_id,
            journable_type: j.journal.journable_type,
            journable_id: j.journal.journable_id,
            user_id: j.journal.user_id,
            user_login: j.journal.user_login,
            user_name: j.journal.user_name,
            version: j.journal.version,
            notes: j.journal.notes,
            is_internal: j.journal.restricted,
            cause: j.journal.cause,
            changes: j.changes.into_iter().map(JournalChangeDto::from).collect(),
            created_at: j.journal.created_at,
            updated_at: j.journal.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateJournalRequest {
    pub notes: String,
    #[serde(default, alias = "restricted")]
    pub is_internal: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AttachmentDto {
    pub id: i64,
    pub org_id: i64,
    pub container_type: String,
    pub container_id: i64,
    pub filename: String,
    pub content_type: String,
    pub filesize: i64,
    pub sha256: String,
    pub description: Option<String>,
    pub author_id: i64,
    pub downloads: i32,
    pub created_at: DateTime<Utc>,
}

impl From<AttachmentRow> for AttachmentDto {
    fn from(a: AttachmentRow) -> Self {
        Self {
            id: a.id,
            org_id: a.org_id,
            container_type: a.container_type,
            container_id: a.container_id,
            filename: a.filename,
            content_type: a.content_type,
            filesize: a.filesize,
            sha256: a.sha256,
            description: a.description,
            author_id: a.author_id,
            downloads: a.downloads,
            created_at: a.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WatcherDto {
    pub id: i64,
    pub user_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub created_at: DateTime<Utc>,
}

impl From<WatcherViewRow> for WatcherDto {
    fn from(w: WatcherViewRow) -> Self {
        Self {
            id: w.id,
            user_id: w.user_id,
            login: w.login,
            firstname: w.firstname,
            lastname: w.lastname,
            mail: w.mail,
            created_at: w.created_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddWatcherRequest {
    pub user_id: Option<i64>,
}

pub(crate) fn parse_filters_json(raw: Option<&str>) -> ApiResult<Vec<WpFilterSpec>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let val: serde_json::Value = serde_json::from_str(s)
        .map_err(|_| ApiError(CoreError::validation("filters must be valid JSON")))?;
    if let Some(arr) = val.as_array() {
        let mut specs = Vec::with_capacity(arr.len());
        for item in arr {
            if let Ok(spec) = serde_json::from_value::<WpFilterSpec>(item.clone()) {
                specs.push(spec);
            } else if let Some(obj) = item.as_object() {
                for (field, inner) in obj {
                    let op = inner
                        .get("operator")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ApiError(CoreError::validation("Filter missing operator")))?;
                    let values = inner
                        .get("values")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    specs.push(WpFilterSpec {
                        field: field.clone(),
                        operator: op.to_string(),
                        values,
                    });
                }
            } else {
                return Err(ApiError(CoreError::validation("Invalid filter entry")));
            }
        }
        return Ok(specs);
    }
    Err(ApiError(CoreError::validation(
        "filters must be a JSON array",
    )))
}

pub(crate) fn parse_sort_by(raw: Option<&str>) -> ApiResult<Vec<(String, String)>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(vec![("id".to_string(), "desc".to_string())]);
    };
    if s.starts_with('[') {
        let pairs: Vec<(String, String)> = serde_json::from_str(s)
            .map_err(|_| ApiError(CoreError::validation("Invalid sort_by JSON array")))?;
        return Ok(pairs);
    }
    let mut out = Vec::new();
    for part in s.split(',') {
        let mut split = part.trim().splitn(2, ':');
        let col = split.next().unwrap_or("").trim();
        let dir = split.next().unwrap_or("asc").trim();
        if !col.is_empty() {
            out.push((col.to_string(), dir.to_string()));
        }
    }
    if out.is_empty() {
        out.push(("id".to_string(), "desc".to_string()));
    }
    Ok(out)
}

pub(crate) async fn parse_timestamps(
    state: &AppState,
    org_id: i64,
    raw: Option<&str>,
) -> ApiResult<Vec<DateTime<Utc>>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    let items: Vec<String> = if s.starts_with('[') {
        serde_json::from_str(s)
            .map_err(|_| ApiError(CoreError::validation("Invalid timestamps JSON array")))?
    } else {
        s.split(',').map(|x| x.trim().to_string()).collect()
    };
    let non_empty: Vec<String> = items.into_iter().filter(|x| !x.is_empty()).collect();
    if non_empty.is_empty() {
        return Ok(Vec::new());
    }
    if non_empty.len() > 2 {
        return Err(ApiError(CoreError::validation(
            "At most 2 baseline timestamps are allowed",
        )));
    }

    let mut specs = Vec::with_capacity(non_empty.len());
    for item in non_empty {
        specs.push(parse_baseline_timestamp_token(&item)?);
    }

    let cal = WorkingDaysRepo::load_calendar(&state.0.pool, org_id).await?;
    let now = Utc::now();
    let mut out = Vec::with_capacity(specs.len());
    for spec in &specs {
        out.push(resolve_baseline_timestamp(spec, now, &cal)?);
    }
    Ok(out)
}

async fn execute_wp_list(
    state: &AppState,
    auth: &AuthUser,
    project_id_override: Option<i64>,
    q: ListWorkPackagesQuery,
) -> ApiResult<Json<WorkPackageListResponse>> {
    let requested_module = match q.module.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let parsed = EnabledModule::try_from(raw)?;
            if !matches!(
                parsed,
                EnabledModule::WorkPackageTracking
                    | EnabledModule::Gantt
                    | EnabledModule::Boards
                    | EnabledModule::Backlogs
                    | EnabledModule::Calendar
                    | EnabledModule::TeamPlanner
            ) {
                return Err(ApiError(CoreError::validation(format!(
                    "Unsupported module filter for work packages: {raw}"
                ))));
            }
            Some(parsed)
        }
        None => None,
    };

    let effective_project_id = project_id_override.or(q.project_id);
    if let Some(pid) = effective_project_id {
        let (proj, _) =
            authorize_project_by_id(&state.0.pool, auth, pid, Permission::ViewWorkPackages).await?;
        require_module_enabled(&proj, EnabledModule::WorkPackageTracking)?;
        if let Some(mod_req) = requested_module {
            require_module_enabled(&proj, mod_req)?;
        }
    }

    let params = WpQueryParams {
        project_id: effective_project_id,
        include_subprojects: q.include_subprojects.unwrap_or(true),
        module: requested_module.map(|m| m.as_str().to_string()),
        filters: parse_filters_json(q.filters.as_deref())?,
        sort_by: parse_sort_by(q.sort_by.as_deref())?,
        group_by: q.group_by.filter(|s| !s.trim().is_empty()),
        show_hierarchies: q.show_hierarchies.unwrap_or(false),
        show_sums: q.show_sums.unwrap_or(false),
        timestamps: parse_timestamps(state, auth.org_id, q.timestamps.as_deref()).await?,
        cursor: q.cursor,
        offset: q.offset,
        limit: q.limit.unwrap_or(50),
    };

    let res = WorkPackageQueryEngine::execute(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        auth.is_admin,
        params,
    )
    .await?;

    let relations = if q.include_relations.unwrap_or(false) && !res.items.is_empty() {
        let wp_ids: Vec<i64> = res.items.iter().map(|r| r.id).collect();
        WorkPackageRelationRepo::list_for_wps(&state.0.pool, auth.org_id, &wp_ids)
            .await?
            .into_iter()
            .map(WorkPackageRelationDto::from)
            .collect()
    } else {
        Vec::new()
    };

    let baselines_by_wp = res
        .baselines_by_wp
        .into_iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                v.into_iter().map(WpBaselineSnapshotDto::from).collect(),
            )
        })
        .collect();

    Ok(Json(WorkPackageListResponse {
        items: res.items.into_iter().map(WorkPackageDto::from).collect(),
        total: res.total,
        has_more: res.has_more,
        next_cursor: res.next_cursor,
        sums: res.sums.map(WpSumsDto::from),
        group_sums: res.group_sums.into_iter().map(WpGroupSumDto::from).collect(),
        baselines_by_wp,
        relations,
    }))
}

#[utoipa::path(
    get, path = "", tag = "work-packages", security(("bearer_auth" = [])),
    responses((status = 200, body = WorkPackageListResponse))
)]
pub async fn list_work_packages(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListWorkPackagesQuery>,
) -> ApiResult<Json<WorkPackageListResponse>> {
    execute_wp_list(&state, &auth, None, q).await
}

#[utoipa::path(
    get, path = "/{id}/work-packages", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = WorkPackageListResponse))
)]
pub async fn list_project_work_packages(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Query(q): Query<ListWorkPackagesQuery>,
) -> ApiResult<Json<WorkPackageListResponse>> {
    execute_wp_list(&state, &auth, Some(project_id), q).await
}

async fn create_wp_internal(
    state: &AppState,
    auth: &AuthUser,
    project_id: i64,
    req: CreateWorkPackageRequest,
) -> ApiResult<(StatusCode, Json<WorkPackageDto>)> {
    let (project, perms) =
        authorize_project_by_id(&state.0.pool, auth, project_id, Permission::AddWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    if req.assigned_to_id.is_some()
        && !auth.is_admin
        && !perms.contains(Permission::AssignWorkPackages)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: assign_work_packages".into(),
        )));
    }

    let (created, notifs) = WorkPackageRepo::create(
        &state.0.pool,
        auth.org_id,
        auth.is_admin,
        CreateWorkPackage {
            project_id,
            type_id: req.type_id,
            status_id: req.status_id,
            priority_id: req.priority_id,
            category_id: req.category_id,
            version_id: req.version_id,
            author_id: auth.user_id,
            assigned_to_id: req.assigned_to_id,
            responsible_id: req.responsible_id,
            parent_id: req.parent_id,
            subject: req.subject,
            description: req.description,
            start_date: req.start_date,
            due_date: req.due_date,
            duration: req.duration,
            done_ratio: req.done_ratio,
            estimated_hours: req.estimated_hours,
            remaining_hours: req.remaining_hours,
            schedule_manually: req.schedule_manually.unwrap_or(true),
            ignore_non_working_days: req.ignore_non_working_days.unwrap_or(false),
            story_points: req.story_points,
            sprint_id: req.sprint_id,
            backlog_bucket_id: req.backlog_bucket_id,
            position: req.position.unwrap_or(0),
            custom_data: req.custom_data,
        },
    )
    .await?;

    state.broadcast_notifications(&notifs);
    crate::webhooks::dispatch(
        state.0.pool.clone(),
        auth.org_id,
        "work_package.created",
        serde_json::json!({
            "id": created.id, "project_id": created.project_id,
            "subject": created.subject, "author_id": auth.user_id,
        }),
    );
    Ok((StatusCode::CREATED, Json(WorkPackageDto::from(created))))
}

#[utoipa::path(
    post, path = "", tag = "work-packages", security(("bearer_auth" = [])),
    request_body = CreateWorkPackageRequest,
    responses((status = 201, body = WorkPackageDto), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_work_package(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateWorkPackageRequest>,
) -> ApiResult<(StatusCode, Json<WorkPackageDto>)> {
    let project_id = req.project_id.ok_or_else(|| {
        ApiError(CoreError::validation("project_id is required"))
    })?;
    create_wp_internal(&state, &auth, project_id, req).await
}

#[utoipa::path(
    post, path = "/{id}/work-packages", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateWorkPackageRequest,
    responses((status = 201, body = WorkPackageDto))
)]
pub async fn create_project_work_package(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<CreateWorkPackageRequest>,
) -> ApiResult<(StatusCode, Json<WorkPackageDto>)> {
    create_wp_internal(&state, &auth, project_id, req).await
}

#[utoipa::path(
    get, path = "/{id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = WorkPackageDetailResponse), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn get_work_package(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<WorkPackageDetailResponse>> {
    let wp = WorkPackageRepo::get_hydrated_by_id(&state.0.pool, auth.org_id, id)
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

    let include_restricted = auth.is_admin || perms.contains(Permission::ViewInternalComments);
    let pending_approval = ApprovalEngineRepo::get_pending_for_wp(&state.0.pool, auth.org_id, id)
        .await?
        .map(ApprovalRequestDetailDto::from);
    let relations = WorkPackageRelationRepo::list_for_wp(&state.0.pool, auth.org_id, id)
        .await?
        .into_iter()
        .map(WorkPackageRelationDto::from)
        .collect();
    let journals = JournalRepo::list_for_wp(&state.0.pool, auth.org_id, id, include_restricted)
        .await?
        .into_iter()
        .map(JournalDto::from)
        .collect();
    let attachments = AttachmentRepo::list_for_container(&state.0.pool, auth.org_id, "WorkPackage", id)
        .await?
        .into_iter()
        .map(AttachmentDto::from)
        .collect();
    let watchers = if auth.is_admin || perms.contains(Permission::ViewWorkPackageWatchers) {
        WatcherRepo::list_for_wp(&state.0.pool, auth.org_id, id)
            .await?
            .into_iter()
            .map(WatcherDto::from)
            .collect()
    } else {
        Vec::new()
    };

    let available_custom_actions = if auth.is_admin || perms.contains(Permission::EditWorkPackages) {
        if let Some(raw_wp) = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id).await? {
            let role_ids = ProjectRbacRepo::effective_role_ids_with_public_fallback(
                &state.0.pool,
                auth.org_id,
                project.id,
                project.public,
                auth.user_id,
            )
            .await?;
            CustomActionRepo::list_matching_for_wp(
                &state.0.pool,
                auth.org_id,
                &raw_wp,
                &role_ids,
                auth.is_admin,
            )
            .await?
            .into_iter()
            .map(CustomActionDto::from)
            .collect()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    Ok(Json(WorkPackageDetailResponse {
        work_package: WorkPackageDto::from(wp),
        pending_approval,
        relations,
        journals,
        attachments,
        watchers,
        available_custom_actions,
    }))
}

#[utoipa::path(
    patch, path = "/{id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = UpdateWorkPackageRequest,
    responses((status = 200, body = WorkPackageMutationResponse), (status = 403, body = openhelm_core::ErrorResponse), (status = 409, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn update_work_package(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateWorkPackageRequest>,
) -> ApiResult<Json<WorkPackageMutationResponse>> {
    let existing = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, perms) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        existing.project_id,
        Permission::EditWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    if let Some(target_pid) = req.project_id {
        if target_pid != existing.project_id {
            let (target_proj, _) = authorize_project_by_id(
                &state.0.pool,
                &auth,
                target_pid,
                Permission::AddWorkPackages,
            )
            .await?;
            require_module_enabled(&target_proj, EnabledModule::WorkPackageTracking)?;
        }
    }

    if let Some(new_assignee) = req.assigned_to_id {
        if new_assignee != existing.assigned_to_id
            && !auth.is_admin
            && !perms.contains(Permission::AssignWorkPackages)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Missing required permission: assign_work_packages".into(),
            )));
        }
    }

    let comment_is_internal = req.is_internal.unwrap_or(false);
    if comment_is_internal
        && req.comment.as_deref().is_some_and(|c| !c.trim().is_empty())
        && !auth.is_admin
        && !perms.contains(Permission::AddInternalComments)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: add_internal_comments".into(),
        )));
    }

    let role_ids = ProjectRbacRepo::effective_role_ids_with_public_fallback(
        &state.0.pool,
        auth.org_id,
        project.id,
        project.public,
        auth.user_id,
    )
    .await?;

    let outcome = WorkPackageRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        auth.user_id,
        auth.is_admin,
        &role_ids,
        UpdateWorkPackage {
            lock_version: req.lock_version,
            project_id: req.project_id,
            type_id: req.type_id,
            status_id: req.status_id,
            initiate_approval: req.initiate_approval,
            priority_id: req.priority_id,
            category_id: req.category_id,
            version_id: req.version_id,
            assigned_to_id: req.assigned_to_id,
            responsible_id: req.responsible_id,
            parent_id: req.parent_id,
            subject: req.subject,
            description: req.description,
            start_date: req.start_date,
            due_date: req.due_date,
            duration: req.duration,
            done_ratio: req.done_ratio,
            estimated_hours: req.estimated_hours,
            remaining_hours: req.remaining_hours,
            schedule_manually: req.schedule_manually,
            ignore_non_working_days: req.ignore_non_working_days,
            story_points: req.story_points,
            sprint_id: req.sprint_id,
            backlog_bucket_id: req.backlog_bucket_id,
            position: req.position,
            custom_data: req.custom_data,
            comment: req.comment,
            comment_is_internal,
        },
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
    delete, path = "/{id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 204), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_work_package(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let existing = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        existing.project_id,
        Permission::DeleteWorkPackages,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    WorkPackageRepo::delete_with_actor(&state.0.pool, auth.org_id, Some(auth.user_id), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/relations", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = Vec<WorkPackageRelationDto>))
)]
pub async fn list_relations(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<WorkPackageRelationDto>>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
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
    let rows = WorkPackageRelationRepo::list_for_wp(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(rows.into_iter().map(WorkPackageRelationDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/relations", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = CreateWorkPackageRelationRequest,
    responses((status = 201, body = WorkPackageRelationMutationResponse), (status = 409, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_relation(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<CreateWorkPackageRelationRequest>,
) -> ApiResult<(StatusCode, Json<WorkPackageRelationMutationResponse>)> {
    let from_wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (from_project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        from_wp.project_id,
        Permission::ManageWorkPackageRelations,
    )
    .await?;
    require_module_enabled(&from_project, EnabledModule::WorkPackageTracking)?;

    let to_wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, req.to_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (to_project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        to_wp.project_id,
        Permission::ViewWorkPackages,
    )
    .await?;
    require_module_enabled(&to_project, EnabledModule::WorkPackageTracking)?;

    let (created, cascaded) = WorkPackageRelationRepo::create_with_cascade(
        &state.0.pool,
        auth.org_id,
        Some(auth.user_id),
        CreateWorkPackageRelation {
            from_id: id,
            to_id: req.to_id,
            relation_type: req.relation_type,
            lag: req.lag,
            description: req.description,
        },
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(WorkPackageRelationMutationResponse {
            relation: WorkPackageRelationDto::from(created),
            cascaded_work_packages: cascaded.into_iter().map(WorkPackageDto::from).collect(),
        }),
    ))
}

#[utoipa::path(
    patch, path = "/{id}/relations/{relation_id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Work Package ID"),
        ("relation_id" = i64, Path, description = "Relation ID")
    ),
    request_body = UpdateWorkPackageRelationRequest,
    responses((status = 200, body = WorkPackageRelationMutationResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn update_relation(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, relation_id)): Path<(i64, i64)>,
    Json(req): Json<UpdateWorkPackageRelationRequest>,
) -> ApiResult<Json<WorkPackageRelationMutationResponse>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ManageWorkPackageRelations,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let (updated, cascaded) = WorkPackageRelationRepo::update_with_cascade(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        id,
        relation_id,
        req.lag,
        req.description,
    )
    .await?;

    Ok(Json(WorkPackageRelationMutationResponse {
        relation: WorkPackageRelationDto::from(updated),
        cascaded_work_packages: cascaded.into_iter().map(WorkPackageDto::from).collect(),
    }))
}

#[utoipa::path(
    delete, path = "/{id}/relations/{relation_id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Work Package ID"),
        ("relation_id" = i64, Path, description = "Relation ID")
    ),
    responses((status = 204))
)]
pub async fn delete_relation(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, relation_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ManageWorkPackageRelations,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    WorkPackageRelationRepo::delete_with_cascade(
        &state.0.pool,
        auth.org_id,
        Some(auth.user_id),
        id,
        relation_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/journals", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = Vec<JournalDto>))
)]
pub async fn list_journals(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<JournalDto>>> {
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

    let include_restricted = auth.is_admin || perms.contains(Permission::ViewInternalComments);
    let rows =
        JournalRepo::list_for_wp(&state.0.pool, auth.org_id, id, include_restricted).await?;
    Ok(Json(rows.into_iter().map(JournalDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/journals", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = CreateJournalRequest,
    responses((status = 201, body = JournalDto), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn create_journal(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<CreateJournalRequest>,
) -> ApiResult<(StatusCode, Json<JournalDto>)> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let required_perm = if req.is_internal {
        Permission::AddInternalComments
    } else {
        Permission::AddWorkPackageNotes
    };
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, wp.project_id, required_perm).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let created = JournalRepo::create_wp_comment(
        &state.0.pool,
        auth.org_id,
        id,
        auth.user_id,
        &req.notes,
        req.is_internal,
    )
    .await?;

    // Notify watchers & assignee, strictly never leaking restricted notes to users without ViewInternalComments
    let mut candidate_recipients = WatcherRepo::list_user_ids_for_wp(&state.0.pool, auth.org_id, id)
        .await?;
    if let Some(aid) = wp.assigned_to_id {
        if !candidate_recipients.contains(&aid) {
            candidate_recipients.push(aid);
        }
    }
    candidate_recipients.retain(|&uid| uid != auth.user_id);

    let mut notif_inputs = Vec::new();
    for rid in candidate_recipients {
        if req.is_internal {
            let is_rec_admin = openhelm_db::UserRepo::get_by_id(&state.0.pool, auth.org_id, rid)
                .await?
                .map(|u| u.admin)
                .unwrap_or(false);
            if !is_rec_admin {
                let rec_perms = ProjectRbacRepo::effective_permissions(
                    &state.0.pool,
                    auth.org_id,
                    project.id,
                    project.public,
                    rid,
                )
                .await?;
                if !rec_perms.contains(Permission::ViewInternalComments) {
                    continue;
                }
            }
        }
        notif_inputs.push(CreateNotification {
            recipient_id: rid,
            actor_id: Some(auth.user_id),
            resource_type: "WorkPackage".to_string(),
            resource_id: id,
            journal_id: Some(created.journal.id),
            reason: if req.is_internal {
                "internal_comment".to_string()
            } else {
                "commented".to_string()
            },
            payload: serde_json::json!({
                "work_package_id": id,
                "subject": wp.subject,
                "project_id": wp.project_id,
                "is_internal": req.is_internal,
            }),
        });
    }
    let saved_notifs =
        NotificationRepo::create_many(&state.0.pool, auth.org_id, &notif_inputs).await?;
    state.broadcast_notifications(&saved_notifs);

    Ok((StatusCode::CREATED, Json(JournalDto::from(created))))
}

#[utoipa::path(
    get, path = "/{id}/attachments", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = Vec<AttachmentDto>))
)]
pub async fn list_attachments(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<AttachmentDto>>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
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
    let rows =
        AttachmentRepo::list_for_container(&state.0.pool, auth.org_id, "WorkPackage", id).await?;
    Ok(Json(rows.into_iter().map(AttachmentDto::from).collect()))
}

pub(crate) fn sanitize_filename(raw: &str) -> String {
    let base = std::path::Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("attachment.bin");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "attachment.bin".to_string()
    } else {
        trimmed.chars().take(180).collect()
    }
}

pub(crate) async fn prune_empty_upload_dir(dir: &std::path::Path) {
    let _ = tokio::fs::remove_dir(dir).await;
    if let Some(wp_dir) = dir.parent() {
        let _ = tokio::fs::remove_dir(wp_dir).await;
        if let Some(org_dir) = wp_dir.parent() {
            let _ = tokio::fs::remove_dir(org_dir).await;
        }
    }
}

pub(crate) async fn save_multipart_attachment(
    state: &AppState,
    org_id: i64,
    author_id: i64,
    container_type: &str,
    container_id: i64,
    bucket_dir: &str,
    mut multipart: Multipart,
) -> ApiResult<AttachmentRow> {
    let mut description: Option<String> = None;
    let mut uploaded: Option<(String, String, PathBuf, i64, String, String)> = None;
    let max_bytes = state.0.config.max_attachment_bytes;
    let rel_dir = format!("{org_id}/{bucket_dir}/{container_id}");
    let full_dir = state.0.config.files_dir.join(&rel_dir);

    loop {
        let field_opt = match multipart.next_field().await {
            Ok(f) => f,
            Err(e) => {
                if let Some((_, _, ref prev_path, _, _, _)) = uploaded {
                    let _ = tokio::fs::remove_file(prev_path).await;
                }
                prune_empty_upload_dir(&full_dir).await;
                return Err(ApiError(CoreError::BadRequest(format!(
                    "Multipart error: {e}"
                ))));
            }
        };
        let Some(mut field) = field_opt else {
            break;
        };

        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "description" {
            let txt = match field.text().await {
                Ok(t) => t,
                Err(e) => {
                    if let Some((_, _, ref prev_path, _, _, _)) = uploaded {
                        let _ = tokio::fs::remove_file(prev_path).await;
                    }
                    prune_empty_upload_dir(&full_dir).await;
                    return Err(ApiError(CoreError::BadRequest(format!(
                        "Invalid description: {e}"
                    ))));
                }
            };
            description = Some(txt);
            continue;
        }
        if field_name != "file" {
            continue;
        }
        if uploaded.is_some() {
            if let Some((_, _, ref prev_path, _, _, _)) = uploaded {
                let _ = tokio::fs::remove_file(prev_path).await;
            }
            prune_empty_upload_dir(&full_dir).await;
            return Err(ApiError(CoreError::validation(
                "Duplicate 'file' field in multipart upload",
            )));
        }

        let original_name = field
            .file_name()
            .map(str::to_string)
            .unwrap_or_else(|| "attachment.bin".to_string());
        let safe_name = sanitize_filename(&original_name);
        let content_type = field
            .content_type()
            .map(str::to_string)
            .unwrap_or_else(|| "application/octet-stream".to_string());

        let disk_filename = format!("{}_{}", Uuid::new_v4().simple(), safe_name);
        let rel_path = format!("{rel_dir}/{disk_filename}");
        tokio::fs::create_dir_all(&full_dir)
            .await
            .map_err(|e| ApiError(CoreError::Internal(format!("File directory error: {e}"))))?;

        let tmp_path = full_dir.join(format!(".tmp_{disk_filename}"));
        let final_path = full_dir.join(&disk_filename);
        let mut file = match tokio::fs::File::create(&tmp_path).await {
            Ok(f) => f,
            Err(e) => {
                prune_empty_upload_dir(&full_dir).await;
                return Err(ApiError(CoreError::Internal(format!(
                    "File create error: {e}"
                ))));
            }
        };

        let mut hasher = Sha256::new();
        let mut total_bytes: usize = 0;

        loop {
            let chunk_opt = match field.chunk().await {
                Ok(c) => c,
                Err(e) => {
                    drop(file);
                    let _ = tokio::fs::remove_file(&tmp_path).await;
                    prune_empty_upload_dir(&full_dir).await;
                    return Err(ApiError(CoreError::BadRequest(format!(
                        "Upload chunk error: {e}"
                    ))));
                }
            };
            let Some(chunk) = chunk_opt else {
                break;
            };
            total_bytes = total_bytes.saturating_add(chunk.len());
            if total_bytes > max_bytes {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                prune_empty_upload_dir(&full_dir).await;
                return Err(ApiError(CoreError::validation(format!(
                    "Attachment exceeds max size of {max_bytes} bytes"
                ))));
            }
            hasher.update(&chunk);
            if let Err(e) = file.write_all(&chunk).await {
                drop(file);
                let _ = tokio::fs::remove_file(&tmp_path).await;
                prune_empty_upload_dir(&full_dir).await;
                return Err(ApiError(CoreError::Internal(format!(
                    "File write error: {e}"
                ))));
            }
        }
        if let Err(e) = file.flush().await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            prune_empty_upload_dir(&full_dir).await;
            return Err(ApiError(CoreError::Internal(format!(
                "File flush error: {e}"
            ))));
        }
        drop(file);

        if total_bytes == 0 {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            prune_empty_upload_dir(&full_dir).await;
            return Err(ApiError(CoreError::validation(
                "Attachment file must not be empty",
            )));
        }

        if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            prune_empty_upload_dir(&full_dir).await;
            return Err(ApiError(CoreError::Internal(format!(
                "File rename error: {e}"
            ))));
        }

        let digest = hex::encode(hasher.finalize());
        uploaded = Some((
            original_name,
            content_type,
            final_path,
            total_bytes as i64,
            digest,
            rel_path,
        ));
    }

    let (filename, content_type, final_path, filesize, sha256, rel_path) = uploaded
        .ok_or_else(|| ApiError(CoreError::validation("Multipart 'file' field is required")))?;

    match AttachmentRepo::create(
        &state.0.pool,
        org_id,
        CreateAttachment {
            container_type: container_type.to_string(),
            container_id,
            filename,
            disk_path: rel_path,
            content_type,
            filesize,
            sha256,
            description,
            author_id,
        },
    )
    .await
    {
        Ok(row) => Ok(row),
        Err(err) => {
            let _ = tokio::fs::remove_file(&final_path).await;
            prune_empty_upload_dir(&full_dir).await;
            Err(err.into())
        }
    }
}

#[utoipa::path(
    post, path = "/{id}/attachments", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 201, body = AttachmentDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn upload_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    multipart: Multipart,
) -> ApiResult<(StatusCode, Json<AttachmentDto>)> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::AddAttachments,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let created = save_multipart_attachment(
        &state,
        auth.org_id,
        auth.user_id,
        "WorkPackage",
        id,
        "wp",
        multipart,
    )
    .await?;

    Ok((StatusCode::CREATED, Json(AttachmentDto::from(created))))
}

#[utoipa::path(
    delete, path = "/{id}/attachments/{attachment_id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Work Package ID"),
        ("attachment_id" = i64, Path, description = "Attachment ID")
    ),
    responses((status = 204))
)]
pub async fn delete_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, attachment_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::DeleteAttachments,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let deleted = AttachmentRepo::delete_for_container(
        &state.0.pool,
        auth.org_id,
        "WorkPackage",
        id,
        attachment_id,
    )
    .await?;

    if let Some(path) = resolve_safe_attachment_path(&state.0.config.files_dir, &deleted.disk_path) {
        let _ = tokio::fs::remove_file(&path).await;
        if let Some(parent) = path.parent() {
            prune_empty_upload_dir(parent).await;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn resolve_safe_attachment_path(base_dir: &std::path::Path, rel_path: &str) -> Option<PathBuf> {
    let rel = std::path::Path::new(rel_path);
    if rel.is_absolute() {
        return None;
    }
    for comp in rel.components() {
        if !matches!(comp, Component::Normal(_)) {
            return None;
        }
    }
    Some(base_dir.join(rel))
}

#[utoipa::path(
    get, path = "/{id}/download", tag = "attachments", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Attachment ID")),
    responses((status = 200, description = "Download attachment bytes"), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn download_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(attachment_id): Path<i64>,
) -> ApiResult<Response> {
    let att = AttachmentRepo::get_by_id(&state.0.pool, auth.org_id, attachment_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "Attachment",
        }))?;

    if att.container_type == "WorkPackage" {
        let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, att.container_id)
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
    } else if att.container_type == "WikiPage" {
        let project_id =
            openhelm_db::WikiRepo::get_page_project_id(&state.0.pool, auth.org_id, att.container_id)
                .await?
                .ok_or(ApiError(CoreError::NotFound {
                    entity: "WikiPage",
                }))?;
        let (project, _) = authorize_project_by_id(
            &state.0.pool,
            &auth,
            project_id,
            Permission::ViewWikiPages,
        )
        .await?;
        require_module_enabled(&project, EnabledModule::Wiki)?;
    } else {
        return Err(ApiError(CoreError::NotFound {
            entity: "Attachment",
        }));
    }

    let path = resolve_safe_attachment_path(&state.0.config.files_dir, &att.disk_path)
        .ok_or(ApiError(CoreError::NotFound {
            entity: "Attachment",
        }))?;
    let file = tokio::fs::File::open(&path).await.map_err(|_| {
        ApiError(CoreError::NotFound {
            entity: "Attachment",
        })
    })?;
    let content_len = file.metadata().await.ok().map(|m| m.len());

    let _ = AttachmentRepo::increment_downloads(&state.0.pool, auth.org_id, attachment_id).await;

    let safe_disp_name = sanitize_filename(&att.filename);
    let content_type = HeaderValue::from_str(&att.content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{safe_disp_name}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));

    let stream = tokio_util::io::ReaderStream::new(file);
    let mut resp = (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        Body::from_stream(stream),
    )
        .into_response();
    if let Some(len) = content_len {
        if let Ok(val) = HeaderValue::from_str(&len.to_string()) {
            resp.headers_mut().insert(header::CONTENT_LENGTH, val);
        }
    }
    Ok(resp)
}

#[utoipa::path(
    get, path = "/{id}/watchers", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    responses((status = 200, body = Vec<WatcherDto>))
)]
pub async fn list_watchers(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<WatcherDto>>> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ViewWorkPackageWatchers,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    let rows = WatcherRepo::list_for_wp(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(rows.into_iter().map(WatcherDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/watchers", tag = "work-packages", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Work Package ID")),
    request_body = AddWatcherRequest,
    responses((status = 201, body = WatcherDto))
)]
pub async fn add_watcher(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<AddWatcherRequest>,
) -> ApiResult<(StatusCode, Json<WatcherDto>)> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ManageWorkPackageWatchers,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;

    let target_uid = req.user_id.unwrap_or(auth.user_id);
    let row = WatcherRepo::add_wp_watcher(&state.0.pool, auth.org_id, id, target_uid).await?;
    Ok((StatusCode::CREATED, Json(WatcherDto::from(row))))
}

#[utoipa::path(
    delete, path = "/{id}/watchers/{user_id}", tag = "work-packages", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Work Package ID"),
        ("user_id" = i64, Path, description = "Watcher User ID")
    ),
    responses((status = 204))
)]
pub async fn remove_watcher(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let wp = WorkPackageRepo::get_raw_by_id(&state.0.pool, auth.org_id, id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "WorkPackage",
        }))?;
    let (project, _) = authorize_project_by_id(
        &state.0.pool,
        &auth,
        wp.project_id,
        Permission::ManageWorkPackageWatchers,
    )
    .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    WatcherRepo::remove_wp_watcher(&state.0.pool, auth.org_id, id, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    let upload_router = OpenApiRouter::new()
        .routes(routes!(list_attachments, upload_attachment))
        .layer(DefaultBodyLimit::max(100 * 1024 * 1024));

    OpenApiRouter::new()
        .routes(routes!(list_work_packages, create_work_package))
        .routes(routes!(import_work_packages_csv))
        .routes(routes!(
            get_work_package,
            update_work_package,
            delete_work_package
        ))
        .routes(routes!(list_relations, create_relation))
        .routes(routes!(update_relation, delete_relation))
        .routes(routes!(list_journals, create_journal))
        .merge(upload_router)
        .routes(routes!(delete_attachment))
        .routes(routes!(list_watchers, add_watcher))
        .routes(routes!(remove_watcher))
}

pub fn project_scoped_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(
        list_project_work_packages,
        create_project_work_package
    ))
}

pub fn attachments_download_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(download_attachment))
}

// ---------- CSV import ----------

#[derive(Debug, Deserialize, ToSchema)]
pub struct ImportWorkPackagesCsvRequest {
    pub project_id: i64,
    /// CSV text with header row. Recognised columns: subject (required),
    /// description, start_date, due_date (YYYY-MM-DD), estimated_hours,
    /// story_points, done_ratio.
    pub csv: String,
}

/// Import work packages from CSV (e.g. exported from Excel/Jira).
/// Rows that fail are reported, not fatal to the whole import.
#[utoipa::path(post, path = "/import-csv", tag = "work-packages", security(("bearer_auth" = [])),
    request_body = ImportWorkPackagesCsvRequest,
    responses((status = 200, description = "Import report")))]
pub async fn import_work_packages_csv(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ImportWorkPackagesCsvRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut reader = csv::Reader::from_reader(req.csv.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| ApiError(CoreError::validation(format!("bad CSV header: {e}"))))?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let Some(subject_col) = col("subject") else {
        return Err(ApiError(CoreError::validation(
            "CSV must have a 'subject' column",
        )));
    };
    const MAX_IMPORT_ROWS: usize = 1_000;
    let mut created_ids = Vec::new();
    let mut errors = Vec::new();
    for (i, record) in reader.records().enumerate() {
        if i >= MAX_IMPORT_ROWS {
            return Err(ApiError(CoreError::validation(format!(
                "CSV import is capped at {MAX_IMPORT_ROWS} rows per request"
            ))));
        }
        let row_no = i + 2;
        let record = match record {
            Ok(r) => r,
            Err(e) => {
                errors.push(serde_json::json!({"row": row_no, "error": e.to_string()}));
                continue;
            }
        };
        let get = |name: &str| {
            col(name)
                .and_then(|c| record.get(c))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let subject = record
            .get(subject_col)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if subject.is_empty() {
            errors.push(serde_json::json!({"row": row_no, "error": "empty subject"}));
            continue;
        }
        let parse_date = |name: &str| {
            get(name).and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
        };
        let wp_req = CreateWorkPackageRequest {
            project_id: Some(req.project_id),
            type_id: None,
            status_id: None,
            priority_id: None,
            category_id: None,
            version_id: None,
            assigned_to_id: None,
            responsible_id: None,
            parent_id: None,
            subject,
            description: get("description"),
            start_date: parse_date("start_date"),
            due_date: parse_date("due_date"),
            duration: None,
            done_ratio: get("done_ratio").and_then(|s| s.parse().ok()),
            estimated_hours: get("estimated_hours").and_then(|s| s.parse().ok()),
            remaining_hours: None,
            schedule_manually: Some(true),
            ignore_non_working_days: None,
            story_points: get("story_points").and_then(|s| s.parse().ok()),
            sprint_id: None,
            backlog_bucket_id: None,
            position: None,
            custom_data: None,
        };
        match create_wp_internal(&state, &auth, req.project_id, wp_req).await {
            Ok((_, Json(dto))) => created_ids.push(dto.id),
            Err(e) => errors.push(
                serde_json::json!({"row": row_no, "error": format!("{e:?}")}),
            ),
        }
    }
    Ok(Json(serde_json::json!({
        "created": created_ids.len(),
        "created_ids": created_ids,
        "errors": errors,
    })))
}
