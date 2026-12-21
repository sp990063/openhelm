use crate::DbError;
use chrono::{DateTime, Utc};
use openhelm_auth::{ScimIdentityInput, ScimUserFilter};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ScimClientRow {
    pub id: i64,
    pub org_id: i64,
    pub auth_provider_id: i64,
    pub name: String,
    pub token_prefix: String,
    pub enabled: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ScimClientAuthRecord {
    pub client_id: i64,
    pub org_id: i64,
    pub auth_provider_id: i64,
}

pub struct ScimClientRepo;

impl ScimClientRepo {
    pub async fn list(pool: &PgPool, org_id: i64) -> Result<Vec<ScimClientRow>, DbError> {
        let rows = sqlx::query_as::<_, ScimClientRow>(
            "SELECT id, org_id, auth_provider_id, name, token_prefix, enabled,
                    last_used_at, created_by, created_at, updated_at
             FROM scim_clients
             WHERE org_id = $1
             ORDER BY id DESC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        client_id: i64,
    ) -> Result<Option<ScimClientRow>, DbError> {
        let row = sqlx::query_as::<_, ScimClientRow>(
            "SELECT id, org_id, auth_provider_id, name, token_prefix, enabled,
                    last_used_at, created_by, created_at, updated_at
             FROM scim_clients
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(client_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        creator_id: i64,
        name: &str,
        auth_provider_id: Option<i64>,
        token_prefix: &str,
        token_hash: &str,
        enabled: bool,
    ) -> Result<ScimClientRow, DbError> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(DbError::Validation("SCIM client name cannot be empty".into()));
        }

        let mut tx = pool.begin().await?;

        let eff_provider_id = match auth_provider_id {
            Some(pid) => {
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM auth_providers WHERE org_id = $1 AND id = $2 AND provider_type = 'scim'",
                )
                .bind(org_id)
                .bind(pid)
                .fetch_optional(&mut *tx)
                .await?;
                exists.ok_or(DbError::Validation(
                    "auth_provider_id must refer to an existing 'scim' auth provider in this organization".into(),
                ))?
            }
            None => {
                let short = Uuid::new_v4().simple().to_string();
                let slug = format!("scim-{}", &short[..12]);
                let display_name = format!("{trimmed_name} (SCIM {})", &short[..6]);
                sqlx::query_scalar::<_, i64>(
                    "INSERT INTO auth_providers (org_id, provider_type, slug, display_name, enabled, limit_self_registration, options, creator_id)
                     VALUES ($1, 'scim', $2, $3, TRUE, FALSE, '{}'::jsonb, $4)
                     RETURNING id",
                )
                .bind(org_id)
                .bind(slug)
                .bind(display_name)
                .bind(creator_id)
                .fetch_one(&mut *tx)
                .await?
            }
        };

        let row = sqlx::query_as::<_, ScimClientRow>(
            "INSERT INTO scim_clients (org_id, auth_provider_id, name, token_prefix, token_hash, enabled, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING id, org_id, auth_provider_id, name, token_prefix, enabled,
                       last_used_at, created_by, created_at, updated_at",
        )
        .bind(org_id)
        .bind(eff_provider_id)
        .bind(trimmed_name)
        .bind(token_prefix)
        .bind(token_hash)
        .bind(enabled)
        .bind(creator_id)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        client_id: i64,
        name: Option<String>,
        enabled: Option<bool>,
    ) -> Result<ScimClientRow, DbError> {
        let trimmed_name = match name {
            Some(n) => {
                let t = n.trim().to_string();
                if t.is_empty() {
                    return Err(DbError::Validation("SCIM client name cannot be empty".into()));
                }
                Some(t)
            }
            None => None,
        };

        let row = sqlx::query_as::<_, ScimClientRow>(
            "UPDATE scim_clients
             SET name = COALESCE($3, name),
                 enabled = COALESCE($4, enabled),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, auth_provider_id, name, token_prefix, enabled,
                       last_used_at, created_by, created_at, updated_at",
        )
        .bind(org_id)
        .bind(client_id)
        .bind(trimmed_name)
        .bind(enabled)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("ScimClient"))?;
        Ok(row)
    }

    pub async fn rotate_token(
        pool: &PgPool,
        org_id: i64,
        client_id: i64,
        token_prefix: &str,
        token_hash: &str,
    ) -> Result<ScimClientRow, DbError> {
        let row = sqlx::query_as::<_, ScimClientRow>(
            "UPDATE scim_clients
             SET token_prefix = $3,
                 token_hash = $4,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, auth_provider_id, name, token_prefix, enabled,
                       last_used_at, created_by, created_at, updated_at",
        )
        .bind(org_id)
        .bind(client_id)
        .bind(token_prefix)
        .bind(token_hash)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("ScimClient"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, client_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM scim_clients WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(client_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("ScimClient"));
        }
        Ok(())
    }

    pub async fn find_active_by_hash(
        pool: &PgPool,
        token_hash: &str,
    ) -> Result<Option<ScimClientAuthRecord>, DbError> {
        let row = sqlx::query_as::<_, ScimClientAuthRecord>(
            "SELECT sc.id AS client_id, sc.org_id, sc.auth_provider_id
             FROM scim_clients sc
             INNER JOIN auth_providers ap
                 ON ap.org_id = sc.org_id AND ap.id = sc.auth_provider_id
             WHERE sc.token_hash = $1
               AND sc.enabled = TRUE
               AND ap.enabled = TRUE",
        )
        .bind(token_hash)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn touch_last_used(
        pool: &PgPool,
        org_id: i64,
        client_id: i64,
    ) -> Result<(), DbError> {
        sqlx::query("UPDATE scim_clients SET last_used_at = NOW() WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(client_id)
            .execute(pool)
            .await?;
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct ScimUserRecord {
    pub id: i64,
    pub org_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub status: String,
    pub external_subject: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct ScimUserRepo;

/// SCIM 2.0 User repository.
/// INVARIANT: Strictly touches ONLY `users.{login, firstname, lastname, mail, status}` (with
/// `admin = FALSE` on creation and never mutated on update) and `external_identities`.
/// NEVER writes, modifies, or clears `groups`, `group_members`, `org_memberships`,
/// `project_memberships`, `project_member_roles`, or `users.admin`.
impl ScimUserRepo {
    pub async fn list_users(
        pool: &PgPool,
        org_id: i64,
        auth_provider_id: i64,
        filter: &ScimUserFilter,
        start_index: i64,
        count: i64,
    ) -> Result<(Vec<ScimUserRecord>, i64), DbError> {
        let limit = count.clamp(0, 200);
        let offset = (start_index.max(1) - 1).max(0);

        let (total, rows) = match filter {
            ScimUserFilter::All => {
                let total: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM users WHERE org_id = $1 AND status <> 'deleted'",
                )
                .bind(org_id)
                .fetch_one(pool)
                .await?;
                let rows = sqlx::query_as::<_, ScimUserRecord>(
                    "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                            ei.external_subject, u.created_at, u.updated_at
                     FROM users u
                     LEFT JOIN external_identities ei
                         ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
                     WHERE u.org_id = $1 AND u.status <> 'deleted'
                     ORDER BY u.id ASC
                     LIMIT $3 OFFSET $4",
                )
                .bind(org_id)
                .bind(auth_provider_id)
                .bind(limit)
                .bind(offset)
                .fetch_all(pool)
                .await?;
                (total, rows)
            }
            ScimUserFilter::UserNameEq(uname) => {
                let total: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM users
                     WHERE org_id = $1 AND status <> 'deleted' AND LOWER(login) = LOWER($2)",
                )
                .bind(org_id)
                .bind(uname.trim())
                .fetch_one(pool)
                .await?;
                let rows = sqlx::query_as::<_, ScimUserRecord>(
                    "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                            ei.external_subject, u.created_at, u.updated_at
                     FROM users u
                     LEFT JOIN external_identities ei
                         ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
                     WHERE u.org_id = $1 AND u.status <> 'deleted' AND LOWER(u.login) = LOWER($3)
                     ORDER BY u.id ASC
                     LIMIT $4 OFFSET $5",
                )
                .bind(org_id)
                .bind(auth_provider_id)
                .bind(uname.trim())
                .bind(limit)
                .bind(offset)
                .fetch_all(pool)
                .await?;
                (total, rows)
            }
            ScimUserFilter::ExternalIdEq(ext_id) => {
                let total: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*)
                     FROM users u
                     INNER JOIN external_identities ei
                         ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
                     WHERE u.org_id = $1 AND u.status <> 'deleted' AND ei.external_subject = $3",
                )
                .bind(org_id)
                .bind(auth_provider_id)
                .bind(ext_id.trim())
                .fetch_one(pool)
                .await?;
                let rows = sqlx::query_as::<_, ScimUserRecord>(
                    "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                            ei.external_subject, u.created_at, u.updated_at
                     FROM users u
                     INNER JOIN external_identities ei
                         ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
                     WHERE u.org_id = $1 AND u.status <> 'deleted' AND ei.external_subject = $3
                     ORDER BY u.id ASC
                     LIMIT $4 OFFSET $5",
                )
                .bind(org_id)
                .bind(auth_provider_id)
                .bind(ext_id.trim())
                .bind(limit)
                .bind(offset)
                .fetch_all(pool)
                .await?;
                (total, rows)
            }
            ScimUserFilter::EmailEq(mail) => {
                let total: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM users
                     WHERE org_id = $1 AND status <> 'deleted' AND LOWER(mail) = LOWER($2)",
                )
                .bind(org_id)
                .bind(mail.trim())
                .fetch_one(pool)
                .await?;
                let rows = sqlx::query_as::<_, ScimUserRecord>(
                    "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                            ei.external_subject, u.created_at, u.updated_at
                     FROM users u
                     LEFT JOIN external_identities ei
                         ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
                     WHERE u.org_id = $1 AND u.status <> 'deleted' AND LOWER(u.mail) = LOWER($3)
                     ORDER BY u.id ASC
                     LIMIT $4 OFFSET $5",
                )
                .bind(org_id)
                .bind(auth_provider_id)
                .bind(mail.trim())
                .bind(limit)
                .bind(offset)
                .fetch_all(pool)
                .await?;
                (total, rows)
            }
            ScimUserFilter::ActiveEq(active) => {
                let cond_sql = if *active {
                    "u.status = 'active'"
                } else {
                    "u.status <> 'active' AND u.status <> 'deleted'"
                };
                let count_q = format!("SELECT COUNT(*) FROM users u WHERE u.org_id = $1 AND {cond_sql}");
                let total: i64 = sqlx::query_scalar(&count_q)
                    .bind(org_id)
                    .fetch_one(pool)
                    .await?;
                let list_q = format!(
                    "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                            ei.external_subject, u.created_at, u.updated_at
                     FROM users u
                     LEFT JOIN external_identities ei
                         ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
                     WHERE u.org_id = $1 AND {cond_sql}
                     ORDER BY u.id ASC
                     LIMIT $3 OFFSET $4"
                );
                let rows = sqlx::query_as::<_, ScimUserRecord>(&list_q)
                    .bind(org_id)
                    .bind(auth_provider_id)
                    .bind(limit)
                    .bind(offset)
                    .fetch_all(pool)
                    .await?;
                (total, rows)
            }
        };

        Ok((rows, total))
    }

    pub async fn get_user_by_id(
        pool: &PgPool,
        org_id: i64,
        auth_provider_id: i64,
        user_id: i64,
    ) -> Result<Option<ScimUserRecord>, DbError> {
        let row = sqlx::query_as::<_, ScimUserRecord>(
            "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                    ei.external_subject, u.created_at, u.updated_at
             FROM users u
             LEFT JOIN external_identities ei
                 ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
             WHERE u.org_id = $1 AND u.id = $3 AND u.status <> 'deleted'",
        )
        .bind(org_id)
        .bind(auth_provider_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create_user(
        pool: &PgPool,
        org_id: i64,
        auth_provider_id: i64,
        input: &ScimIdentityInput,
    ) -> Result<ScimUserRecord, DbError> {
        let mut tx = pool.begin().await?;

        let dup_login: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM users WHERE org_id = $1 AND LOWER(login) = LOWER($2)",
        )
        .bind(org_id)
        .bind(input.user_name.trim())
        .fetch_optional(&mut *tx)
        .await?;
        if dup_login.is_some() {
            return Err(DbError::Conflict(format!(
                "User with userName '{}' already exists",
                input.user_name.trim()
            )));
        }

        if let Some(ext_id) = input.external_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let dup_ext: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM external_identities
                 WHERE org_id = $1 AND auth_provider_id = $2 AND external_subject = $3",
            )
            .bind(org_id)
            .bind(auth_provider_id)
            .bind(ext_id)
            .fetch_optional(&mut *tx)
            .await?;
            if dup_ext.is_some() {
                return Err(DbError::Conflict(format!(
                    "User with externalId '{ext_id}' already exists"
                )));
            }
        }

        let status = if input.active { "active" } else { "locked" };
        let user_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (org_id, login, firstname, lastname, mail, admin, status, language)
             VALUES ($1, $2, $3, $4, $5, FALSE, $6, 'en')
             RETURNING id",
        )
        .bind(org_id)
        .bind(input.user_name.trim())
        .bind(input.firstname.trim())
        .bind(input.lastname.trim())
        .bind(input.email.trim())
        .bind(status)
        .fetch_one(&mut *tx)
        .await?;

        if let Some(ext_id) = input.external_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            sqlx::query(
                "INSERT INTO external_identities (org_id, user_id, auth_provider_id, external_subject, raw_claims, last_synced_at)
                 VALUES ($1, $2, $3, $4, $5, NOW())",
            )
            .bind(org_id)
            .bind(user_id)
            .bind(auth_provider_id)
            .bind(ext_id)
            .bind(&input.raw_claims)
            .execute(&mut *tx)
            .await?;
        }

        let row = sqlx::query_as::<_, ScimUserRecord>(
            "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                    ei.external_subject, u.created_at, u.updated_at
             FROM users u
             LEFT JOIN external_identities ei
                 ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
             WHERE u.org_id = $1 AND u.id = $3",
        )
        .bind(org_id)
        .bind(auth_provider_id)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(row)
    }

    pub async fn replace_user(
        pool: &PgPool,
        org_id: i64,
        auth_provider_id: i64,
        user_id: i64,
        input: &ScimIdentityInput,
    ) -> Result<ScimUserRecord, DbError> {
        let mut tx = pool.begin().await?;

        let existing: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted' FOR UPDATE",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        if existing.is_none() {
            return Err(DbError::NotFound("User"));
        }

        let status = if input.active { "active" } else { "locked" };
        // NOTE: `admin` is NEVER modified by SCIM
        sqlx::query(
            "UPDATE users
             SET login = $3,
                 firstname = $4,
                 lastname = $5,
                 mail = $6,
                 status = $7,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(input.user_name.trim())
        .bind(input.firstname.trim())
        .bind(input.lastname.trim())
        .bind(input.email.trim())
        .bind(status)
        .execute(&mut *tx)
        .await?;

        match input.external_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(ext_id) => {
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
                .bind(user_id)
                .bind(auth_provider_id)
                .bind(ext_id)
                .bind(&input.raw_claims)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query(
                    "DELETE FROM external_identities
                     WHERE org_id = $1 AND user_id = $2 AND auth_provider_id = $3",
                )
                .bind(org_id)
                .bind(user_id)
                .bind(auth_provider_id)
                .execute(&mut *tx)
                .await?;
            }
        }

        let row = sqlx::query_as::<_, ScimUserRecord>(
            "SELECT u.id, u.org_id, u.login, u.firstname, u.lastname, u.mail, u.status,
                    ei.external_subject, u.created_at, u.updated_at
             FROM users u
             LEFT JOIN external_identities ei
                 ON ei.org_id = u.org_id AND ei.user_id = u.id AND ei.auth_provider_id = $2
             WHERE u.org_id = $1 AND u.id = $3",
        )
        .bind(org_id)
        .bind(auth_provider_id)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(row)
    }

    pub async fn delete_user(
        pool: &PgPool,
        org_id: i64,
        auth_provider_id: i64,
        user_id: i64,
    ) -> Result<(), DbError> {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "UPDATE users
             SET status = 'deleted', updated_at = NOW()
             WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
        )
        .bind(org_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("User"));
        }

        sqlx::query(
            "UPDATE personal_access_tokens SET revoked_at = NOW()
             WHERE org_id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(org_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "DELETE FROM external_identities
             WHERE org_id = $1 AND user_id = $2 AND auth_provider_id = $3",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(auth_provider_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(())
    }
}
