use crate::repos::UserRow;
use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct AuthProviderRow {
    pub id: i64,
    pub org_id: i64,
    pub provider_type: String,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub limit_self_registration: bool,
    pub options: serde_json::Value,
    pub creator_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateAuthProvider {
    pub provider_type: String,
    pub slug: String,
    pub display_name: String,
    pub enabled: bool,
    pub limit_self_registration: bool,
    pub options: serde_json::Value,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateAuthProvider {
    pub display_name: Option<String>,
    pub enabled: Option<bool>,
    pub limit_self_registration: Option<bool>,
    pub options: Option<serde_json::Value>,
}

pub struct AuthProviderRepo;

impl AuthProviderRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        include_disabled: bool,
    ) -> Result<Vec<AuthProviderRow>, DbError> {
        let rows = if include_disabled {
            sqlx::query_as::<_, AuthProviderRow>(
                "SELECT id, org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id, created_at, updated_at
                 FROM auth_providers WHERE org_id = $1 ORDER BY id ASC",
            )
            .bind(org_id)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_as::<_, AuthProviderRow>(
                "SELECT id, org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id, created_at, updated_at
                 FROM auth_providers WHERE org_id = $1 AND enabled = TRUE ORDER BY id ASC",
            )
            .bind(org_id)
            .fetch_all(pool)
            .await?
        };
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        provider_id: i64,
    ) -> Result<Option<AuthProviderRow>, DbError> {
        let row = sqlx::query_as::<_, AuthProviderRow>(
            "SELECT id, org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id, created_at, updated_at
             FROM auth_providers WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(provider_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_by_slug(
        pool: &PgPool,
        org_id: i64,
        slug: &str,
    ) -> Result<Option<AuthProviderRow>, DbError> {
        let row = sqlx::query_as::<_, AuthProviderRow>(
            "SELECT id, org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id, created_at, updated_at
             FROM auth_providers WHERE org_id = $1 AND slug = $2",
        )
        .bind(org_id)
        .bind(slug)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        creator_id: i64,
        input: CreateAuthProvider,
    ) -> Result<AuthProviderRow, DbError> {
        let row = sqlx::query_as::<_, AuthProviderRow>(
            "INSERT INTO auth_providers (org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             RETURNING id, org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.provider_type)
        .bind(input.slug)
        .bind(input.display_name)
        .bind(input.enabled)
        .bind(input.limit_self_registration)
        .bind(input.options)
        .bind(creator_id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        provider_id: i64,
        input: UpdateAuthProvider,
    ) -> Result<AuthProviderRow, DbError> {
        let row = sqlx::query_as::<_, AuthProviderRow>(
            "UPDATE auth_providers
             SET display_name = COALESCE($3, display_name),
                 enabled = COALESCE($4, enabled),
                 limit_self_registration = COALESCE($5, limit_self_registration),
                 options = COALESCE($6, options),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id, created_at, updated_at",
        )
        .bind(org_id)
        .bind(provider_id)
        .bind(input.display_name)
        .bind(input.enabled)
        .bind(input.limit_self_registration)
        .bind(input.options)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("AuthProvider"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, provider_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM auth_providers WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(provider_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("AuthProvider"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ExternalIdentityRow {
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub auth_provider_id: i64,
    pub external_subject: String,
    pub raw_claims: serde_json::Value,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct ExternalIdentityInput<'a> {
    pub auth_provider_id: i64,
    pub external_subject: &'a str,
    pub login: &'a str,
    pub email: &'a str,
    pub email_verified: Option<bool>,
    pub require_verified_email_for_auto_link: bool,
    pub firstname: &'a str,
    pub lastname: &'a str,
    pub raw_claims: &'a serde_json::Value,
    pub allow_onthefly_register: bool,
}

pub struct ExternalIdentityRepo;

impl ExternalIdentityRepo {
    pub async fn find_by_subject(
        pool: &PgPool,
        org_id: i64,
        auth_provider_id: i64,
        external_subject: &str,
    ) -> Result<Option<ExternalIdentityRow>, DbError> {
        let row = sqlx::query_as::<_, ExternalIdentityRow>(
            "SELECT id, org_id, user_id, auth_provider_id, external_subject, raw_claims, last_synced_at, created_at, updated_at
             FROM external_identities
             WHERE org_id = $1 AND auth_provider_id = $2 AND external_subject = $3",
        )
        .bind(org_id)
        .bind(auth_provider_id)
        .bind(external_subject)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn list_for_user(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Vec<ExternalIdentityRow>, DbError> {
        let rows = sqlx::query_as::<_, ExternalIdentityRow>(
            "SELECT id, org_id, user_id, auth_provider_id, external_subject, raw_claims, last_synced_at, created_at, updated_at
             FROM external_identities
             WHERE org_id = $1 AND user_id = $2
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    /// Resolves or provisions an external identity strictly inside `users` and `external_identities`.
    /// INVARIANT: NEVER writes, modifies, or clears `groups`, `group_members`, `org_memberships`,
    /// `project_memberships`, `role_permissions`, or `users.admin`.
    pub async fn resolve_or_provision(
        pool: &PgPool,
        org_id: i64,
        input: ExternalIdentityInput<'_>,
    ) -> Result<UserRow, DbError> {
        let mut tx = pool.begin().await?;

        let existing_link = sqlx::query_as::<_, ExternalIdentityRow>(
            "SELECT id, org_id, user_id, auth_provider_id, external_subject, raw_claims, last_synced_at, created_at, updated_at
             FROM external_identities
             WHERE org_id = $1 AND auth_provider_id = $2 AND external_subject = $3",
        )
        .bind(org_id)
        .bind(input.auth_provider_id)
        .bind(input.external_subject)
        .fetch_optional(&mut *tx)
        .await?;

        let user = if let Some(link) = existing_link {
            sqlx::query(
                "UPDATE external_identities
                 SET raw_claims = $2, last_synced_at = NOW(), updated_at = NOW()
                 WHERE id = $1",
            )
            .bind(link.id)
            .bind(input.raw_claims)
            .execute(&mut *tx)
            .await?;

            sqlx::query_as::<_, UserRow>(
                "SELECT id, org_id, login, firstname, lastname, mail, admin, status, language,
                        last_login_on, failed_login_count, last_failed_login_on, first_login,
                        force_password_change, created_at, updated_at
                 FROM users
                 WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(link.user_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(DbError::NotFound("User"))?
        } else {
            if input.email_verified == Some(false) {
                return Err(DbError::Validation(
                    "External identity email is explicitly unverified".into(),
                ));
            }
            let matched_user = sqlx::query_as::<_, UserRow>(
                "SELECT id, org_id, login, firstname, lastname, mail, admin, status, language,
                        last_login_on, failed_login_count, last_failed_login_on, first_login,
                        force_password_change, created_at, updated_at
                 FROM users
                 WHERE org_id = $1
                   AND (LOWER(login) = LOWER($2) OR ($3 <> '' AND LOWER(mail) = LOWER($3)))
                 ORDER BY (LOWER(login) = LOWER($2)) DESC, id ASC
                 LIMIT 1",
            )
            .bind(org_id)
            .bind(input.login.trim())
            .bind(input.email.trim())
            .fetch_optional(&mut *tx)
            .await?;

            let user = if let Some(u) = matched_user {
                if u.admin {
                    return Err(DbError::Validation(
                        "Automatic external identity linking onto administrator accounts is forbidden"
                            .into(),
                    ));
                }
                if input.require_verified_email_for_auto_link
                    && !input.email.trim().is_empty()
                    && input.email_verified != Some(true)
                {
                    return Err(DbError::Validation(
                        "External email must be verified before auto-linking to an existing account"
                            .into(),
                    ));
                }
                u
            } else {
                if !input.allow_onthefly_register {
                    return Err(DbError::Validation(
                        "User not registered and on-the-fly registration is disabled".into(),
                    ));
                }
                sqlx::query_as::<_, UserRow>(
                    "INSERT INTO users (org_id, login, firstname, lastname, mail, admin, status, language)
                     VALUES ($1, $2, $3, $4, $5, FALSE, 'active', 'en')
                     RETURNING id, org_id, login, firstname, lastname, mail, admin, status, language,
                               last_login_on, failed_login_count, last_failed_login_on, first_login,
                               force_password_change, created_at, updated_at",
                )
                .bind(org_id)
                .bind(input.login.trim())
                .bind(input.firstname.trim())
                .bind(input.lastname.trim())
                .bind(input.email.trim())
                .fetch_one(&mut *tx)
                .await?
            };

            sqlx::query(
                "INSERT INTO external_identities (org_id, user_id, auth_provider_id, external_subject, raw_claims, last_synced_at)
                 VALUES ($1, $2, $3, $4, $5, NOW())
                 ON CONFLICT (org_id, user_id, auth_provider_id)
                 DO UPDATE SET external_subject = EXCLUDED.external_subject,
                               raw_claims = EXCLUDED.raw_claims,
                               last_synced_at = NOW(),
                               updated_at = NOW()",
            )
            .bind(org_id)
            .bind(user.id)
            .bind(input.auth_provider_id)
            .bind(input.external_subject)
            .bind(input.raw_claims)
            .execute(&mut *tx)
            .await?;

            user
        };

        tx.commit().await?;
        Ok(user)
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct OidcAuthStateRow {
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
    pub auth_provider_id: i64,
    pub org_id: i64,
    pub redirect_uri: Option<String>,
    pub expires_at: DateTime<Utc>,
}

pub struct OidcAuthStateRepo;

impl OidcAuthStateRepo {
    #[allow(clippy::too_many_arguments)]
    pub async fn insert(
        pool: &PgPool,
        state: &str,
        nonce: &str,
        pkce_verifier: &str,
        auth_provider_id: i64,
        org_id: i64,
        redirect_uri: Option<&str>,
        expires_at: DateTime<Utc>,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO oidc_auth_states (state, nonce, pkce_verifier, auth_provider_id, org_id, redirect_uri, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(state)
        .bind(nonce)
        .bind(pkce_verifier)
        .bind(auth_provider_id)
        .bind(org_id)
        .bind(redirect_uri)
        .bind(expires_at)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn consume_by_state(
        pool: &PgPool,
        state: &str,
    ) -> Result<Option<OidcAuthStateRow>, DbError> {
        let row = sqlx::query_as::<_, OidcAuthStateRow>(
            "DELETE FROM oidc_auth_states
             WHERE state = $1 AND expires_at > NOW()
             RETURNING state, nonce, pkce_verifier, auth_provider_id, org_id, redirect_uri, expires_at",
        )
        .bind(state)
        .fetch_optional(pool)
        .await?;

        let _ = sqlx::query("DELETE FROM oidc_auth_states WHERE expires_at <= NOW()")
            .execute(pool)
            .await;

        Ok(row)
    }

    pub async fn consume(
        pool: &PgPool,
        state: &str,
        org_id: i64,
        auth_provider_id: i64,
    ) -> Result<Option<OidcAuthStateRow>, DbError> {
        let row = sqlx::query_as::<_, OidcAuthStateRow>(
            "DELETE FROM oidc_auth_states
             WHERE state = $1 AND org_id = $2 AND auth_provider_id = $3 AND expires_at > NOW()
             RETURNING state, nonce, pkce_verifier, auth_provider_id, org_id, redirect_uri, expires_at",
        )
        .bind(state)
        .bind(org_id)
        .bind(auth_provider_id)
        .fetch_optional(pool)
        .await?;

        let _ = sqlx::query("DELETE FROM oidc_auth_states WHERE expires_at <= NOW()")
            .execute(pool)
            .await;

        Ok(row)
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct SamlAuthStateRow {
    pub request_id: String,
    pub relay_state: String,
    pub auth_provider_id: i64,
    pub org_id: i64,
    pub redirect_uri: Option<String>,
    pub expires_at: DateTime<Utc>,
}

pub struct SamlAuthStateRepo;

impl SamlAuthStateRepo {
    pub async fn insert(
        pool: &PgPool,
        request_id: &str,
        relay_state: &str,
        auth_provider_id: i64,
        org_id: i64,
        redirect_uri: Option<&str>,
        expires_at: DateTime<Utc>,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO saml_auth_states (request_id, relay_state, auth_provider_id, org_id, redirect_uri, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(request_id)
        .bind(relay_state)
        .bind(auth_provider_id)
        .bind(org_id)
        .bind(redirect_uri)
        .bind(expires_at)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn get_active_by_request_id(
        pool: &PgPool,
        request_id: &str,
    ) -> Result<Option<SamlAuthStateRow>, DbError> {
        let row = sqlx::query_as::<_, SamlAuthStateRow>(
            "SELECT request_id, relay_state, auth_provider_id, org_id, redirect_uri, expires_at
             FROM saml_auth_states
             WHERE request_id = $1 AND expires_at > NOW()",
        )
        .bind(request_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn consume_by_request_id(
        pool: &PgPool,
        request_id: &str,
    ) -> Result<Option<SamlAuthStateRow>, DbError> {
        let row = sqlx::query_as::<_, SamlAuthStateRow>(
            "DELETE FROM saml_auth_states
             WHERE request_id = $1 AND expires_at > NOW()
             RETURNING request_id, relay_state, auth_provider_id, org_id, redirect_uri, expires_at",
        )
        .bind(request_id)
        .fetch_optional(pool)
        .await?;

        let _ = sqlx::query("DELETE FROM saml_auth_states WHERE expires_at <= NOW()")
            .execute(pool)
            .await;

        Ok(row)
    }
}
