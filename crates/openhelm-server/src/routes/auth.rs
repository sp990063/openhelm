use crate::error::{ApiError, ApiResult};
use crate::extractors::{AuthMethod, AuthUser};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Json};
use chrono::{DateTime, Duration, Utc};
use openhelm_auth::{
    generate_pat, validate_oidc_redirect_uri, verify_password, SamlService,
    VerifiedExternalIdentity,
};
use openhelm_core::{
    AuthProviderId, CoreError, LdapProviderConfig, LdapTlsMode, OidcProviderConfig, OrgId,
    SamlProviderConfig, UserId,
};
use openhelm_db::{
    AuthProviderRepo, AuthProviderRow, ExternalIdentityInput, ExternalIdentityRepo,
    OidcAuthStateRepo, OrgMembershipRepo, OrganizationRepo, PatSummaryRow,
    PersonalAccessTokenRepo, RevokedTokenRepo, SamlAuthStateRepo, UpdateUser, UserCredentialRepo,
    UserRepo, UserRow, UserTotpDeviceRepo,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub login: String,
    pub password: String,
    pub totp_code: Option<String>,
    pub org_slug: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthUserSummary {
    pub id: i64,
    pub org_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub email: String,
    pub is_admin: bool,
    pub language: String,
}

impl From<&UserRow> for AuthUserSummary {
    fn from(u: &UserRow) -> Self {
        Self {
            id: u.id,
            org_id: u.org_id,
            login: u.login.clone(),
            firstname: u.firstname.clone(),
            lastname: u.lastname.clone(),
            email: u.mail.clone(),
            is_admin: u.admin,
            language: u.language.clone(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LoginResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: i64,
    pub user: AuthUserSummary,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PublicAuthProviderDto {
    pub id: i64,
    pub provider_type: String,
    pub slug: String,
    pub display_name: String,
}

#[derive(Debug, Deserialize)]
pub struct ListProvidersQuery {
    pub org_slug: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateMeRequest {
    pub language: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeOrgMembership {
    pub department: Option<String>,
    pub job_title: Option<String>,
    pub supervisor_user_id: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeResponse {
    pub id: i64,
    pub org_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub email: String,
    pub is_admin: bool,
    pub language: String,
    pub totp_enabled: bool,
    pub auth_method: AuthMethod,
    pub org_membership: Option<MeOrgMembership>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TotpSetupRequest {
    pub label: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TotpSetupResponse {
    pub secret_base32: String,
    pub otpauth_url: String,
    pub qr_base64_png: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TotpVerifyRequest {
    pub code: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TotpVerifyResponse {
    pub totp_enabled: bool,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct TotpDisableRequest {
    pub current_password: Option<String>,
    pub code: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PatSummaryDto {
    pub id: i64,
    pub name: String,
    pub token_prefix: String,
    pub scopes: Vec<String>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<PatSummaryRow> for PatSummaryDto {
    fn from(r: PatSummaryRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            token_prefix: r.token_prefix,
            scopes: r.scopes,
            last_used_at: r.last_used_at,
            expires_at: r.expires_at,
            revoked_at: r.revoked_at,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreatePatRequest {
    pub name: String,
    pub scopes: Option<Vec<String>>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatePatResponse {
    pub token: PatSummaryDto,
    pub plaintext_token: String,
}

#[derive(Debug, Deserialize)]
pub struct OidcLoginQuery {
    pub org_slug: Option<String>,
    pub redirect_uri: Option<String>,
    pub mode: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OidcAuthorizeJsonResponse {
    pub authorization_url: String,
    pub state: String,
}

#[derive(Debug, Deserialize)]
pub struct OidcCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
    pub org_slug: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LdapLoginRequest {
    pub login: String,
    pub password: String,
    pub provider_slug: Option<String>,
    pub org_slug: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SamlLoginQuery {
    pub org_slug: Option<String>,
    pub redirect_uri: Option<String>,
    pub mode: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SamlLoginJsonResponse {
    pub authorization_url: String,
    pub request_id: String,
    pub relay_state: String,
}

#[derive(Debug, Deserialize)]
pub struct SamlAcsQuery {
    pub mode: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SamlAcsForm {
    #[serde(rename = "SAMLResponse")]
    pub saml_response: String,
    #[serde(rename = "RelayState")]
    pub relay_state: Option<String>,
}

async fn resolve_org_id(
    state: &AppState,
    headers: &HeaderMap,
    org_slug: Option<&str>,
) -> ApiResult<i64> {
    if let Some(slug) = org_slug.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(id) = slug.parse::<i64>() {
            let org = OrganizationRepo::get_by_id(&state.0.pool, id)
                .await?
                .ok_or(ApiError(CoreError::NotFound {
                    entity: "Organization",
                }))?;
            return Ok(org.id);
        }
        let org = OrganizationRepo::get_by_slug(&state.0.pool, slug)
            .await?
            .ok_or(ApiError(CoreError::NotFound {
                entity: "Organization",
            }))?;
        return Ok(org.id);
    }

    if let Some(hdr) = headers
        .get("X-OpenHelm-Org")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Ok(id) = hdr.parse::<i64>() {
            let org = OrganizationRepo::get_by_id(&state.0.pool, id)
                .await?
                .ok_or(ApiError(CoreError::NotFound {
                    entity: "Organization",
                }))?;
            return Ok(org.id);
        }
        let org = OrganizationRepo::get_by_slug(&state.0.pool, hdr)
            .await?
            .ok_or(ApiError(CoreError::NotFound {
                entity: "Organization",
            }))?;
        return Ok(org.id);
    }

    Ok(state.0.config.default_org_id)
}

fn parse_oidc_config(row: &AuthProviderRow) -> Result<OidcProviderConfig, CoreError> {
    if row.provider_type != "oidc" {
        return Err(CoreError::NotFound {
            entity: "AuthProvider",
        });
    }
    let opts = row.options.as_object().ok_or_else(|| {
        CoreError::Internal("OIDC provider options must be a JSON object".into())
    })?;
    let issuer_url = opts
        .get("issuer_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let client_id = opts
        .get("client_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let client_secret = opts
        .get("client_secret")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let scopes = opts
        .get("scopes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_else(|| vec!["openid".into(), "profile".into(), "email".into()]);

    Ok(OidcProviderConfig {
        id: AuthProviderId::new(row.id),
        org_id: OrgId::new(row.org_id),
        slug: row.slug.clone(),
        display_name: row.display_name.clone(),
        enabled: row.enabled,
        issuer_url,
        client_id,
        client_secret,
        scopes,
        limit_self_registration: row.limit_self_registration,
    })
}

fn parse_ldap_config(row: &AuthProviderRow) -> Result<LdapProviderConfig, CoreError> {
    if row.provider_type != "ldap" {
        return Err(CoreError::NotFound {
            entity: "AuthProvider",
        });
    }
    let opts = row.options.as_object().ok_or_else(|| {
        CoreError::Internal("LDAP provider options must be a JSON object".into())
    })?;
    let host = opts
        .get("host")
        .and_then(|v| v.as_str())
        .unwrap_or("localhost")
        .to_string();
    let port = opts
        .get("port")
        .and_then(|v| v.as_u64())
        .unwrap_or(3890) as u16;
    let tls_mode = opts
        .get("tls_mode")
        .and_then(|v| v.as_str())
        .map(LdapTlsMode::try_from)
        .transpose()?
        .unwrap_or(LdapTlsMode::Plain);
    let verify_peer = opts
        .get("verify_peer")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let tls_certificate_pem = opts
        .get("tls_certificate_pem")
        .and_then(|v| v.as_str())
        .map(String::from);
    let bind_dn = opts
        .get("bind_dn")
        .or_else(|| opts.get("account"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let account_password = opts
        .get("account_password")
        .or_else(|| opts.get("bind_password"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let base_dn = opts
        .get("base_dn")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let user_filter = opts
        .get("user_filter")
        .or_else(|| opts.get("filter_string"))
        .and_then(|v| v.as_str())
        .unwrap_or("(uid={login})")
        .to_string();
    let attr_login = opts
        .get("attr_login")
        .and_then(|v| v.as_str())
        .unwrap_or("uid")
        .to_string();
    let attr_firstname = opts
        .get("attr_firstname")
        .and_then(|v| v.as_str())
        .unwrap_or("givenName")
        .to_string();
    let attr_lastname = opts
        .get("attr_lastname")
        .and_then(|v| v.as_str())
        .unwrap_or("sn")
        .to_string();
    let attr_mail = opts
        .get("attr_mail")
        .and_then(|v| v.as_str())
        .unwrap_or("mail")
        .to_string();
    let onthefly_register = opts
        .get("onthefly_register")
        .and_then(|v| v.as_bool())
        .unwrap_or(!row.limit_self_registration);

    Ok(LdapProviderConfig {
        id: AuthProviderId::new(row.id),
        org_id: OrgId::new(row.org_id),
        slug: row.slug.clone(),
        display_name: row.display_name.clone(),
        enabled: row.enabled,
        host,
        port,
        tls_mode,
        verify_peer,
        tls_certificate_pem,
        bind_dn,
        account_password,
        base_dn,
        user_filter,
        attr_login,
        attr_firstname,
        attr_lastname,
        attr_mail,
        onthefly_register,
    })
}

#[utoipa::path(
    post,
    path = "/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated", body = LoginResponse),
        (status = 401, description = "Invalid credentials or TOTP_REQUIRED", body = openhelm_core::ErrorResponse),
        (status = 403, description = "Account locked or inactive", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> ApiResult<Json<LoginResponse>> {
    let org_id = resolve_org_id(&state, &headers, req.org_slug.as_deref()).await?;

    let user = UserRepo::get_by_login_or_email(&state.0.pool, org_id, &req.login)
        .await?
        .ok_or(ApiError(CoreError::InvalidCredentials))?;

    const MAX_FAILED_LOGIN_ATTEMPTS: i32 = 5;
    const LOGIN_LOCKOUT_WINDOW_SECS: i64 = 300;
    if user.failed_login_count >= MAX_FAILED_LOGIN_ATTEMPTS {
        if let Some(last_fail) = user.last_failed_login_on {
            if (Utc::now() - last_fail) < Duration::seconds(LOGIN_LOCKOUT_WINDOW_SECS) {
                return Err(ApiError(CoreError::Forbidden(
                    "Too many failed login attempts; account temporarily locked. Please try again later."
                        .into(),
                )));
            }
        }
    }

    let cred = UserCredentialRepo::get_active_for_user(&state.0.pool, org_id, user.id)
        .await?
        .ok_or(ApiError(CoreError::InvalidCredentials))?;

    if verify_password(req.password, cred.password_hash).await.is_err() {
        let _ = UserRepo::record_login_failure(&state.0.pool, org_id, user.id).await;
        return Err(ApiError(CoreError::InvalidCredentials));
    }

    if !user.parsed_status().is_login_allowed() {
        return Err(ApiError(CoreError::AccountNotActive {
            status: user.status,
        }));
    }

    if let Some(totp_dev) = UserTotpDeviceRepo::get_for_user(&state.0.pool, org_id, user.id).await? {
        if totp_dev.active {
            let code = req
                .totp_code
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(ApiError(CoreError::TotpRequired))?;

            let step = match state
                .0
                .totp
                .verify_code(
                    &totp_dev.otp_secret,
                    &user.login,
                    code,
                    totp_dev.last_used_step,
                ) {
                Ok(Some(step)) => step,
                Ok(None) => {
                    let _ = UserRepo::record_login_failure(&state.0.pool, org_id, user.id).await;
                    return Err(ApiError(CoreError::InvalidTotpCode));
                }
                Err(e) => return Err(ApiError(e)),
            };

            if !UserTotpDeviceRepo::touch_last_used(&state.0.pool, org_id, user.id, step).await? {
                let _ = UserRepo::record_login_failure(&state.0.pool, org_id, user.id).await;
                return Err(ApiError(CoreError::InvalidTotpCode));
            }
        }
    }

    UserRepo::record_login_success(&state.0.pool, org_id, user.id).await?;
    let (token, _) = state
        .0
        .jwt
        .issue_token(UserId::new(user.id), OrgId::new(user.org_id), user.admin)
        .map_err(ApiError)?;

    Ok(Json(LoginResponse {
        access_token: token,
        token_type: "Bearer".to_string(),
        expires_in: state.0.jwt.ttl_seconds(),
        user: AuthUserSummary::from(&user),
    }))
}

#[utoipa::path(
    post,
    path = "/logout",
    tag = "auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 204, description = "Logged out and JWT revoked"),
        (status = 401, description = "Unauthorized", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn logout(State(state): State<AppState>, auth: AuthUser) -> ApiResult<StatusCode> {
    if let (Some(jti), Some(exp)) = (auth.jwt_jti, auth.jwt_exp) {
        RevokedTokenRepo::revoke(&state.0.pool, jti, auth.org_id, exp).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn build_me_response(state: &AppState, auth: &AuthUser) -> ApiResult<MeResponse> {
    let user = UserRepo::get_by_id(&state.0.pool, auth.org_id, auth.user_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "User" }))?;

    let totp_enabled = UserTotpDeviceRepo::get_for_user(&state.0.pool, auth.org_id, auth.user_id)
        .await?
        .map(|d| d.active)
        .unwrap_or(false);

    let org_membership =
        OrgMembershipRepo::get_by_user_id(&state.0.pool, auth.org_id, auth.user_id)
            .await?
            .map(|om| MeOrgMembership {
                department: om.department,
                job_title: om.job_title,
                supervisor_user_id: om.supervisor_user_id,
            });

    Ok(MeResponse {
        id: user.id,
        org_id: user.org_id,
        login: user.login,
        firstname: user.firstname,
        lastname: user.lastname,
        email: user.mail,
        is_admin: user.admin,
        language: user.language,
        totp_enabled,
        auth_method: auth.auth_method,
        org_membership,
    })
}

#[utoipa::path(
    get,
    path = "/providers",
    tag = "auth",
    params(("org_slug" = Option<String>, Query, description = "Optional organization slug or ID")),
    responses(
        (status = 200, description = "Enabled authentication providers for login discovery", body = Vec<PublicAuthProviderDto>),
    )
)]
pub async fn list_providers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListProvidersQuery>,
) -> ApiResult<Json<Vec<PublicAuthProviderDto>>> {
    let org_id = resolve_org_id(&state, &headers, query.org_slug.as_deref()).await?;
    let rows = AuthProviderRepo::list(&state.0.pool, org_id, false).await?;
    let providers = rows
        .into_iter()
        .filter(|p| matches!(p.provider_type.as_str(), "oidc" | "ldap" | "saml"))
        .map(|p| PublicAuthProviderDto {
            id: p.id,
            provider_type: p.provider_type,
            slug: p.slug,
            display_name: p.display_name,
        })
        .collect();
    Ok(Json(providers))
}

#[utoipa::path(
    get,
    path = "/me",
    tag = "auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Current authenticated user", body = MeResponse),
        (status = 401, description = "Unauthorized", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn me(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<MeResponse>> {
    Ok(Json(build_me_response(&state, &auth).await?))
}

#[utoipa::path(
    patch,
    path = "/me",
    tag = "auth",
    security(("bearer_auth" = [])),
    request_body = UpdateMeRequest,
    responses(
        (status = 200, description = "Updated current authenticated user", body = MeResponse),
        (status = 401, description = "Unauthorized", body = openhelm_core::ErrorResponse),
        (status = 422, description = "Unsupported language", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn update_me(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateMeRequest>,
) -> ApiResult<Json<MeResponse>> {
    let lang = req.language.trim();
    if lang != "en" && lang != "zh-HK" {
        return Err(ApiError(CoreError::validation(
            "Unsupported language; supported values are 'en' and 'zh-HK'",
        )));
    }
    UserRepo::update(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        UpdateUser {
            language: Some(lang.to_string()),
            ..Default::default()
        },
    )
    .await?;
    Ok(Json(build_me_response(&state, &auth).await?))
}

#[utoipa::path(
    post,
    path = "/totp/setup",
    tag = "auth",
    security(("bearer_auth" = [])),
    request_body = Option<TotpSetupRequest>,
    responses(
        (status = 200, description = "Pending TOTP secret generated", body = TotpSetupResponse),
        (status = 409, description = "TOTP already enabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn totp_setup(
    State(state): State<AppState>,
    auth: AuthUser,
    body: Option<Json<TotpSetupRequest>>,
) -> ApiResult<Json<TotpSetupResponse>> {
    auth.require_pat_wildcard()?;
    let user = UserRepo::get_by_id(&state.0.pool, auth.org_id, auth.user_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "User" }))?;

    let setup = state.0.totp.generate_setup(&user.login).map_err(ApiError)?;
    let label = body
        .and_then(|b| b.0.label)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Authenticator".to_string());

    UserTotpDeviceRepo::upsert_pending(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        &label,
        &setup.secret_base32,
    )
    .await?;

    Ok(Json(TotpSetupResponse {
        secret_base32: setup.secret_base32,
        otpauth_url: setup.otpauth_url,
        qr_base64_png: setup.qr_base64_png,
    }))
}

#[utoipa::path(
    post,
    path = "/totp/verify",
    tag = "auth",
    security(("bearer_auth" = [])),
    request_body = TotpVerifyRequest,
    responses(
        (status = 200, description = "TOTP activated", body = TotpVerifyResponse),
        (status = 401, description = "Invalid TOTP code", body = openhelm_core::ErrorResponse),
        (status = 403, description = "Forbidden", body = openhelm_core::ErrorResponse),
        (status = 404, description = "No pending TOTP device", body = openhelm_core::ErrorResponse),
        (status = 409, description = "TOTP already enabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn totp_verify(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TotpVerifyRequest>,
) -> ApiResult<Json<TotpVerifyResponse>> {
    auth.require_pat_wildcard()?;
    let user = UserRepo::get_by_id(&state.0.pool, auth.org_id, auth.user_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound { entity: "User" }))?;

    let dev = UserTotpDeviceRepo::get_for_user(&state.0.pool, auth.org_id, auth.user_id)
        .await?
        .ok_or(ApiError(CoreError::NotFound {
            entity: "TotpDevice",
        }))?;

    if dev.active {
        return Err(ApiError(CoreError::Conflict(
            "TOTP is already enabled for this user".into(),
        )));
    }

    let step = state
        .0
        .totp
        .verify_code(&dev.otp_secret, &user.login, &req.code, dev.last_used_step)
        .map_err(ApiError)?
        .ok_or(ApiError(CoreError::InvalidTotpCode))?;

    UserTotpDeviceRepo::activate(&state.0.pool, auth.org_id, auth.user_id, step).await?;
    Ok(Json(TotpVerifyResponse { totp_enabled: true }))
}

#[utoipa::path(
    delete,
    path = "/totp",
    tag = "auth",
    security(("bearer_auth" = [])),
    request_body = Option<TotpDisableRequest>,
    responses(
        (status = 204, description = "TOTP disabled"),
        (status = 401, description = "Invalid verification code or password", body = openhelm_core::ErrorResponse),
        (status = 403, description = "PAT without '*' scope cannot disable 2FA", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn totp_disable(
    State(state): State<AppState>,
    auth: AuthUser,
    body: Option<Json<TotpDisableRequest>>,
) -> ApiResult<StatusCode> {
    auth.require_pat_wildcard()?;
    let req = body.map(|b| b.0).unwrap_or_default();
    if let Some(dev) = UserTotpDeviceRepo::get_for_user(&state.0.pool, auth.org_id, auth.user_id).await? {
        if dev.active {
            if let Some(code) = req.code.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let user = UserRepo::get_by_id(&state.0.pool, auth.org_id, auth.user_id)
                    .await?
                    .ok_or(ApiError(CoreError::NotFound { entity: "User" }))?;
                let ok = state
                    .0
                    .totp
                    .verify_code(&dev.otp_secret, &user.login, code, dev.last_used_step)
                    .map_err(ApiError)?
                    .is_some();
                if !ok {
                    return Err(ApiError(CoreError::InvalidTotpCode));
                }
            } else if let Some(pw) = req
                .current_password
                .as_deref()
                .filter(|s| !s.is_empty())
            {
                let cred = UserCredentialRepo::get_active_for_user(
                    &state.0.pool,
                    auth.org_id,
                    auth.user_id,
                )
                .await?
                .ok_or(ApiError(CoreError::InvalidCredentials))?;
                verify_password(pw.to_string(), cred.password_hash)
                    .await
                    .map_err(ApiError)?;
            } else {
                return Err(ApiError(CoreError::Unauthorized(
                    "Current password or TOTP code is required to disable 2FA".into(),
                )));
            }
        }
    }

    UserTotpDeviceRepo::delete_for_user(&state.0.pool, auth.org_id, auth.user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/tokens",
    tag = "auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List user's personal access tokens", body = Vec<PatSummaryDto>),
    )
)]
pub async fn list_tokens(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Json<Vec<PatSummaryDto>>> {
    let rows =
        PersonalAccessTokenRepo::list_for_user(&state.0.pool, auth.org_id, auth.user_id).await?;
    Ok(Json(rows.into_iter().map(PatSummaryDto::from).collect()))
}

#[utoipa::path(
    post,
    path = "/tokens",
    tag = "auth",
    security(("bearer_auth" = [])),
    request_body = CreatePatRequest,
    responses(
        (status = 201, description = "Personal access token created", body = CreatePatResponse),
        (status = 422, description = "Validation error", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn create_token(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreatePatRequest>,
) -> ApiResult<(StatusCode, Json<CreatePatResponse>)> {
    auth.require_pat_wildcard()?;
    if req.name.trim().is_empty() {
        return Err(ApiError(CoreError::validation("Token name is required")));
    }
    let scopes: Vec<String> = match req.scopes {
        Some(raw_scopes) => {
            let mut normalized = Vec::with_capacity(raw_scopes.len());
            for raw in raw_scopes {
                let s = raw.trim().to_string();
                if !matches!(s.as_str(), "*" | "admin" | "api" | "write" | "read" | "read_only") {
                    return Err(ApiError(CoreError::validation(format!(
                        "Invalid PAT scope '{s}'; allowed scopes: *, admin, api, write, read, read_only"
                    ))));
                }
                if !normalized.contains(&s) {
                    normalized.push(s);
                }
            }
            if normalized.is_empty() {
                return Err(ApiError(CoreError::validation(
                    "PAT scopes cannot be empty",
                )));
            }
            normalized
        }
        None => vec!["api".to_string()],
    };
    let generated = generate_pat();
    let row = PersonalAccessTokenRepo::create(
        &state.0.pool,
        auth.org_id,
        auth.user_id,
        &req.name,
        &generated.token_prefix,
        &generated.token_hash,
        &scopes,
        req.expires_at,
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreatePatResponse {
            token: PatSummaryDto::from(row),
            plaintext_token: generated.plaintext,
        }),
    ))
}

#[utoipa::path(
    delete,
    path = "/tokens/{id}",
    tag = "auth",
    security(("bearer_auth" = [])),
    params(("id" = i64, Path, description = "PAT ID")),
    responses(
        (status = 204, description = "PAT revoked"),
        (status = 404, description = "PAT not found", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn delete_token(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    auth.require_pat_wildcard()?;
    PersonalAccessTokenRepo::revoke(&state.0.pool, auth.org_id, auth.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/oidc/{slug}/login",
    tag = "auth",
    params(("slug" = String, Path, description = "OIDC Provider Slug")),
    responses(
        (status = 302, description = "Redirect to OIDC authorize URL"),
        (status = 200, description = "Authorization URL JSON when mode=json", body = OidcAuthorizeJsonResponse),
        (status = 404, description = "Provider not found or disabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn oidc_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(query): Query<OidcLoginQuery>,
) -> ApiResult<Response> {
    let org_id = resolve_org_id(&state, &headers, query.org_slug.as_deref()).await?;
    let provider = AuthProviderRepo::get_by_slug(&state.0.pool, org_id, &slug)
        .await?
        .filter(|p| p.enabled && p.provider_type == "oidc")
        .ok_or(ApiError(CoreError::NotFound {
            entity: "AuthProvider",
        }))?;

    let cfg = parse_oidc_config(&provider).map_err(ApiError)?;
    let allowed_origins: Vec<String> = provider
        .options
        .get("allowed_redirect_origins")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let redirect_uri = match query.redirect_uri {
        Some(raw) => validate_oidc_redirect_uri(&raw, &state.0.config.base_url, &allowed_origins)
            .map_err(ApiError)?,
        None => format!(
            "{}/api/v1/auth/oidc/{}/callback",
            state.0.config.base_url.trim_end_matches('/'),
            slug
        ),
    };

    let start = state
        .0
        .oidc
        .start_login(&cfg, &redirect_uri)
        .await
        .map_err(ApiError)?;

    let expires_at = Utc::now() + Duration::minutes(10);
    OidcAuthStateRepo::insert(
        &state.0.pool,
        &start.state,
        &start.nonce,
        &start.pkce_verifier,
        provider.id,
        org_id,
        Some(&redirect_uri),
        expires_at,
    )
    .await?;

    if query.mode.as_deref() == Some("json") {
        return Ok(Json(OidcAuthorizeJsonResponse {
            authorization_url: start.authorize_url,
            state: start.state,
        })
        .into_response());
    }

    Ok(Redirect::temporary(&start.authorize_url).into_response())
}

#[utoipa::path(
    get,
    path = "/oidc/{slug}/callback",
    tag = "auth",
    params(("slug" = String, Path, description = "OIDC Provider Slug")),
    responses(
        (status = 200, description = "OIDC login successful", body = LoginResponse),
        (status = 401, description = "Invalid state or OIDC verification failure", body = openhelm_core::ErrorResponse),
        (status = 403, description = "User inactive or self-registration disabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn oidc_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(query): Query<OidcCallbackQuery>,
) -> ApiResult<Json<LoginResponse>> {
    let state_param = query
        .state
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(ApiError(CoreError::TokenInvalid))?;

    let saved_state = OidcAuthStateRepo::consume_by_state(&state.0.pool, state_param)
        .await?
        .ok_or(ApiError(CoreError::TokenInvalid))?;

    if let Some(explicit_slug) = query.org_slug.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let requested_org = resolve_org_id(&state, &headers, Some(explicit_slug)).await?;
        if requested_org != saved_state.org_id {
            return Err(ApiError(CoreError::TokenInvalid));
        }
    }

    let org_id = saved_state.org_id;
    let provider =
        AuthProviderRepo::get_by_id(&state.0.pool, org_id, saved_state.auth_provider_id)
            .await?
            .filter(|p| p.enabled && p.provider_type == "oidc" && p.slug == slug)
            .ok_or(ApiError(CoreError::NotFound {
                entity: "AuthProvider",
            }))?;

    if let Some(err) = query.error {
        let desc = query.error_description.unwrap_or_default();
        let msg = if desc.trim().is_empty() {
            format!("OIDC error: {err}")
        } else {
            format!("OIDC error: {err}: {}", desc.trim())
        };
        return Err(ApiError(if err == "access_denied" {
            CoreError::Forbidden(msg)
        } else {
            CoreError::Unauthorized(msg)
        }));
    }

    let code = query
        .code
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(ApiError(CoreError::BadRequest("Missing OIDC code".into())))?;

    let cfg = parse_oidc_config(&provider).map_err(ApiError)?;
    let redirect_uri = saved_state.redirect_uri.unwrap_or_else(|| {
        format!(
            "{}/api/v1/auth/oidc/{}/callback",
            state.0.config.base_url.trim_end_matches('/'),
            slug
        )
    });

    let verified: VerifiedExternalIdentity = state
        .0
        .oidc
        .exchange_code(
            &cfg,
            &redirect_uri,
            code,
            &saved_state.nonce,
            &saved_state.pkce_verifier,
        )
        .await
        .map_err(ApiError)?;

    let user = ExternalIdentityRepo::resolve_or_provision(
        &state.0.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: provider.id,
            external_subject: &verified.external_subject,
            login: &verified.login,
            email: &verified.email,
            email_verified: verified.email_verified,
            require_verified_email_for_auto_link: true,
            firstname: &verified.firstname,
            lastname: &verified.lastname,
            raw_claims: &verified.raw_claims,
            allow_onthefly_register: !provider.limit_self_registration,
        },
    )
    .await
    .map_err(|e| match e {
        openhelm_db::DbError::Validation(msg) => ApiError(CoreError::Forbidden(msg)),
        other => ApiError::from(other),
    })?;

    if !user.parsed_status().is_login_allowed() {
        return Err(ApiError(CoreError::AccountNotActive {
            status: user.status,
        }));
    }

    UserRepo::record_login_success(&state.0.pool, org_id, user.id).await?;
    let (token, _) = state
        .0
        .jwt
        .issue_token(UserId::new(user.id), OrgId::new(user.org_id), user.admin)
        .map_err(ApiError)?;

    Ok(Json(LoginResponse {
        access_token: token,
        token_type: "Bearer".to_string(),
        expires_in: state.0.jwt.ttl_seconds(),
        user: AuthUserSummary::from(&user),
    }))
}

#[utoipa::path(
    post,
    path = "/ldap/login",
    tag = "auth",
    request_body = LdapLoginRequest,
    responses(
        (status = 200, description = "LDAP login successful", body = LoginResponse),
        (status = 401, description = "LDAP authentication failed", body = openhelm_core::ErrorResponse),
        (status = 403, description = "User inactive or registration disabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn ldap_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LdapLoginRequest>,
) -> ApiResult<Json<LoginResponse>> {
    let org_id = resolve_org_id(&state, &headers, req.org_slug.as_deref()).await?;

    let provider = if let Some(slug) = req.provider_slug.as_deref().filter(|s| !s.is_empty()) {
        AuthProviderRepo::get_by_slug(&state.0.pool, org_id, slug)
            .await?
            .filter(|p| p.enabled && p.provider_type == "ldap")
    } else {
        AuthProviderRepo::list(&state.0.pool, org_id, false)
            .await?
            .into_iter()
            .find(|p| p.provider_type == "ldap")
    }
    .ok_or(ApiError(CoreError::NotFound {
        entity: "AuthProvider",
    }))?;

    let cfg = parse_ldap_config(&provider).map_err(ApiError)?;
    let verified = state
        .0
        .ldap
        .authenticate(&cfg, &req.login, &req.password)
        .await
        .map_err(ApiError)?;

    let user = ExternalIdentityRepo::resolve_or_provision(
        &state.0.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: provider.id,
            external_subject: &verified.external_subject,
            login: &verified.login,
            email: &verified.email,
            email_verified: verified.email_verified,
            require_verified_email_for_auto_link: false,
            firstname: &verified.firstname,
            lastname: &verified.lastname,
            raw_claims: &verified.raw_claims,
            allow_onthefly_register: cfg.onthefly_register,
        },
    )
    .await
    .map_err(|e| match e {
        openhelm_db::DbError::Validation(msg) => ApiError(CoreError::Forbidden(msg)),
        other => ApiError::from(other),
    })?;

    if !user.parsed_status().is_login_allowed() {
        return Err(ApiError(CoreError::AccountNotActive {
            status: user.status,
        }));
    }

    UserRepo::record_login_success(&state.0.pool, org_id, user.id).await?;
    let (token, _) = state
        .0
        .jwt
        .issue_token(UserId::new(user.id), OrgId::new(user.org_id), user.admin)
        .map_err(ApiError)?;

    Ok(Json(LoginResponse {
        access_token: token,
        token_type: "Bearer".to_string(),
        expires_in: state.0.jwt.ttl_seconds(),
        user: AuthUserSummary::from(&user),
    }))
}

fn parse_saml_config(row: &AuthProviderRow) -> Result<SamlProviderConfig, CoreError> {
    if row.provider_type != "saml" {
        return Err(CoreError::NotFound {
            entity: "AuthProvider",
        });
    }
    let opts = row.options.as_object().ok_or_else(|| {
        CoreError::Internal("SAML provider options must be a JSON object".into())
    })?;
    let opt_str = |keys: &[&str]| -> Option<String> {
        for k in keys {
            if let Some(s) = opts.get(*k).and_then(|v| v.as_str()).map(str::trim) {
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
        }
        None
    };

    let idp_sso_service_url = opt_str(&["idp_sso_service_url", "sso_url"]).unwrap_or_default();
    let idp_cert = opt_str(&["idp_cert", "certificate"]).unwrap_or_default();
    let name_identifier_format = opt_str(&["name_identifier_format"])
        .unwrap_or_else(|| "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress".to_string());
    let want_assertions_signed = match opts.get("want_assertions_signed") {
        None | Some(serde_json::Value::Null) => true,
        Some(serde_json::Value::Bool(true)) => true,
        Some(serde_json::Value::Bool(false)) => {
            return Err(CoreError::validation(
                "SAML 'want_assertions_signed' cannot be disabled",
            ));
        }
        Some(_) => {
            return Err(CoreError::validation(
                "SAML 'want_assertions_signed' must be boolean true",
            ));
        }
    };
    let allowed_clock_drift_secs = opts
        .get("allowed_clock_drift_secs")
        .and_then(|v| v.as_i64())
        .unwrap_or(60);

    Ok(SamlProviderConfig {
        id: AuthProviderId::new(row.id),
        org_id: OrgId::new(row.org_id),
        slug: row.slug.clone(),
        display_name: row.display_name.clone(),
        enabled: row.enabled,
        sp_entity_id: opt_str(&["sp_entity_id", "issuer"]),
        idp_entity_id: opt_str(&["idp_entity_id"]),
        idp_sso_service_url,
        idp_slo_service_url: opt_str(&["idp_slo_service_url"]),
        idp_cert,
        name_identifier_format,
        want_assertions_signed,
        allowed_clock_drift_secs,
        attr_login: opt_str(&["attr_login", "mapping_login"]).unwrap_or_else(|| "uid".to_string()),
        attr_mail: opt_str(&["attr_mail", "mapping_mail"]).unwrap_or_else(|| "email".to_string()),
        attr_firstname: opt_str(&["attr_firstname", "mapping_firstname"])
            .unwrap_or_else(|| "firstName".to_string()),
        attr_lastname: opt_str(&["attr_lastname", "mapping_lastname"])
            .unwrap_or_else(|| "lastName".to_string()),
        attr_uid: opt_str(&["attr_uid", "mapping_uid"]),
        limit_self_registration: row.limit_self_registration,
    })
}

fn resolve_saml_sp_urls(
    base_url: &str,
    slug: &str,
    cfg: &SamlProviderConfig,
) -> (String, String) {
    let base = base_url.trim_end_matches('/');
    let sp_entity_id = cfg
        .sp_entity_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("{base}/api/v1/auth/saml/{slug}/metadata"));
    let acs_url = format!("{base}/api/v1/auth/saml/{slug}/acs");
    (sp_entity_id, acs_url)
}

#[utoipa::path(
    get,
    path = "/saml/{slug}/metadata",
    tag = "auth",
    params(
        ("slug" = String, Path, description = "SAML Provider Slug"),
        ("org_slug" = Option<String>, Query, description = "Optional organization slug or ID")
    ),
    responses(
        (status = 200, description = "SAML SP XML metadata", content_type = "application/samlmetadata+xml"),
        (status = 404, description = "Provider not found or disabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn saml_metadata(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(query): Query<ListProvidersQuery>,
) -> ApiResult<Response> {
    let org_id = resolve_org_id(&state, &headers, query.org_slug.as_deref()).await?;
    let provider = AuthProviderRepo::get_by_slug(&state.0.pool, org_id, &slug)
        .await?
        .filter(|p| p.enabled && p.provider_type == "saml")
        .ok_or(ApiError(CoreError::NotFound {
            entity: "AuthProvider",
        }))?;
    let cfg = parse_saml_config(&provider).map_err(ApiError)?;
    let (sp_entity_id, acs_url) = resolve_saml_sp_urls(&state.0.config.base_url, &slug, &cfg);
    let xml = SamlService::sp_metadata_xml(&sp_entity_id, &acs_url, &cfg.name_identifier_format);
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "application/samlmetadata+xml; charset=utf-8",
        )
        .body(axum::body::Body::from(xml))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}

#[utoipa::path(
    get,
    path = "/saml/{slug}/login",
    tag = "auth",
    params(("slug" = String, Path, description = "SAML Provider Slug")),
    responses(
        (status = 307, description = "Redirect to SAML IdP SSO URL"),
        (status = 200, description = "SAML authorization URL JSON when mode=json", body = SamlLoginJsonResponse),
        (status = 404, description = "Provider not found or disabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn saml_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(query): Query<SamlLoginQuery>,
) -> ApiResult<Response> {
    let org_id = resolve_org_id(&state, &headers, query.org_slug.as_deref()).await?;
    let provider = AuthProviderRepo::get_by_slug(&state.0.pool, org_id, &slug)
        .await?
        .filter(|p| p.enabled && p.provider_type == "saml")
        .ok_or(ApiError(CoreError::NotFound {
            entity: "AuthProvider",
        }))?;

    let cfg = parse_saml_config(&provider).map_err(ApiError)?;
    let allowed_origins: Vec<String> = provider
        .options
        .get("allowed_redirect_origins")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let redirect_uri = match query.redirect_uri {
        Some(raw) => validate_oidc_redirect_uri(&raw, &state.0.config.base_url, &allowed_origins)
            .map_err(ApiError)?,
        None => format!(
            "{}/auth/saml/callback",
            state.0.config.base_url.trim_end_matches('/'),
        ),
    };

    let (sp_entity_id, acs_url) = resolve_saml_sp_urls(&state.0.config.base_url, &slug, &cfg);
    let start = state
        .0
        .saml
        .start_login(&cfg, &sp_entity_id, &acs_url)
        .map_err(ApiError)?;

    let expires_at = Utc::now() + Duration::minutes(10);
    SamlAuthStateRepo::insert(
        &state.0.pool,
        &start.request_id,
        &start.relay_state,
        provider.id,
        org_id,
        Some(&redirect_uri),
        expires_at,
    )
    .await?;

    if query.mode.as_deref() == Some("json") {
        return Ok(Json(SamlLoginJsonResponse {
            authorization_url: start.redirect_url,
            request_id: start.request_id,
            relay_state: start.relay_state,
        })
        .into_response());
    }

    Ok(Redirect::temporary(&start.redirect_url).into_response())
}

#[utoipa::path(
    post,
    path = "/saml/{slug}/acs",
    tag = "auth",
    params(("slug" = String, Path, description = "SAML Provider Slug")),
    responses(
        (status = 303, description = "Redirect to frontend callback with access token fragment"),
        (status = 200, description = "SAML login JSON when Accept: application/json", body = LoginResponse),
        (status = 401, description = "SAML assertion invalid or state expired", body = openhelm_core::ErrorResponse),
        (status = 403, description = "User inactive or registration disabled", body = openhelm_core::ErrorResponse),
    )
)]
pub async fn saml_acs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(query): Query<SamlAcsQuery>,
    Form(form): Form<SamlAcsForm>,
) -> ApiResult<Response> {
    let in_response_to =
        SamlService::extract_in_response_to(&form.saml_response).map_err(ApiError)?;

    let saved_state =
        SamlAuthStateRepo::get_active_by_request_id(&state.0.pool, &in_response_to)
            .await?
            .ok_or(ApiError(CoreError::Unauthorized(
                "SAML auth state expired, missing, or already consumed".into(),
            )))?;

    if !saved_state.relay_state.is_empty() {
        let provided_relay = form.relay_state.as_deref().map(str::trim);
        if provided_relay != Some(saved_state.relay_state.as_str()) {
            return Err(ApiError(CoreError::Unauthorized(
                "SAML RelayState mismatch".into(),
            )));
        }
    }

    let org_id = saved_state.org_id;
    let provider =
        AuthProviderRepo::get_by_id(&state.0.pool, org_id, saved_state.auth_provider_id)
            .await?
            .filter(|p| p.enabled && p.provider_type == "saml" && p.slug == slug)
            .ok_or(ApiError(CoreError::NotFound {
                entity: "AuthProvider",
            }))?;

    let cfg = parse_saml_config(&provider).map_err(ApiError)?;
    let (sp_entity_id, acs_url) = resolve_saml_sp_urls(&state.0.config.base_url, &slug, &cfg);

    let verified = state
        .0
        .saml
        .verify_and_extract(
            &cfg,
            &form.saml_response,
            &sp_entity_id,
            &acs_url,
            &saved_state.request_id,
        )
        .map_err(ApiError)?;

    let consumed_state =
        SamlAuthStateRepo::consume_by_request_id(&state.0.pool, &in_response_to)
            .await?
            .ok_or(ApiError(CoreError::Unauthorized(
                "SAML auth state expired, missing, or already consumed".into(),
            )))?;

    let user = ExternalIdentityRepo::resolve_or_provision(
        &state.0.pool,
        org_id,
        ExternalIdentityInput {
            auth_provider_id: provider.id,
            external_subject: &verified.external_subject,
            login: &verified.login,
            email: &verified.email,
            email_verified: verified.email_verified,
            require_verified_email_for_auto_link: false,
            firstname: &verified.firstname,
            lastname: &verified.lastname,
            raw_claims: &verified.raw_claims,
            allow_onthefly_register: !provider.limit_self_registration,
        },
    )
    .await
    .map_err(|e| match e {
        openhelm_db::DbError::Validation(msg) => ApiError(CoreError::Forbidden(msg)),
        other => ApiError::from(other),
    })?;

    if !user.parsed_status().is_login_allowed() {
        return Err(ApiError(CoreError::AccountNotActive {
            status: user.status,
        }));
    }

    UserRepo::record_login_success(&state.0.pool, org_id, user.id).await?;
    let (token, _) = state
        .0
        .jwt
        .issue_token(UserId::new(user.id), OrgId::new(user.org_id), user.admin)
        .map_err(ApiError)?;

    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let wants_json = query.mode.as_deref() == Some("json")
        || (accept.contains("application/json") && !accept.contains("text/html"));

    if wants_json {
        return Ok(Json(LoginResponse {
            access_token: token,
            token_type: "Bearer".to_string(),
            expires_in: state.0.jwt.ttl_seconds(),
            user: AuthUserSummary::from(&user),
        })
        .into_response());
    }

    let base_redir = consumed_state.redirect_uri.unwrap_or_else(|| {
        format!(
            "{}/auth/saml/callback",
            state.0.config.base_url.trim_end_matches('/')
        )
    });
    let target = format!("{base_redir}#access_token={token}");
    Ok(Redirect::to(&target).into_response())
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_providers))
        .routes(routes!(login))
        .routes(routes!(logout))
        .routes(routes!(me, update_me))
        .routes(routes!(totp_setup))
        .routes(routes!(totp_verify, totp_disable))
        .routes(routes!(list_tokens, create_token))
        .routes(routes!(delete_token))
        .routes(routes!(oidc_login))
        .routes(routes!(oidc_callback))
        .routes(routes!(ldap_login))
        .routes(routes!(saml_metadata))
        .routes(routes!(saml_login))
        .routes(routes!(saml_acs))
        .routes(routes!(password_reset_request))
        .routes(routes!(password_reset_confirm))
}

// ---------- Password reset (email) ----------

#[derive(Debug, Deserialize, ToSchema)]
pub struct PasswordResetRequest {
    pub login: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PasswordResetConfirm {
    pub token: String,
    pub new_password: String,
}

fn sha256_hex(s: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// Always returns 200 (no account enumeration). If the account exists and
/// has an email address, a single-use token valid for 60 minutes is mailed.
#[utoipa::path(post, path = "/password-reset/request", request_body = PasswordResetRequest,
    responses((status = 200, description = "If the account exists, a reset email was sent")))]
pub async fn password_reset_request(
    State(state): State<AppState>,
    Json(req): Json<PasswordResetRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let org_id = state.0.config.default_org_id;
    if let Ok(Some(user)) =
        UserRepo::get_by_login_or_email(&state.0.pool, org_id, &req.login).await
    {
        if !user.mail.trim().is_empty() && user.status == "active" {
            let token = format!("oh_rst_{}", uuid::Uuid::new_v4().simple());
            let _ = sqlx::query(
                "INSERT INTO password_reset_tokens (org_id, user_id, token_hash, expires_at)
                 VALUES ($1, $2, $3, NOW() + INTERVAL '60 minutes')",
            )
            .bind(org_id)
            .bind(user.id)
            .bind(sha256_hex(&token))
            .execute(&state.0.pool)
            .await;
            let link = format!(
                "{}/reset-password?token={}",
                state.0.config.base_url.trim_end_matches('/'),
                token
            );
            let body = format!(
                "Hello {},\n\nA password reset was requested for your OpenHelm account ({}).\n\
                 Open this link within 60 minutes to set a new password:\n\n{}\n\n\
                 If you did not request this, ignore this email.\n",
                user.login, user.login, link
            );
            let _ = crate::mail::send_mail(
                state.0.config.smtp.as_ref(),
                &user.mail,
                "OpenHelm password reset",
                &body,
            )
            .await;
        }
    }
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

#[utoipa::path(post, path = "/password-reset/confirm", request_body = PasswordResetConfirm,
    responses((status = 200, description = "Password updated"),
              (status = 422, description = "Invalid or expired token")))]
pub async fn password_reset_confirm(
    State(state): State<AppState>,
    Json(req): Json<PasswordResetConfirm>,
) -> ApiResult<Json<serde_json::Value>> {
    if req.new_password.len() < 10 {
        return Err(ApiError(CoreError::validation(
            "Password must be at least 10 characters",
        )));
    }
    let row: Option<(i64, i64, i64)> = sqlx::query_as(
        "UPDATE password_reset_tokens SET used_at = NOW()
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > NOW()
         RETURNING id, org_id, user_id",
    )
    .bind(sha256_hex(&req.token))
    .fetch_optional(&state.0.pool)
    .await
    .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    let Some((_, org_id, user_id)) = row else {
        return Err(ApiError(CoreError::validation(
            "Invalid or expired reset token",
        )));
    };
    let hash = openhelm_auth::hash_password_argon2(req.new_password)
        .await
        .map_err(ApiError)?;
    // Invalidate sibling reset tokens and revoke existing sessions.
    let _ = sqlx::query(
        "UPDATE password_reset_tokens SET used_at = NOW()
         WHERE org_id = $1 AND user_id = $2 AND used_at IS NULL",
    )
    .bind(org_id)
    .bind(user_id)
    .execute(&state.0.pool)
    .await;
    // Revoke personal access tokens (JWT sessions are per-jti and expire
    // within OPENHELM_JWT_TTL_SECS; there is no per-user session index).
    let _ = sqlx::query(
        "UPDATE personal_access_tokens SET revoked_at = NOW()
         WHERE org_id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(org_id)
    .bind(user_id)
    .execute(&state.0.pool)
    .await;
    UserCredentialRepo::upsert_password(&state.0.pool, org_id, user_id, "argon2id", &hash)
        .await
        .map_err(|e| ApiError(CoreError::Internal(e.to_string())))?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}
