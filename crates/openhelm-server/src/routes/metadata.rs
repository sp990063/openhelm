use crate::error::ApiResult;
use crate::extractors::AuthUser;
use crate::routes::admin::groups::ListGroupsQuery;
use crate::routes::admin::metadata::{
    CustomFieldDto, ListGatesQuery, ListWorkflowsQuery, PriorityDto, RoleDto,
    WorkflowApprovalGateDto, WorkflowDto, WpStatusDto, WpTypeDto,
};
use crate::routes::admin::users::ListUsersQuery;
use crate::routes::projects::AssignableUserDto;
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::Json;
use openhelm_db::{
    CustomFieldRepo, GroupRepo, GroupWithCountRow, PageParams, PriorityRepo, ProjectRbacRepo,
    RoleRepo, UserFilter, UserRepo, UserRow, WorkflowApprovalGateRepo, WorkflowRepo, WpStatusRepo,
    WpTypeRepo,
};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct UserSummaryDto {
    pub id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub status: String,
}

impl From<UserRow> for UserSummaryDto {
    fn from(u: UserRow) -> Self {
        Self {
            id: u.id,
            login: u.login,
            firstname: u.firstname,
            lastname: u.lastname,
            status: u.status,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedUserSummariesDto {
    pub items: Vec<UserSummaryDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GroupSummaryDto {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: bool,
    pub parent_id: Option<i64>,
    pub member_count: i64,
}

impl From<GroupWithCountRow> for GroupSummaryDto {
    fn from(g: GroupWithCountRow) -> Self {
        Self {
            id: g.id,
            name: g.name,
            description: g.description,
            organizational_unit: g.organizational_unit,
            parent_id: g.parent_id,
            member_count: g.member_count,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedGroupSummariesDto {
    pub items: Vec<GroupSummaryDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[utoipa::path(
    get, path = "/types", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WpTypeDto>))
)]
pub async fn list_types(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<WpTypeDto>>> {
    let rows = WpTypeRepo::list(&state.0.pool, auth.org_id).await?;
    Ok(Json(rows.into_iter().map(WpTypeDto::from).collect()))
}

#[utoipa::path(
    get, path = "/statuses", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WpStatusDto>))
)]
pub async fn list_statuses(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<WpStatusDto>>> {
    let rows = WpStatusRepo::list(&state.0.pool, auth.org_id).await?;
    Ok(Json(rows.into_iter().map(WpStatusDto::from).collect()))
}

#[utoipa::path(
    get, path = "/priorities", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<PriorityDto>))
)]
pub async fn list_priorities(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<PriorityDto>>> {
    let rows = PriorityRepo::list(&state.0.pool, auth.org_id, false).await?;
    Ok(Json(rows.into_iter().map(PriorityDto::from).collect()))
}

#[utoipa::path(
    get, path = "/custom-fields", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<CustomFieldDto>))
)]
pub async fn list_custom_fields(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<CustomFieldDto>>> {
    let rows = CustomFieldRepo::list(&state.0.pool, auth.org_id, None).await?;
    Ok(Json(rows.into_iter().map(CustomFieldDto::from).collect()))
}

#[utoipa::path(
    get, path = "/roles", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<RoleDto>))
)]
pub async fn list_roles(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<RoleDto>>> {
    let rows = RoleRepo::list(&state.0.pool, auth.org_id).await?;
    Ok(Json(rows.into_iter().map(RoleDto::from).collect()))
}

#[utoipa::path(
    get, path = "/workflows", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WorkflowDto>))
)]
pub async fn list_workflows(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListWorkflowsQuery>,
) -> ApiResult<Json<Vec<WorkflowDto>>> {
    let rows = WorkflowRepo::list(
        &state.0.pool,
        auth.org_id,
        openhelm_db::WorkflowFilter {
            type_id: query.type_id,
            role_id: query.role_id,
        },
    )
    .await?;
    Ok(Json(rows.into_iter().map(WorkflowDto::from).collect()))
}

#[utoipa::path(
    get, path = "/workflow-approval-gates", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<WorkflowApprovalGateDto>))
)]
pub async fn list_approval_gates(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListGatesQuery>,
) -> ApiResult<Json<Vec<WorkflowApprovalGateDto>>> {
    let rows = WorkflowApprovalGateRepo::list(&state.0.pool, auth.org_id, query.type_id).await?;
    Ok(Json(
        rows.into_iter()
            .map(WorkflowApprovalGateDto::from)
            .collect(),
    ))
}

#[utoipa::path(
    get, path = "/users", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = PagedUserSummariesDto))
)]
pub async fn list_users_directory(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListUsersQuery>,
) -> ApiResult<Json<PagedUserSummariesDto>> {
    let res = UserRepo::list(
        &state.0.pool,
        auth.org_id,
        UserFilter {
            q: query.q,
            status: query.status,
            search_mail: Some(false),
        },
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(100).clamp(1, 200),
        },
    )
    .await?;

    Ok(Json(PagedUserSummariesDto {
        items: res.items.into_iter().map(UserSummaryDto::from).collect(),
        total: res.total,
        page: res.page,
        page_size: res.page_size,
    }))
}

#[utoipa::path(
    get, path = "/groups", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = PagedGroupSummariesDto))
)]
pub async fn list_groups_directory(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListGroupsQuery>,
) -> ApiResult<Json<PagedGroupSummariesDto>> {
    let res = GroupRepo::list(
        &state.0.pool,
        auth.org_id,
        query.q.as_deref(),
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(100).clamp(1, 200),
        },
    )
    .await?;

    Ok(Json(PagedGroupSummariesDto {
        items: res.items.into_iter().map(GroupSummaryDto::from).collect(),
        total: res.total,
        page: res.page,
        page_size: res.page_size,
    }))
}

#[utoipa::path(
    get, path = "/assignable-users", tag = "metadata", security(("bearer_auth" = [])),
    responses((status = 200, body = Vec<AssignableUserDto>))
)]
pub async fn list_global_assignable_users(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<AssignableUserDto>>> {
    let rows = ProjectRbacRepo::list_assignable_users_global(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        auth.is_admin,
        &["work_package_tracking", "team_planner"],
    )
    .await?;
    Ok(Json(rows.into_iter().map(AssignableUserDto::from).collect()))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_types))
        .routes(routes!(list_statuses))
        .routes(routes!(list_priorities))
        .routes(routes!(list_custom_fields))
        .routes(routes!(list_roles))
        .routes(routes!(list_workflows))
        .routes(routes!(list_approval_gates))
        .routes(routes!(list_users_directory))
        .routes(routes!(list_groups_directory))
        .routes(routes!(list_global_assignable_users))
}
