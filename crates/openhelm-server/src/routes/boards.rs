use crate::error::{ApiError, ApiResult};
use crate::extractors::{authorize_project_by_id, require_module_enabled, AuthUser};
use crate::routes::work_packages::WorkPackageDto;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_core::{BoardMode, CoreError, EnabledModule, Permission};
use openhelm_db::{
    BoardCardRow, BoardColumnHydrated, BoardColumnRow, BoardDetailHydrated, BoardRepo,
    BoardSummaryRow, CreateBoard, CreateBoardColumn, MoveBoardCardInput, UpdateBoard,
    UpdateBoardColumn,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct BoardSummaryDto {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub sprint_id: Option<i64>,
    pub name: String,
    pub board_mode: String,
    pub custom_field_id: Option<i64>,
    pub custom_field_name: Option<String>,
    pub custom_field_key: Option<String>,
    pub filters: serde_json::Value,
    pub options: serde_json::Value,
    pub position: i32,
    pub column_count: i64,
    pub card_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<BoardSummaryRow> for BoardSummaryDto {
    fn from(b: BoardSummaryRow) -> Self {
        Self {
            id: b.id,
            org_id: b.org_id,
            project_id: b.project_id,
            project_identifier: b.project_identifier,
            project_name: b.project_name,
            sprint_id: b.sprint_id,
            name: b.name,
            board_mode: b.board_mode,
            custom_field_id: b.custom_field_id,
            custom_field_name: b.custom_field_name,
            custom_field_key: b.custom_field_key,
            filters: b.filters,
            options: b.options,
            position: b.position,
            column_count: b.column_count,
            card_count: b.card_count,
            created_at: b.created_at,
            updated_at: b.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BoardCardDto {
    pub work_package_id: i64,
    pub column_id: i64,
    pub position: i32,
    pub has_pending_approval: bool,
    pub work_package: WorkPackageDto,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BoardColumnDto {
    pub id: i64,
    pub org_id: i64,
    pub board_id: i64,
    pub name: String,
    pub match_value: Option<serde_json::Value>,
    pub color: Option<String>,
    pub position: i32,
    pub wip_limit: Option<i32>,
    pub cards: Vec<BoardCardDto>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<BoardColumnRow> for BoardColumnDto {
    fn from(c: BoardColumnRow) -> Self {
        Self {
            id: c.id,
            org_id: c.org_id,
            board_id: c.board_id,
            name: c.name,
            match_value: c.match_value,
            color: c.color,
            position: c.position,
            wip_limit: c.wip_limit,
            cards: Vec::new(),
            created_at: c.created_at,
            updated_at: c.updated_at,
        }
    }
}

impl From<BoardColumnHydrated> for BoardColumnDto {
    fn from(h: BoardColumnHydrated) -> Self {
        let mut dto = BoardColumnDto::from(h.column);
        dto.cards = h
            .cards
            .into_iter()
            .map(|c| BoardCardDto {
                work_package_id: c.work_package.id,
                column_id: c.column_id,
                position: c.position,
                has_pending_approval: c.has_pending_approval,
                work_package: WorkPackageDto::from(c.work_package),
            })
            .collect();
        dto
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BoardDetailDto {
    #[serde(flatten)]
    pub board: BoardSummaryDto,
    pub columns: Vec<BoardColumnDto>,
}

impl From<BoardDetailHydrated> for BoardDetailDto {
    fn from(d: BoardDetailHydrated) -> Self {
        Self {
            board: BoardSummaryDto::from(d.board),
            columns: d.columns.into_iter().map(BoardColumnDto::from).collect(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BoardCardPlacementDto {
    pub id: i64,
    pub org_id: i64,
    pub board_id: i64,
    pub column_id: Option<i64>,
    pub work_package_id: i64,
    pub position: i32,
}

impl From<BoardCardRow> for BoardCardPlacementDto {
    fn from(c: BoardCardRow) -> Self {
        Self {
            id: c.id,
            org_id: c.org_id,
            board_id: c.board_id,
            column_id: c.column_id,
            work_package_id: c.work_package_id,
            position: c.position,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateBoardColumnInput {
    pub name: String,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub match_value: Option<Option<serde_json::Value>>,
    pub color: Option<String>,
    pub position: Option<i32>,
    pub wip_limit: Option<i32>,
}

fn flatten_column_match_value(
    raw: Option<Option<serde_json::Value>>,
) -> Option<serde_json::Value> {
    match raw {
        None => None,
        Some(None) => Some(serde_json::Value::Null),
        Some(Some(v)) => Some(v),
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateBoardRequest {
    pub name: String,
    #[serde(alias = "board_type")]
    pub board_mode: String,
    pub custom_field_id: Option<i64>,
    pub sprint_id: Option<i64>,
    pub filters: Option<serde_json::Value>,
    pub options: Option<serde_json::Value>,
    pub columns: Option<Vec<CreateBoardColumnInput>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateBoardRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub sprint_id: Option<Option<i64>>,
    pub filters: Option<serde_json::Value>,
    pub options: Option<serde_json::Value>,
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateBoardColumnRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::routes::deserialize_double_option")]
    pub wip_limit: Option<Option<i32>>,
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReorderBoardColumnsRequest {
    pub column_ids: Vec<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AddBoardCardRequest {
    pub column_id: i64,
    pub work_package_id: i64,
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MoveBoardCardRequest {
    pub work_package_id: i64,
    pub target_column_id: i64,
    pub target_position: Option<i32>,
    pub lock_version: Option<i32>,
    pub initiate_approval: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MoveBoardCardResponse {
    pub board_id: i64,
    pub column_id: i64,
    pub position: i32,
    pub work_package: WorkPackageDto,
    pub approval_locked_initiated: bool,
}

#[utoipa::path(
    get, path = "", tag = "boards", security(("bearer_auth" = [])),
    responses((status = 200, body = [BoardSummaryDto]))
)]
pub async fn list_all_boards(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<BoardSummaryDto>>> {
    let rows = BoardRepo::list_visible_global(&state.0.pool, auth.org_id, auth.user_id, auth.is_admin)
        .await?;
    Ok(Json(rows.into_iter().map(BoardSummaryDto::from).collect()))
}

#[utoipa::path(
    get, path = "/{id}/boards", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    responses((status = 200, body = [BoardSummaryDto]), (status = 403, body = openhelm_core::ErrorResponse))
)]
pub async fn list_project_boards(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<BoardSummaryDto>>> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ViewWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let rows = BoardRepo::list_for_project(&state.0.pool, auth.org_id, project_id).await?;
    Ok(Json(rows.into_iter().map(BoardSummaryDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/boards", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Project ID")),
    request_body = CreateBoardRequest,
    responses((status = 201, body = BoardSummaryDto), (status = 403, body = openhelm_core::ErrorResponse), (status = 422, body = openhelm_core::ErrorResponse))
)]
pub async fn create_board(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<i64>,
    Json(req): Json<CreateBoardRequest>,
) -> ApiResult<(StatusCode, Json<BoardSummaryDto>)> {
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let board_mode = BoardMode::try_from(req.board_mode.as_str())?;
    let columns = req.columns.map(|list| {
        list.into_iter()
            .map(|c| CreateBoardColumn {
                name: c.name,
                match_value: flatten_column_match_value(c.match_value),
                color: c.color,
                position: c.position,
                wip_limit: c.wip_limit,
            })
            .collect()
    });

    let created = BoardRepo::create(
        &state.0.pool,
        auth.org_id,
        CreateBoard {
            project_id,
            sprint_id: req.sprint_id,
            name: req.name,
            board_mode,
            custom_field_id: req.custom_field_id,
            filters: req.filters.unwrap_or_else(|| serde_json::json!([])),
            options: req.options.unwrap_or_else(|| serde_json::json!({})),
            columns,
        },
    )
    .await?;

    Ok((StatusCode::CREATED, Json(BoardSummaryDto::from(created))))
}

#[utoipa::path(
    get, path = "/{id}", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    responses((status = 200, body = BoardDetailDto), (status = 404, body = openhelm_core::ErrorResponse))
)]
pub async fn get_board(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
) -> ApiResult<Json<BoardDetailDto>> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;

    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewWorkPackages)
            .await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let detail =
        BoardRepo::get_hydrated_by_id(&state.0.pool, auth.org_id, auth.user_id, auth.is_admin, board_id)
            .await?
            .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;

    Ok(Json(BoardDetailDto::from(detail)))
}

#[utoipa::path(
    patch, path = "/{id}", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    request_body = UpdateBoardRequest,
    responses((status = 200, body = BoardSummaryDto))
)]
pub async fn update_board(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
    Json(req): Json<UpdateBoardRequest>,
) -> ApiResult<Json<BoardSummaryDto>> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let updated = BoardRepo::update(
        &state.0.pool,
        auth.org_id,
        board_id,
        UpdateBoard {
            name: req.name,
            sprint_id: req.sprint_id,
            filters: req.filters,
            options: req.options,
            position: req.position,
        },
    )
    .await?;

    Ok(Json(BoardSummaryDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id}", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    responses((status = 204))
)]
pub async fn delete_board(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
) -> ApiResult<StatusCode> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    BoardRepo::delete(&state.0.pool, auth.org_id, board_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/{id}/columns", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    request_body = CreateBoardColumnInput,
    responses((status = 201, body = BoardColumnDto))
)]
pub async fn create_board_column(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
    Json(req): Json<CreateBoardColumnInput>,
) -> ApiResult<(StatusCode, Json<BoardColumnDto>)> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let created = BoardRepo::create_column(
        &state.0.pool,
        auth.org_id,
        board_id,
        CreateBoardColumn {
            name: req.name,
            match_value: flatten_column_match_value(req.match_value),
            color: req.color,
            position: req.position,
            wip_limit: req.wip_limit,
        },
    )
    .await?;

    Ok((StatusCode::CREATED, Json(BoardColumnDto::from(created))))
}

#[utoipa::path(
    patch, path = "/{id}/columns/{column_id}", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID"), ("column_id" = i64, Path, description = "Column ID")),
    request_body = UpdateBoardColumnRequest,
    responses((status = 200, body = BoardColumnDto))
)]
pub async fn update_board_column(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((board_id, column_id)): Path<(i64, i64)>,
    Json(req): Json<UpdateBoardColumnRequest>,
) -> ApiResult<Json<BoardColumnDto>> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let updated = BoardRepo::update_column(
        &state.0.pool,
        auth.org_id,
        board_id,
        column_id,
        UpdateBoardColumn {
            name: req.name,
            color: req.color,
            wip_limit: req.wip_limit,
            position: req.position,
        },
    )
    .await?;

    Ok(Json(BoardColumnDto::from(updated)))
}

#[utoipa::path(
    delete, path = "/{id}/columns/{column_id}", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID"), ("column_id" = i64, Path, description = "Column ID")),
    responses((status = 204))
)]
pub async fn delete_board_column(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((board_id, column_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    BoardRepo::delete_column(&state.0.pool, auth.org_id, board_id, column_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put, path = "/{id}/columns/reorder", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    request_body = ReorderBoardColumnsRequest,
    responses((status = 200, body = [BoardColumnDto]))
)]
pub async fn reorder_board_columns(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
    Json(req): Json<ReorderBoardColumnsRequest>,
) -> ApiResult<Json<Vec<BoardColumnDto>>> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ManageBoards).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let cols = BoardRepo::reorder_columns(&state.0.pool, auth.org_id, board_id, &req.column_ids).await?;
    Ok(Json(cols.into_iter().map(BoardColumnDto::from).collect()))
}

#[utoipa::path(
    post, path = "/{id}/cards", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    request_body = AddBoardCardRequest,
    responses((status = 201, body = BoardCardPlacementDto))
)]
pub async fn add_board_card(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
    Json(req): Json<AddBoardCardRequest>,
) -> ApiResult<(StatusCode, Json<BoardCardPlacementDto>)> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;
    if !auth.is_admin && !perms.contains(Permission::ManageBoards) && !perms.contains(Permission::EditWorkPackages) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: manage_boards or edit_work_packages".into(),
        )));
    }

    let placed = BoardRepo::add_card(
        &state.0.pool,
        auth.org_id,
        board_id,
        auth.user_id,
        auth.is_admin,
        req.column_id,
        req.work_package_id,
        req.position,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(BoardCardPlacementDto::from(placed))))
}

#[utoipa::path(
    delete, path = "/{id}/cards/{work_package_id}", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID"), ("work_package_id" = i64, Path, description = "Work Package ID")),
    responses((status = 204))
)]
pub async fn remove_board_card(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((board_id, work_package_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, perms) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::Boards)?;
    if !auth.is_admin && !perms.contains(Permission::ManageBoards) && !perms.contains(Permission::EditWorkPackages) {
        return Err(ApiError(CoreError::Forbidden(
            "Missing required permission: manage_boards or edit_work_packages".into(),
        )));
    }

    BoardRepo::remove_card(&state.0.pool, auth.org_id, board_id, work_package_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/{id}/cards/move", tag = "boards", security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "Board ID")),
    request_body = MoveBoardCardRequest,
    responses(
        (status = 200, body = MoveBoardCardResponse),
        (status = 403, body = openhelm_core::ErrorResponse),
        (status = 409, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse)
    )
)]
pub async fn move_board_card(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(board_id): Path<i64>,
    Json(req): Json<MoveBoardCardRequest>,
) -> ApiResult<Json<MoveBoardCardResponse>> {
    let row = BoardRepo::get_row_by_id(&state.0.pool, auth.org_id, board_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "Board" }))?;
    let (project, _) =
        authorize_project_by_id(&state.0.pool, &auth, row.project_id, Permission::ViewWorkPackages).await?;
    require_module_enabled(&project, EnabledModule::WorkPackageTracking)?;
    require_module_enabled(&project, EnabledModule::Boards)?;

    let (outcome, notifs) = BoardRepo::move_card(
        &state.0.pool,
        auth.org_id,
        board_id,
        auth.user_id,
        auth.is_admin,
        MoveBoardCardInput {
            work_package_id: req.work_package_id,
            target_column_id: req.target_column_id,
            target_position: req.target_position,
            lock_version: req.lock_version,
            initiate_approval: req.initiate_approval,
        },
    )
    .await?;

    state.broadcast_notifications(&notifs);
    Ok(Json(MoveBoardCardResponse {
        board_id: outcome.board_id,
        column_id: outcome.column_id,
        position: outcome.position,
        work_package: WorkPackageDto::from(outcome.work_package),
        approval_locked_initiated: outcome.approval_locked_initiated,
    }))
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_all_boards))
        .routes(routes!(get_board, update_board, delete_board))
        .routes(routes!(create_board_column))
        .routes(routes!(update_board_column, delete_board_column))
        .routes(routes!(reorder_board_columns))
        .routes(routes!(add_board_card))
        .routes(routes!(remove_board_card))
        .routes(routes!(move_board_card))
}

pub fn project_scoped_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_project_boards, create_board))
}
