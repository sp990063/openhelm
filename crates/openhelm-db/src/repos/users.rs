use crate::{DbError, PageParams, PagedResult};
use chrono::{DateTime, Utc};
use openhelm_core::UserStatus;
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, Iden, Order, PostgresQueryBuilder, Query};
use sea_query_binder::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgExecutor, PgPool};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Iden)]
enum UsersIden {
    #[iden = "users"]
    Table,
    Id,
    OrgId,
    Login,
    Firstname,
    Lastname,
    Mail,
    Admin,
    Status,
    Language,
    LastLoginOn,
    FailedLoginCount,
    LastFailedLoginOn,
    FirstLogin,
    ForcePasswordChange,
    CreatedAt,
    UpdatedAt,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct UserRow {
    pub id: i64,
    pub org_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub admin: bool,
    pub status: String,
    pub language: String,
    pub last_login_on: Option<DateTime<Utc>>,
    pub failed_login_count: i32,
    pub last_failed_login_on: Option<DateTime<Utc>>,
    pub first_login: bool,
    pub force_password_change: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl UserRow {
    pub fn parsed_status(&self) -> UserStatus {
        UserStatus::try_from(self.status.as_str()).unwrap_or(UserStatus::Locked)
    }
}

#[derive(Debug, Clone, Default)]
pub struct UserFilter {
    pub q: Option<String>,
    pub status: Option<String>,
    pub search_mail: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CreateUser {
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub admin: bool,
    pub status: String,
    pub language: String,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateUser {
    pub firstname: Option<String>,
    pub lastname: Option<String>,
    pub mail: Option<String>,
    pub admin: Option<bool>,
    pub status: Option<String>,
    pub language: Option<String>,
}

pub struct UserRepo;

impl UserRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        filter: UserFilter,
        page: PageParams,
    ) -> Result<PagedResult<UserRow>, DbError> {
        let (page_num, page_size, offset) = page.normalized();

        let mut count_q = Query::select();
        count_q
            .expr(Expr::col(UsersIden::Id).count())
            .from(UsersIden::Table)
            .and_where(Expr::col(UsersIden::OrgId).eq(org_id));

        let mut list_q = Query::select();
        list_q
            .columns([
                UsersIden::Id,
                UsersIden::OrgId,
                UsersIden::Login,
                UsersIden::Firstname,
                UsersIden::Lastname,
                UsersIden::Mail,
                UsersIden::Admin,
                UsersIden::Status,
                UsersIden::Language,
                UsersIden::LastLoginOn,
                UsersIden::FailedLoginCount,
                UsersIden::LastFailedLoginOn,
                UsersIden::FirstLogin,
                UsersIden::ForcePasswordChange,
                UsersIden::CreatedAt,
                UsersIden::UpdatedAt,
            ])
            .from(UsersIden::Table)
            .and_where(Expr::col(UsersIden::OrgId).eq(org_id));

        if let Some(status) = filter.status.as_deref().filter(|s| !s.is_empty()) {
            count_q.and_where(Expr::col(UsersIden::Status).eq(status));
            list_q.and_where(Expr::col(UsersIden::Status).eq(status));
        }
        if let Some(q) = filter.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let pattern = format!("%{q}%");
            let mut cond = Expr::col(UsersIden::Login)
                .ilike(pattern.clone())
                .or(Expr::col(UsersIden::Firstname).ilike(pattern.clone()))
                .or(Expr::col(UsersIden::Lastname).ilike(pattern.clone()));
            if filter.search_mail.unwrap_or(true) {
                cond = cond.or(Expr::col(UsersIden::Mail).ilike(pattern));
            }
            count_q.and_where(cond.clone());
            list_q.and_where(cond);
        }

        let (count_sql, count_vals) = count_q.build_sqlx(PostgresQueryBuilder);
        let total: i64 = sqlx::query_scalar_with(&count_sql, count_vals)
            .fetch_one(pool)
            .await?;

        list_q
            .order_by(UsersIden::Id, Order::Asc)
            .limit(page_size as u64)
            .offset(offset as u64);
        let (list_sql, list_vals) = list_q.build_sqlx(PostgresQueryBuilder);
        let items = sqlx::query_as_with::<_, UserRow, _>(&list_sql, list_vals)
            .fetch_all(pool)
            .await?;

        Ok(PagedResult {
            items,
            total,
            page: page_num,
            page_size,
        })
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Option<UserRow>, DbError> {
        let row = sqlx::query_as::<_, UserRow>(
            "SELECT id, org_id, login, firstname, lastname, mail, admin, status, language,
                    last_login_on, failed_login_count, last_failed_login_on, first_login,
                    force_password_change, created_at, updated_at
             FROM users
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_by_login(
        pool: &PgPool,
        org_id: i64,
        login: &str,
    ) -> Result<Option<UserRow>, DbError> {
        let row = sqlx::query_as::<_, UserRow>(
            "SELECT id, org_id, login, firstname, lastname, mail, admin, status, language,
                    last_login_on, failed_login_count, last_failed_login_on, first_login,
                    force_password_change, created_at, updated_at
             FROM users
             WHERE org_id = $1 AND LOWER(login) = LOWER($2)",
        )
        .bind(org_id)
        .bind(login.trim())
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_by_email(
        pool: &PgPool,
        org_id: i64,
        email: &str,
    ) -> Result<Option<UserRow>, DbError> {
        let row = sqlx::query_as::<_, UserRow>(
            "SELECT id, org_id, login, firstname, lastname, mail, admin, status, language,
                    last_login_on, failed_login_count, last_failed_login_on, first_login,
                    force_password_change, created_at, updated_at
             FROM users
             WHERE org_id = $1 AND LOWER(mail) = LOWER($2)
             ORDER BY id ASC
             LIMIT 1",
        )
        .bind(org_id)
        .bind(email.trim())
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_by_login_or_email(
        pool: &PgPool,
        org_id: i64,
        identifier: &str,
    ) -> Result<Option<UserRow>, DbError> {
        let trimmed = identifier.trim();
        let row = sqlx::query_as::<_, UserRow>(
            "SELECT id, org_id, login, firstname, lastname, mail, admin, status, language,
                    last_login_on, failed_login_count, last_failed_login_on, first_login,
                    force_password_change, created_at, updated_at
             FROM users
             WHERE org_id = $1 AND (LOWER(login) = LOWER($2) OR LOWER(mail) = LOWER($2))
             ORDER BY (LOWER(login) = LOWER($2)) DESC, id ASC
             LIMIT 1",
        )
        .bind(org_id)
        .bind(trimmed)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn resolve_ids_by_logins_or_emails(
        pool: &PgPool,
        org_id: i64,
    ) -> Result<(HashMap<String, i64>, HashMap<String, i64>, HashMap<i64, String>), DbError> {
        let rows: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT id, login, mail FROM users WHERE org_id = $1 AND status <> 'deleted'",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;

        let mut by_login = HashMap::with_capacity(rows.len());
        let mut by_email = HashMap::with_capacity(rows.len());
        let mut id_to_login = HashMap::with_capacity(rows.len());

        for (id, login, mail) in rows {
            by_login.insert(login.to_lowercase(), id);
            if !mail.trim().is_empty() {
                by_email.insert(mail.to_lowercase(), id);
            }
            id_to_login.insert(id, login);
        }
        Ok((by_login, by_email, id_to_login))
    }

    pub async fn create<'e>(
        exec: impl PgExecutor<'e>,
        org_id: i64,
        input: CreateUser,
    ) -> Result<UserRow, DbError> {
        let row = sqlx::query_as::<_, UserRow>(
            "INSERT INTO users (org_id, login, firstname, lastname, mail, admin, status, language)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             RETURNING id, org_id, login, firstname, lastname, mail, admin, status, language,
                       last_login_on, failed_login_count, last_failed_login_on, first_login,
                       force_password_change, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.login.trim())
        .bind(input.firstname.trim())
        .bind(input.lastname.trim())
        .bind(input.mail.trim())
        .bind(input.admin)
        .bind(input.status)
        .bind(input.language)
        .fetch_one(exec)
        .await?;
        Ok(row)
    }

    pub async fn update<'e>(
        exec: impl PgExecutor<'e>,
        org_id: i64,
        user_id: i64,
        input: UpdateUser,
    ) -> Result<UserRow, DbError> {
        let row = sqlx::query_as::<_, UserRow>(
            "UPDATE users
             SET firstname = COALESCE($3, firstname),
                 lastname = COALESCE($4, lastname),
                 mail = COALESCE($5, mail),
                 admin = COALESCE($6, admin),
                 status = COALESCE($7, status),
                 language = COALESCE($8, language),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, login, firstname, lastname, mail, admin, status, language,
                       last_login_on, failed_login_count, last_failed_login_on, first_login,
                       force_password_change, created_at, updated_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(input.firstname)
        .bind(input.lastname)
        .bind(input.mail)
        .bind(input.admin)
        .bind(input.status)
        .bind(input.language)
        .fetch_optional(exec)
        .await?
        .ok_or(DbError::NotFound("User"))?;
        Ok(row)
    }

    pub async fn update_status_only(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        status: UserStatus,
    ) -> Result<UserRow, DbError> {
        let row = sqlx::query_as::<_, UserRow>(
            "UPDATE users
             SET status = $3, updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, login, firstname, lastname, mail, admin, status, language,
                       last_login_on, failed_login_count, last_failed_login_on, first_login,
                       force_password_change, created_at, updated_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(status.as_str())
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("User"))?;
        Ok(row)
    }

    pub async fn record_login_success(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE users
             SET last_login_on = NOW(), failed_login_count = 0, first_login = FALSE, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn record_login_failure(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE users
             SET failed_login_count = failed_login_count + 1,
                 last_failed_login_on = NOW(),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn soft_delete(pool: &PgPool, org_id: i64, user_id: i64) -> Result<(), DbError> {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "UPDATE users SET status = 'deleted', updated_at = NOW() WHERE org_id = $1 AND id = $2",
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
        tx.commit().await?;
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct UserCredentialRow {
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub algorithm: String,
    pub password_hash: String,
}

pub struct UserCredentialRepo;

impl UserCredentialRepo {
    pub async fn get_active_for_user(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Option<UserCredentialRow>, DbError> {
        let row = sqlx::query_as::<_, UserCredentialRow>(
            "SELECT id, org_id, user_id, algorithm, password_hash
             FROM user_credentials WHERE org_id = $1 AND user_id = $2",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn upsert_password<'e>(
        exec: impl PgExecutor<'e>,
        org_id: i64,
        user_id: i64,
        algorithm: &str,
        password_hash: &str,
    ) -> Result<UserCredentialRow, DbError> {
        let row = sqlx::query_as::<_, UserCredentialRow>(
            "INSERT INTO user_credentials (org_id, user_id, algorithm, password_hash)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (org_id, user_id)
             DO UPDATE SET algorithm = EXCLUDED.algorithm,
                           password_hash = EXCLUDED.password_hash,
                           updated_at = NOW()
             RETURNING id, org_id, user_id, algorithm, password_hash",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(algorithm)
        .bind(password_hash)
        .fetch_one(exec)
        .await?;
        Ok(row)
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct UserTotpDeviceRow {
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub identifier: String,
    pub otp_secret: String,
    pub active: bool,
    pub last_used_step: Option<i64>,
    pub last_used_at: Option<DateTime<Utc>>,
}

pub struct UserTotpDeviceRepo;

impl UserTotpDeviceRepo {
    pub async fn get_for_user(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Option<UserTotpDeviceRow>, DbError> {
        let row = sqlx::query_as::<_, UserTotpDeviceRow>(
            "SELECT id, org_id, user_id, identifier, otp_secret, active, last_used_step, last_used_at
             FROM user_totp_devices
             WHERE org_id = $1 AND user_id = $2
             ORDER BY active DESC, id DESC
             LIMIT 1",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn upsert_pending(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        identifier: &str,
        otp_secret: &str,
    ) -> Result<UserTotpDeviceRow, DbError> {
        let mut tx = pool.begin().await?;
        let existing_active: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM user_totp_devices WHERE org_id = $1 AND user_id = $2 AND active = TRUE LIMIT 1",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        if existing_active.is_some() {
            return Err(DbError::Conflict("TOTP is already enabled for this user".into()));
        }

        sqlx::query(
            "DELETE FROM user_totp_devices WHERE org_id = $1 AND user_id = $2 AND active = FALSE",
        )
        .bind(org_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

        let row = sqlx::query_as::<_, UserTotpDeviceRow>(
            "INSERT INTO user_totp_devices (org_id, user_id, identifier, otp_secret, active)
             VALUES ($1, $2, $3, $4, FALSE)
             RETURNING id, org_id, user_id, identifier, otp_secret, active, last_used_step, last_used_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(identifier)
        .bind(otp_secret)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row)
    }

    pub async fn activate(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        verified_step: i64,
    ) -> Result<UserTotpDeviceRow, DbError> {
        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, UserTotpDeviceRow>(
            "UPDATE user_totp_devices
             SET active = TRUE, last_used_step = $3, last_used_at = NOW(), updated_at = NOW()
             WHERE org_id = $1 AND user_id = $2 AND active = FALSE
             RETURNING id, org_id, user_id, identifier, otp_secret, active, last_used_step, last_used_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(verified_step)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(activated) = row {
            tx.commit().await?;
            return Ok(activated);
        }

        let exists_active: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM user_totp_devices WHERE org_id = $1 AND user_id = $2 AND active = TRUE LIMIT 1",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;

        if exists_active.is_some() {
            return Err(DbError::Conflict("TOTP is already enabled for this user".into()));
        }

        Err(DbError::NotFound("TotpDevice"))
    }

    pub async fn touch_last_used(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        step: i64,
    ) -> Result<bool, DbError> {
        let res = sqlx::query(
            "UPDATE user_totp_devices
             SET last_used_step = $3, last_used_at = NOW(), updated_at = NOW()
             WHERE org_id = $1 AND user_id = $2 AND active = TRUE
               AND (last_used_step IS NULL OR last_used_step < $3)",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(step)
        .execute(pool)
        .await?;
        Ok(res.rows_affected() == 1)
    }

    pub async fn delete_for_user(pool: &PgPool, org_id: i64, user_id: i64) -> Result<(), DbError> {
        sqlx::query("DELETE FROM user_totp_devices WHERE org_id = $1 AND user_id = $2")
            .bind(org_id)
            .bind(user_id)
            .execute(pool)
            .await?;
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct PatSummaryRow {
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub name: String,
    pub token_prefix: String,
    pub scopes: Vec<String>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct PatAuthRecord {
    pub token_id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub is_admin: bool,
    pub user_status: String,
    pub scopes: Vec<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

pub struct PersonalAccessTokenRepo;

impl PersonalAccessTokenRepo {
    pub async fn list_for_user(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Vec<PatSummaryRow>, DbError> {
        let rows = sqlx::query_as::<_, PatSummaryRow>(
            "SELECT id, org_id, user_id, name, token_prefix, scopes, last_used_at, expires_at, revoked_at, created_at
             FROM personal_access_tokens
             WHERE org_id = $1 AND user_id = $2
             ORDER BY id DESC",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        name: &str,
        token_prefix: &str,
        token_hash: &str,
        scopes: &[String],
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<PatSummaryRow, DbError> {
        if let Some(exp) = expires_at {
            openhelm_core::validate_pg_timestamptz(exp, "expires_at")?;
        }
        let row = sqlx::query_as::<_, PatSummaryRow>(
            "INSERT INTO personal_access_tokens (org_id, user_id, name, token_prefix, token_hash, scopes, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING id, org_id, user_id, name, token_prefix, scopes, last_used_at, expires_at, revoked_at, created_at",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(name.trim())
        .bind(token_prefix)
        .bind(token_hash)
        .bind(scopes)
        .bind(expires_at)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn find_active_by_hash(
        pool: &PgPool,
        token_hash: &str,
    ) -> Result<Option<PatAuthRecord>, DbError> {
        let row = sqlx::query_as::<_, PatAuthRecord>(
            "SELECT pat.id AS token_id, pat.org_id, pat.user_id,
                    u.admin AS is_admin, u.status AS user_status,
                    pat.scopes, pat.expires_at, pat.revoked_at
             FROM personal_access_tokens pat
             INNER JOIN users u ON u.org_id = pat.org_id AND u.id = pat.user_id
             WHERE pat.token_hash = $1
               AND pat.revoked_at IS NULL
               AND (pat.expires_at IS NULL OR pat.expires_at > NOW())",
        )
        .bind(token_hash)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn touch_last_used(pool: &PgPool, org_id: i64, token_id: i64) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE personal_access_tokens SET last_used_at = NOW() WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(token_id)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn revoke(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        token_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "UPDATE personal_access_tokens SET revoked_at = NOW()
             WHERE org_id = $1 AND user_id = $2 AND id = $3 AND revoked_at IS NULL",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(token_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("PersonalAccessToken"));
        }
        Ok(())
    }
}

pub struct RevokedTokenRepo;

impl RevokedTokenRepo {
    pub async fn revoke(
        pool: &PgPool,
        jti: Uuid,
        org_id: i64,
        expires_at: DateTime<Utc>,
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO revoked_tokens (jti, org_id, expires_at)
             VALUES ($1, $2, $3)
             ON CONFLICT (jti) DO NOTHING",
        )
        .bind(jti)
        .bind(org_id)
        .bind(expires_at)
        .execute(pool)
        .await?;
        let _ = sqlx::query("DELETE FROM revoked_tokens WHERE expires_at < NOW()")
            .execute(pool)
            .await;
        Ok(())
    }

    pub async fn is_revoked(pool: &PgPool, jti: Uuid) -> Result<bool, DbError> {
        let found: Option<Uuid> =
            sqlx::query_scalar("SELECT jti FROM revoked_tokens WHERE jti = $1")
                .bind(jti)
                .fetch_optional(pool)
                .await?;
        Ok(found.is_some())
    }
}
