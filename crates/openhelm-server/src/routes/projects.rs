use crate::error::{ApiError, ApiResult};
use crate::extractors::{
    authorize_project, authorize_project_by_id, AuthUser,
};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{CoreError, EnabledModule, Permission};
use openhelm_db::{
    AssignableUserRow, CategoryRepo, CategoryRow, CreateProject, CreateVersion, ProjectListFilter,
    ProjectMembershipRepo, ProjectMembershipRoleSummary, ProjectMembershipView, ProjectRbacRepo,
    ProjectRepo, ProjectRow, ProjectSupervisorOverrideRepo, ProjectSupervisorOverrideViewRow,
    UpdateProject, UpdateVersion, VersionRepo, VersionRow,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectDto {
    pub id: i64,
    pub org_id: i64,
    pub identifier: String,
    pub name: String,
    pub description: Option<String>,
    pub public: bool,
    pub active: bool,
    pub parent_id: Option<i64>,
    pub path: String,
    pub status_code: Option<String>,
    pub status_explanation: Option<String>,
    pub enabled_modules: Vec<String>,
    pub custom_data: serde_json::Value,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ProjectRow> for ProjectDto {
    fn from(p: ProjectRow) -> Self {
        Self {
            id: p.id,
            org_id: p.org_id,
            identifier: p.identifier,
            name: p.name,
            description: p.description,
            public: p.public,
            active: p.active,
            parent_id: p.parent_id,
            path: p.path,
            status_code: p.status_code,
            status_explanation: p.status_explanation,
            enabled_modules: p.enabled_modules,
            custom_data: p.custom_data,
            settings: p.settings,
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListProjectsQuery {
    pub parent_id: Option<i64>,
    pub ancestor_id: Option<i64>,
    pub active: Option<bool>,
    pub q: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateProjectRequest {
    pub identifier: String,
    pub name: String,
    pub description: Option<String>,
    pub public: Option<bool>,
    pub active: Option<bool>,
    pub parent_id: Option<i64>,
    pub status_code: Option<String>,
    pub status_explanation: Option<String>,
    pub enabled_modules: Option<Vec<String>>,
    pub custom_data: Option<serde_json::Value>,
    pub settings: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProjectRequest {
    pub identifier: Option<String>,
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub description: Option<Option<String>>,
    pub public: Option<bool>,
    pub active: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub parent_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub status_code: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub status_explanation: Option<Option<String>>,
    pub enabled_modules: Option<Vec<String>>,
    pub custom_data: Option<serde_json::Value>,
    pub settings: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectModulesDto {
    pub project_id: i64,
    pub enabled_modules: Vec<String>,
    pub available_modules: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProjectModulesRequest {
    pub enabled_modules: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectMembershipRoleDto {
    pub role_id: i64,
    pub role_name: String,
}

impl From<ProjectMembershipRoleSummary> for ProjectMembershipRoleDto {
    fn from(r: ProjectMembershipRoleSummary) -> Self {
        Self {
            role_id: r.role_id,
            role_name: r.role_name,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectMembershipDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub user_id: Option<i64>,
    pub user_login: Option<String>,
    pub user_name: Option<String>,
    pub group_id: Option<i64>,
    pub group_name: Option<String>,
    pub roles: Vec<ProjectMembershipRoleDto>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ProjectMembershipView> for ProjectMembershipDto {
    fn from(m: ProjectMembershipView) -> Self {
        Self {
            id: m.id,
            org_id: m.org_id,
            project_id: m.project_id,
            user_id: m.user_id,
            user_login: m.user_login,
            user_name: m.user_name,
            group_id: m.group_id,
            group_name: m.group_name,
            roles: m.roles.into_iter().map(ProjectMembershipRoleDto::from).collect(),
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateProjectMembershipRequest {
    pub user_id: Option<i64>,
    pub group_id: Option<i64>,
    pub role_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProjectMembershipRequest {
    pub role_ids: Vec<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProjectSupervisorOverrideDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub user_id: i64,
    pub user_login: String,
    pub supervisor_user_id: i64,
    pub supervisor_login: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ProjectSupervisorOverrideViewRow> for ProjectSupervisorOverrideDto {
    fn from(r: ProjectSupervisorOverrideViewRow) -> Self {
        Self {
            id: r.id,
            org_id: r.org_id,
            project_id: r.project_id,
            user_id: r.user_id,
            user_login: r.user_login,
            supervisor_user_id: r.supervisor_user_id,
            supervisor_login: r.supervisor_login,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpsertProjectSupervisorOverrideRequest {
    pub user_id: i64,
    pub supervisor_user_id: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VersionDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub effective_date: Option<NaiveDate>,
    pub status: String,
    pub sharing: String,
    pub wiki_page_title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<VersionRow> for VersionDto {
    fn from(v: VersionRow) -> Self {
        Self {
            id: v.id,
            org_id: v.org_id,
            project_id: v.project_id,
            name: v.name,
            description: v.description,
            start_date: v.start_date,
            effective_date: v.effective_date,
            status: v.status,
            sharing: v.sharing,
            wiki_page_title: v.wiki_page_title,
            created_at: v.created_at,
            updated_at: v.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateVersionRequest {
    pub name: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub effective_date: Option<NaiveDate>,
    pub status: Option<String>,
    pub sharing: Option<String>,
    pub wiki_page_title: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateVersionRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub start_date: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub effective_date: Option<Option<NaiveDate>>,
    pub status: Option<String>,
    pub sharing: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub wiki_page_title: Option<Option<String>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CategoryDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub assigned_to_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<CategoryRow> for CategoryDto {
    fn from(c: CategoryRow) -> Self {
        Self {
            id: c.id,
            org_id: c.org_id,
            project_id: c.project_id,
            name: c.name,
            assigned_to_id: c.assigned_to_id,
            created_at: c.created_at,
            updated_at: c.updated_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCategoryRequest {
    pub name: String,
    pub assigned_to_id: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateCategoryRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub assigned_to_id: Option<Option<i64>>,
}

#[utoipa::path(
    get, path = "", tag = "projects", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<ProjectDto>))
)]
pub async fn list_projects(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListProjectsQuery>,
) -> ApiResult<Json<Vec<ProjectDto>>> {
    let rows = ProjectRepo::list(
        &state.0.pool,
        auth.org_id,
        Some(auth.user_id),
        auth.is_admin,
        ProjectListFilter {
            parent_id: q.parent_id,
            ancestor_id: q.ancestor_id,
            active: q.active,
            q: q.q,
        },
    )
    .await?;
    Ok(Json(rows.into_iter().map(ProjectDto::from).collect()))
}

#[utoipa::path(
    post, path = "", tag = "projects", security(("bearer_auth" = [])),
    request_body = CreateProjectRequest,
    responses((status = 201, body = ProjectDto), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateProjectRequest>,
) -> ApiResult<(StatusCode, Json<ProjectDto>)> {
    if !auth.is_admin {
        if let Some(pid) = req.parent_id {
            let _ = authorize_project_by_id(&state.0.pool, &auth, pid, Permission::EditProject).await?;
        } else {
            return Err(ApiError(CoreError::Forbidden(
                "Administrator privileges required to create top-level projects".into(),
            )));
        }
    }

    let created = ProjectRepo::create(
        &state.0.pool,
        auth.org_id,
        CreateProject {
            identifier: req.identifier,
            name: req.name,
            description: req.description,
            public: req.public.unwrap_or(false),
            active: req.active.unwrap_or(true),
            parent_id: req.parent_id,
            status_code: req.status_code,
            status_explanation: req.status_explanation,
            enabled_modules: req.enabled_modules,
            custom_data: req.custom_data.unwrap_or_else(|| serde_json::json!({})),
            settings: req.settings.unwrap_or_else(|| serde_json::json!({})),
        },
    )
    .await?;

    Ok((StatusCode::CREATED, Json(ProjectDto::from(created))))
}

#[utoipa::path(
    get, path = "/{id_or_identifier}", tag = "projects", security(("bearer_auth" = [])),
    params(("id_or_identifier" = String, Path, description = "Project ID or identifier")),
    responses((status = 200, body = ProjectDto), (status = 403, body = openhelm_core::ErrorResponse), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn get_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_or_identifier): Path<String>,
) -> ApiResult<Json<ProjectDto>> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id_or_identifier, Permission::ViewProject).await?;
    Ok(Json(ProjectDto::from(project)))
}

#[utoipa::path(
    patch, path = "/{id_or_identifier}", tag = "projects", security(("bearer_auth" = [])),
    params(("id_or_identifier" = String, Path, description = "Project ID or identifier")),
    request_body = UpdateProjectRequest,
    responses((status = 200, body = ProjectDto), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn update_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_or_identifier): Path<String>,
    Json(req): Json<UpdateProjectRequest>,
) -> ApiResult<Json<ProjectDto>> {
    let (project, perms) =
        authorize_project(&state.0.pool, &auth, &id_or_identifier, Permission::EditProject).await?;
    if req.enabled_modules.is_some()
        && !auth.is_admin
        && !perms.contains(Permission::SelectProjectModules)
    {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: select_project_modules".into(),
        )));
    }
    if let Some(Some(new_parent_id)) = req.parent_id {
        if !auth.is_admin {
            let _ = authorize_project_by_id(
                &state.0.pool,
                &auth,
                new_parent_id,
                Permission::EditProject,
            )
            .await?;
        }
    }

    let updated = ProjectRepo::update(
        &state.0.pool,
        auth.org_id,
        project.id,
        UpdateProject {
            identifier: req.identifier,
            name: req.name,
            description: req.description,
            public: req.public,
            active: req.active,
            parent_id: req.parent_id,
            status_code: req.status_code,
            status_explanation: req.status_explanation,
            enabled_modules: req.enabled_modules,
            custom_data: req.custom_data,
            settings: req.settings,
        },
    )
    .await?;

    Ok(Json(ProjectDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id_or_identifier}", tag = "projects", security(("bearer_auth" = [])),
    params(("id_or_identifier" = String, Path, description = "Project ID or identifier")),
    responses((status = 204), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn delete_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_or_identifier): Path<String>,
) -> ApiResult<StatusCode> {
    let (project, _) =
        authorize_project(&state.0.pool, &auth, &id_or_identifier, Permission::EditProject).await?;
    ProjectRepo::delete(&state.0.pool, auth.org_id, project.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/modules", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = ProjectModulesDto))
)]
pub async fn get_project_modules(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<ProjectModulesDto>> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    Ok(Json(ProjectModulesDto {
        project_id: project.id,
        enabled_modules: project.enabled_modules,
        available_modules: EnabledModule::all()
            .iter()
            .map(|m| m.as_str().to_string())
            .collect(),
    }))
}

#[utoipa::path(
    put, path = "/{id}/modules", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = UpdateProjectModulesRequest,
    responses((status = 200, body = ProjectModulesDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn update_project_modules(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateProjectModulesRequest>,
) -> ApiResult<Json<ProjectModulesDto>> {
    let _ = authorize_project_by_id(
        &state.0.pool,
        &auth,
        id,
        Permission::SelectProjectModules,
    )
    .await?;
    let updated = ProjectRepo::update_modules(&state.0.pool, auth.org_id, id, &req.enabled_modules)
        .await?;
    Ok(Json(ProjectModulesDto {
        project_id: updated.id,
        enabled_modules: updated.enabled_modules,
        available_modules: EnabledModule::all()
            .iter()
            .map(|m| m.as_str().to_string())
            .collect(),
    }))
}

#[utoipa::path(
    get, path = "/{id}/memberships", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = Vec<ProjectMembershipDto>))
)]
pub async fn list_project_memberships(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<ProjectMembershipDto>>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    let rows = ProjectMembershipRepo::list_for_project(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(rows.into_iter().map(ProjectMembershipDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/memberships", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateProjectMembershipRequest,
    responses((status = 201, body = ProjectMembershipDto), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_project_membership(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<CreateProjectMembershipRequest>,
) -> ApiResult<(StatusCode, Json<ProjectMembershipDto>)> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageMembers).await?;
    let created = ProjectMembershipRepo::create(
        &state.0.pool,
        auth.org_id,
        id,
        req.user_id,
        req.group_id,
        &req.role_ids,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(ProjectMembershipDto::from(created))))
}

#[utoipa::path(
    patch, path = "/{id}/memberships/{membership_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("membership_id" = i64, Path, description = "Membership ID")
    ),
    request_body = UpdateProjectMembershipRequest,
    responses((status = 200, body = ProjectMembershipDto))
)]
pub async fn update_project_membership(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, membership_id)): Path<(i64, i64)>,
    Json(req): Json<UpdateProjectMembershipRequest>,
) -> ApiResult<Json<ProjectMembershipDto>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageMembers).await?;
    let updated = ProjectMembershipRepo::update_roles(
        &state.0.pool,
        auth.org_id,
        id,
        membership_id,
        &req.role_ids,
    )
    .await?;
    Ok(Json(ProjectMembershipDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id}/memberships/{membership_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("membership_id" = i64, Path, description = "Membership ID")
    ),
    responses((status = 204))
)]
pub async fn delete_project_membership(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, membership_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageMembers).await?;
    ProjectMembershipRepo::delete(&state.0.pool, auth.org_id, id, membership_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/supervisor-overrides", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = Vec<ProjectSupervisorOverrideDto>))
)]
pub async fn list_supervisor_overrides(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<ProjectSupervisorOverrideDto>>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    let rows = ProjectSupervisorOverrideRepo::list(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(
        rows.into_iter()
            .map(ProjectSupervisorOverrideDto::from)
            .collect(),
    ))
}

#[utoipa::path(
    put, path = "/{id}/supervisor-overrides", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = UpsertProjectSupervisorOverrideRequest,
    responses((status = 200, body = ProjectSupervisorOverrideDto))
)]
pub async fn upsert_supervisor_override(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpsertProjectSupervisorOverrideRequest>,
) -> ApiResult<Json<ProjectSupervisorOverrideDto>> {
    let _ = authorize_project_by_id(
        &state.0.pool,
        &auth,
        id,
        Permission::ManageProjectSupervisors,
    )
    .await?;
    let row = ProjectSupervisorOverrideRepo::upsert(
        &state.0.pool,
        auth.org_id,
        id,
        req.user_id,
        req.supervisor_user_id,
    )
    .await?;
    Ok(Json(ProjectSupervisorOverrideDto::from(row)))
}

#[utoipa::path(
    delete, path = "/{id}/supervisor-overrides/{user_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("user_id" = i64, Path, description = "Member User ID")
    ),
    responses((status = 204))
)]
pub async fn delete_supervisor_override(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let _ = authorize_project_by_id(
        &state.0.pool,
        &auth,
        id,
        Permission::ManageProjectSupervisors,
    )
    .await?;
    ProjectSupervisorOverrideRepo::delete_by_user(&state.0.pool, auth.org_id, id, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/versions", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = Vec<VersionDto>))
)]
pub async fn list_versions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<VersionDto>>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    let rows = VersionRepo::list_for_project(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(rows.into_iter().map(VersionDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/versions", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateVersionRequest,
    responses((status = 201, body = VersionDto))
)]
pub async fn create_version(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<CreateVersionRequest>,
) -> ApiResult<(StatusCode, Json<VersionDto>)> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageVersions).await?;
    let row = VersionRepo::create(
        &state.0.pool,
        auth.org_id,
        id,
        CreateVersion {
            name: req.name,
            description: req.description,
            start_date: req.start_date,
            effective_date: req.effective_date,
            status: req.status.unwrap_or_else(|| "open".to_string()),
            sharing: req.sharing.unwrap_or_else(|| "none".to_string()),
            wiki_page_title: req.wiki_page_title,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(VersionDto::from(row))))
}

#[utoipa::path(
    patch, path = "/{id}/versions/{version_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("version_id" = i64, Path, description = "Version ID")
    ),
    request_body = UpdateVersionRequest,
    responses((status = 200, body = VersionDto))
)]
pub async fn update_version(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, version_id)): Path<(i64, i64)>,
    Json(req): Json<UpdateVersionRequest>,
) -> ApiResult<Json<VersionDto>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageVersions).await?;
    let row = VersionRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        version_id,
        UpdateVersion {
            name: req.name,
            description: req.description,
            start_date: req.start_date,
            effective_date: req.effective_date,
            status: req.status,
            sharing: req.sharing,
            wiki_page_title: req.wiki_page_title,
        },
    )
    .await?;
    Ok(Json(VersionDto::from(row)))
}

#[utoipa::path(
    delete, path = "/{id}/versions/{version_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("version_id" = i64, Path, description = "Version ID")
    ),
    responses((status = 204))
)]
pub async fn delete_version(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, version_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageVersions).await?;
    VersionRepo::delete(&state.0.pool, auth.org_id, id, version_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get, path = "/{id}/categories", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = Vec<CategoryDto>))
)]
pub async fn list_categories(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<CategoryDto>>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    let rows = CategoryRepo::list_for_project(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(rows.into_iter().map(CategoryDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/categories", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateCategoryRequest,
    responses((status = 201, body = CategoryDto))
)]
pub async fn create_category(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<CreateCategoryRequest>,
) -> ApiResult<(StatusCode, Json<CategoryDto>)> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageCategories).await?;
    let row = CategoryRepo::create(&state.0.pool, auth.org_id, id, &req.name, req.assigned_to_id)
        .await?;
    Ok((StatusCode::CREATED, Json(CategoryDto::from(row))))
}

#[utoipa::path(
    patch, path = "/{id}/categories/{category_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("category_id" = i64, Path, description = "Category ID")
    ),
    request_body = UpdateCategoryRequest,
    responses((status = 200, body = CategoryDto))
)]
pub async fn update_category(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, category_id)): Path<(i64, i64)>,
    Json(req): Json<UpdateCategoryRequest>,
) -> ApiResult<Json<CategoryDto>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageCategories).await?;
    let row = CategoryRepo::update(
        &state.0.pool,
        auth.org_id,
        id,
        category_id,
        req.name.as_deref(),
        req.assigned_to_id,
    )
    .await?;
    Ok(Json(CategoryDto::from(row)))
}

#[utoipa::path(
    delete, path = "/{id}/categories/{category_id}", tag = "projects", security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Project ID"),
        ("category_id" = i64, Path, description = "Category ID")
    ),
    responses((status = 204))
)]
pub async fn delete_category(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, category_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ManageCategories).await?;
    CategoryRepo::delete(&state.0.pool, auth.org_id, id, category_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AssignableUserDto {
    pub id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub name: String,
}

impl From<AssignableUserRow> for AssignableUserDto {
    fn from(u: AssignableUserRow) -> Self {
        Self {
            id: u.id,
            login: u.login,
            firstname: u.firstname,
            lastname: u.lastname,
            name: u.name,
        }
    }
}

#[utoipa::path(
    get, path = "/{id}/assignable-users", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = Vec<AssignableUserDto>))
)]
pub async fn list_project_assignable_users(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<AssignableUserDto>>> {
    let _ = authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    let rows = ProjectRbacRepo::list_assignable_users(&state.0.pool, auth.org_id, id).await?;
    Ok(Json(rows.into_iter().map(AssignableUserDto::from).collect()))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MyProjectPermissionsDto {
    pub project_id: i64,
    pub is_admin: bool,
    pub permissions: Vec<String>,
}

#[utoipa::path(
    get, path = "/{id}/my-permissions", tag = "projects", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = MyProjectPermissionsDto), (status = 403, body = openhelm_core::ErrorResponse), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn get_my_project_permissions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<MyProjectPermissionsDto>> {
    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, id, Permission::ViewProject).await?;
    let mut permissions: Vec<String> = Permission::all()
        .iter()
        .copied()
        .filter(|p| perms.contains(*p))
        .map(|p| p.as_str().to_string())
        .collect();
    permissions.sort();
    Ok(Json(MyProjectPermissionsDto {
        project_id: project.id,
        is_admin: auth.is_admin,
        permissions,
    }))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_projects, create_project))
        .routes(routes!(get_project, update_project, delete_project))
        .routes(routes!(get_my_project_permissions))
        .routes(routes!(list_project_assignable_users))
        .routes(routes!(get_project_modules, update_project_modules))
        .routes(routes!(list_project_memberships, create_project_membership))
        .routes(routes!(
            update_project_membership,
            delete_project_membership
        ))
        .routes(routes!(
            list_supervisor_overrides,
            upsert_supervisor_override
        ))
        .routes(routes!(delete_supervisor_override))
        .routes(routes!(list_versions, create_version))
        .routes(routes!(update_version, delete_version))
        .routes(routes!(list_categories, create_category))
        .routes(routes!(update_category, delete_category))
}
