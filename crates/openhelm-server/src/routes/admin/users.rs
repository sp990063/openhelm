use crate::error::{ApiError, ApiResult};
use crate::extractors::AdminUser;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use openhelm_auth::hash_password_argon2;
use openhelm_core::{CoreError, UserStatus};
use openhelm_db::{
    CreateUser, PageParams, UpdateUser, UserCredentialRepo, UserFilter, UserRepo, UserRow,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminUserDto {
    pub id: i64,
    pub org_id: i64,
    pub login: String,
    pub email: String,
    pub firstname: String,
    pub lastname: String,
    pub is_admin: bool,
    pub status: String,
    pub language: String,
    pub last_login_on: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<UserRow> for AdminUserDto {
    fn from(u: UserRow) -> Self {
        Self {
            id: u.id,
            org_id: u.org_id,
            login: u.login,
            email: u.mail,
            firstname: u.firstname,
            lastname: u.lastname,
            is_admin: u.admin,
            status: u.status,
            language: u.language,
            last_login_on: u.last_login_on,
            created_at: u.created_at,
            updated_at: u.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PagedAdminUsersDto {
    pub items: Vec<AdminUserDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct ListUsersQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateAdminUserRequest {
    pub login: String,
    pub email: String,
    pub firstname: String,
    pub lastname: String,
    pub password: Option<String>,
    pub is_admin: Option<bool>,
    pub status: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateAdminUserRequest {
    pub firstname: Option<String>,
    pub lastname: Option<String>,
    pub email: Option<String>,
    pub is_admin: Option<bool>,
    pub status: Option<String>,
    pub language: Option<String>,
    pub password: Option<String>,
}

#[utoipa::path(
    get,
    path = "/users",
    tag = "admin-users",
    security(("bearer_auth" = [])),
    responses((status = 200, body = PagedAdminUsersDto))
)]
pub async fn list_users(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Query(query): Query<ListUsersQuery>,
) -> ApiResult<Json<PagedAdminUsersDto>> {
    let res = UserRepo::list(
        &state.0.pool,
        admin.org_id,
        UserFilter {
            q: query.q,
            status: query.status,
            search_mail: Some(true),
        },
        PageParams {
            page: query.page.unwrap_or(1),
            page_size: query.page_size.unwrap_or(50),
        },
    )
    .await?;

    Ok(Json(PagedAdminUsersDto {
        items: res.items.into_iter().map(AdminUserDto::from).collect(),
        total: res.total,
        page: res.page,
        page_size: res.page_size,
    }))
}

#[utoipa::path(
    post,
    path = "/users",
    tag = "admin-users",
    security(("bearer_auth" = [])),
    request_body = CreateAdminUserRequest,
    responses(
        (status = 201, body = AdminUserDto),
        (status = 409, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn create_user(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(req): Json<CreateAdminUserRequest>,
) -> ApiResult<(StatusCode, Json<AdminUserDto>)> {
    if req.login.trim().is_empty() {
        return Err(ApiError(CoreError::validation("login must not be empty")));
    }
    if req.email.trim().is_empty() || !req.email.contains('@') {
        return Err(ApiError(CoreError::validation("Valid email is required")));
    }
    let status_str = req.status.unwrap_or_else(|| "active".to_string());
    UserStatus::try_from(status_str.as_str()).map_err(ApiError)?;

    let hashed_pw = match req.password {
        Some(pw) if !pw.is_empty() => Some(hash_password_argon2(pw).await.map_err(ApiError)?),
        Some(_) => return Err(ApiError(CoreError::validation("Password cannot be empty"))),
        None => None,
    };

    let mut tx = state.0.pool.begin().await.map_err(openhelm_db::DbError::from)?;
    let user = UserRepo::create(
        &mut *tx,
        admin.org_id,
        CreateUser {
            login: req.login,
            firstname: req.firstname,
            lastname: req.lastname,
            mail: req.email,
            admin: req.is_admin.unwrap_or(false),
            status: status_str,
            language: req.language.unwrap_or_else(|| "en".to_string()),
        },
    )
    .await?;

    if let Some(hash) = hashed_pw {
        UserCredentialRepo::upsert_password(&mut *tx, admin.org_id, user.id, "argon2id", &hash)
            .await?;
    }
    tx.commit().await.map_err(openhelm_db::DbError::from)?;

    // Invitation email (no-op with a warning when SMTP is unconfigured).
    let _ = crate::mail::send_mail(
        state.0.config.smtp.as_ref(),
        &user.mail,
        "You have been invited to OpenHelm",
        &format!(
            "Hello {},\n\nAn OpenHelm account ({}) has been created for you.\n\
             Sign in at {}\n\nIf you do not have a password yet, use              'Forgot password' on the sign-in page.\n",
            user.login,
            user.login,
            state.0.config.base_url.trim_end_matches('/')
        ),
    )
    .await;

    Ok((StatusCode::CREATED, Json(AdminUserDto::from(user))))
}

#[utoipa::path(
    patch,
    path = "/users/{id}",
    tag = "admin-users",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "User ID")),
    request_body = UpdateAdminUserRequest,
    responses(
        (status = 200, body = AdminUserDto),
        (status = 404, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn update_user(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateAdminUserRequest>,
) -> ApiResult<Json<AdminUserDto>> {
    if let Some(st) = req.status.as_deref() {
        UserStatus::try_from(st).map_err(ApiError)?;
    }
    if let Some(mail) = req.email.as_deref() {
        if mail.trim().is_empty() || !mail.contains('@') {
            return Err(ApiError(CoreError::validation("Valid email is required")));
        }
    }

    let hashed_pw = match req.password {
        Some(pw) if !pw.is_empty() => Some(hash_password_argon2(pw).await.map_err(ApiError)?),
        Some(_) => return Err(ApiError(CoreError::validation("Password cannot be empty"))),
        None => None,
    };

    let mut tx = state.0.pool.begin().await.map_err(openhelm_db::DbError::from)?;
    let user = UserRepo::update(
        &mut *tx,
        admin.org_id,
        id,
        UpdateUser {
            firstname: req.firstname,
            lastname: req.lastname,
            mail: req.email,
            admin: req.is_admin,
            status: req.status,
            language: req.language,
        },
    )
    .await?;

    if let Some(hash) = hashed_pw {
        UserCredentialRepo::upsert_password(&mut *tx, admin.org_id, id, "argon2id", &hash)
            .await?;
    }
    tx.commit().await.map_err(openhelm_db::DbError::from)?;

    Ok(Json(AdminUserDto::from(user)))
}

#[utoipa::path(
    delete,
    path = "/users/{id}",
    tag = "admin-users",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "User ID")),
    responses(
        (status = 204, description = "User soft-deleted"),
        (status = 404, body = openhelm_core::ErrorResponse),
        (status = 422, body = openhelm_core::ErrorResponse),
    )
)]
pub async fn delete_user(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    if id == admin.user_id {
        return Err(ApiError(CoreError::validation(
            "Administrator cannot delete their own account",
        )));
    }
    UserRepo::soft_delete(&state.0.pool, admin.org_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_users, create_user))
        .routes(routes!(update_user, delete_user))
}
