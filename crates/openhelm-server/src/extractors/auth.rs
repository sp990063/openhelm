use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use chrono::{DateTime, TimeZone, Utc};
use openhelm_auth::PAT_PREFIX;
use openhelm_core::{CoreError, OrgId, TenantActor, UserId};
use openhelm_db::{PersonalAccessTokenRepo, RevokedTokenRepo, UserRepo};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    Jwt,
    Pat,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: i64,
    pub org_id: i64,
    pub is_admin: bool,
    pub auth_method: AuthMethod,
    pub scopes: Vec<String>,
    pub jwt_jti: Option<Uuid>,
    pub jwt_exp: Option<DateTime<Utc>>,
}

impl AuthUser {
    pub fn actor(&self) -> TenantActor {
        TenantActor {
            org_id: OrgId::new(self.org_id),
            user_id: UserId::new(self.user_id),
            is_admin: self.is_admin,
        }
    }

    pub fn has_scope(&self, required: &str) -> bool {
        if self.auth_method == AuthMethod::Jwt {
            return true;
        }
        self.scopes
            .iter()
            .any(|s| s == "*" || s.eq_ignore_ascii_case(required))
    }

    pub fn require_pat_wildcard(&self) -> Result<(), ApiError> {
        if self.auth_method == AuthMethod::Pat && !self.has_scope("*") {
            return Err(ApiError(CoreError::Forbidden(
                "Personal access tokens without '*' scope are not permitted for this operation"
                    .into(),
            )));
        }
        Ok(())
    }
}

fn pat_allows_read(scopes: &[String]) -> bool {
    scopes.iter().any(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "*" | "admin" | "api" | "read" | "read_only" | "write"
        )
    })
}

fn pat_allows_write(scopes: &[String]) -> bool {
    scopes.iter().any(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "*" | "admin" | "api" | "write"
        )
    })
}

pub struct AdminUser(pub AuthUser);

fn extract_bearer_token(parts: &Parts) -> Option<String> {
    let header_val = parts.headers.get(AUTHORIZATION)?.to_str().ok()?;
    let mut split = header_val.splitn(2, ' ');
    let scheme = split.next()?;
    let token = split.next()?.trim();
    if scheme.eq_ignore_ascii_case("bearer") && !token.is_empty() {
        Some(token.to_string())
    } else {
        None
    }
}

pub async fn authenticate_bearer_token(
    state: &AppState,
    token: &str,
    is_read_method: bool,
) -> Result<AuthUser, ApiError> {
    if token.starts_with(PAT_PREFIX) {
        let digest = openhelm_auth::hash_pat(token);
        let record = PersonalAccessTokenRepo::find_active_by_hash(&state.0.pool, &digest)
            .await?
            .ok_or(ApiError(CoreError::TokenInvalid))?;

        if record.user_status != "active" {
            return Err(ApiError(CoreError::AccountNotActive {
                status: record.user_status,
            }));
        }

        if is_read_method {
            if !pat_allows_read(&record.scopes) {
                return Err(ApiError(CoreError::Forbidden(
                    "Personal access token lacks a valid read scope".into(),
                )));
            }
        } else if !pat_allows_write(&record.scopes) {
            return Err(ApiError(CoreError::Forbidden(
                "Personal access token scope does not permit write operations".into(),
            )));
        }

        let _ = PersonalAccessTokenRepo::touch_last_used(
            &state.0.pool,
            record.org_id,
            record.token_id,
        )
        .await;

        return Ok(AuthUser {
            user_id: record.user_id,
            org_id: record.org_id,
            is_admin: record.is_admin,
            auth_method: AuthMethod::Pat,
            scopes: record.scopes,
            jwt_jti: None,
            jwt_exp: None,
        });
    }

    let claims = state.0.jwt.verify_token(token).map_err(ApiError)?;
    let jti = Uuid::parse_str(&claims.jti).map_err(|_| ApiError(CoreError::TokenInvalid))?;
    if RevokedTokenRepo::is_revoked(&state.0.pool, jti).await? {
        return Err(ApiError(CoreError::TokenInvalid));
    }

    let user = UserRepo::get_by_id(&state.0.pool, claims.org_id, claims.sub)
        .await?
        .ok_or(ApiError(CoreError::TokenInvalid))?;

    if !user.parsed_status().is_login_allowed() {
        return Err(ApiError(CoreError::AccountNotActive {
            status: user.status,
        }));
    }

    let jwt_exp = Utc.timestamp_opt(claims.exp as i64, 0).single();

    Ok(AuthUser {
        user_id: user.id,
        org_id: user.org_id,
        is_admin: user.admin,
        auth_method: AuthMethod::Jwt,
        scopes: vec!["*".to_string()],
        jwt_jti: Some(jti),
        jwt_exp,
    })
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = extract_bearer_token(parts)
            .ok_or_else(|| ApiError(CoreError::Unauthorized("Missing Bearer token".into())))?;
        let is_read_method = matches!(
            parts.method,
            axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
        );
        authenticate_bearer_token(state, &token, is_read_method).await
    }
}

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if !user.is_admin {
            return Err(ApiError(CoreError::Forbidden(
                "Administrator privileges required".into(),
            )));
        }
        if user.auth_method == AuthMethod::Pat && !user.has_scope("admin") {
            return Err(ApiError(CoreError::Forbidden(
                "Personal access token requires 'admin' or '*' scope".into(),
            )));
        }
        Ok(Self(user))
    }
}
