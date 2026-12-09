use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::CoreError;
use openhelm_db::{
    CreateGroup, GroupMemberRepo, GroupMemberUserRow, GroupRepo, GroupRow, GroupWithCountRow,
    PageParams, UpdateGroup,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct GroupDto {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: bool,
    pub parent_id: Option<i64>,
    pub member_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<GroupWithCountRow> for GroupDto {
    fn from(g: GroupWithCountRow) -> Self {
        Self {
            id: g.id,
            org_id: g.org_id,
            name: g.name,
            description: g.description,
            organizational_unit: g.organizational_unit,
            parent_id: g.parent_id,
            member_count: g.member_count,
            created_at: g.created_at,
            updated_at: g.updated_at,
        }
    }
}

impl From<GroupRow> for GroupDto {
    fn from(g: GroupRow) -> Self {
        Self {
            id: g.id,
            org_id: g.org_id,
            name: g.name,
            description: g.description,
            organizational_unit: g.organizational_unit,
            parent_id: g.parent_id,
            member_count: 0,
            created_at: g.created_at,
            updated_at: g.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedGroupsDto {
    pub items: Vec<GroupDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct ListGroupsQuery {
    pub q: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateGroupRequest {
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: Option<bool>,
    pub parent_id: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateGroupRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub description: Option<Option<String>>,
    pub organizational_unit: Option<bool>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub parent_id: Option<Option<i64>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GroupMemberDto {
    pub user_id: i64,
    pub org_id: i64,
    pub group_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub email: String,
    pub added_at: DateTime<Utc>,
}

impl From<GroupMemberUserRow> for GroupMemberDto {
    fn from(m: GroupMemberUserRow) -> Self {
        Self {
            user_id: m.user_id,
            org_id: m.org_id,
            group_id: m.group_id,
            login: m.login,
            firstname: m.firstname,
            lastname: m.lastname,
            email: m.mail,
            added_at: m.added_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddGroupMembersRequest {
    pub user_ids: Vec<i64>,
}

#[utoipa::path(
    get,
    path = "/groups",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    responses((status = 200, body = PagedGroupsDto))
)]
pub async fn list_groups(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Query(query): Query<ListGroupsQuery>,
) -> ApiResult<Json<PagedGroupsDto>> {
    let res = GroupRepo::list(
        &state.0.pool,
        admin.org_id,
        query.q.as_deref(),
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(50),
        },
    )
    .await?;

    Ok(Json(PagedGroupsDto {
        items: res.items.into_iter().map(GroupDto::from).collect(),
        total: res.total,
        page: res.page,
        page_size: res.page_size,
    }))
}

#[utoipa::path(
    post,
    path = "/groups",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    request_body = CreateGroupRequest,
    responses(
        (status = 201, body = GroupDto),
        (status = 409, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn create_group(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateGroupRequest>,
) -> ApiResult<(StatusCode, Json<GroupDto>)> {
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Group name must not be empty")));
    }
    let row = GroupRepo::create(
        &state.0.pool,
        admin.org_id,
        CreateGroup {
            name: req.name,
            description: req.description,
            organizational_unit: req.organizational_unit.unwrap_or(false),
            parent_id: req.parent_id,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(GroupDto::from(row))))
}

#[utoipa::path(
    patch,
    path = "/groups/{id}",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Group ID")),
    request_body = UpdateGroupRequest,
    responses(
        (status = 200, body = GroupDto),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn update_group(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateGroupRequest>,
) -> ApiResult<Json<GroupDto>> {
    let row = GroupRepo::update(
        &state.0.pool,
        admin.org_id,
        id,
        UpdateGroup {
            name: req.name,
            description: req.description,
            organizational_unit: req.organizational_unit,
            parent_id: req.parent_id,
        },
    )
    .await?;
    Ok(Json(GroupDto::from(row)))
}

#[utoipa::path(
    delete,
    path = "/groups/{id}",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Group ID")),
    responses(
        (status = 204, description = "Group deleted"),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn delete_group(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    GroupRepo::delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/groups/{id}/members",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Group ID")),
    responses(
        (status = 200, body = Vec<GroupMemberDto>),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn list_group_members(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<GroupMemberDto>>> {
    let rows = GroupMemberRepo::list_members(&state.0.pool, admin.org_id, id).await?;
    Ok(Json(rows.into_iter().map(GroupMemberDto::from).collect()))
}

#[utoipa::path(
    post,
    path = "/groups/{id}/members",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Group ID")),
    request_body = AddGroupMembersRequest,
    responses(
        (status = 200, body = Vec<GroupMemberDto>),
        (status = 404, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn add_group_members(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<AddGroupMembersRequest>,
) -> ApiResult<Json<Vec<GroupMemberDto>>> {
    let rows = GroupMemberRepo::add_members(&state.0.pool, admin.org_id, id, &req.user_ids).await?;
    Ok(Json(rows.into_iter().map(GroupMemberDto::from).collect()))
}

#[utoipa::path(
    delete,
    path = "/groups/{id}/members/{user_id}",
    tag = "admin-groups",
    security(("bearer_auth" = [])),
    params(
        ("id" = i64, Path, description = "Group ID"),
        ("user_id" = i64, Path, description = "User ID"),
    ),
    responses(
        (status = 204, description = "Member removed"),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn remove_group_member(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    GroupMemberRepo::remove_member(&state.0.pool, admin.org_id, id, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_groups, create_group))
        .routes(routes!(update_group, delete_group))
        .routes(routes!(list_group_members, add_group_members))
        .routes(routes!(remove_group_member))
}
