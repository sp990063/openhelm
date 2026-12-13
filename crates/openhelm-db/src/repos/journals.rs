use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::HashMap;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct JournalRow {
    pub id: i64,
    pub org_id: i64,
    pub journable_type: String,
    pub journable_id: i64,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub version: i32,
    pub notes: Option<String>,
    pub restricted: bool,
    pub cause: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct JournalChangeRow {
    pub id: i64,
    pub org_id: i64,
    pub journal_id: i64,
    pub field_name: String,
    pub old_value: Option<serde_json::Value>,
    pub new_value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalWithChanges {
    pub journal: JournalRow,
    pub changes: Vec<JournalChangeRow>,
}

#[derive(Debug, Clone)]
pub struct JournalChangeInput {
    pub field_name: String,
    pub old_value: Option<serde_json::Value>,
    pub new_value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, FromRow)]
struct OpenJournalLockRow {
    id: i64,
    version: i32,
    prev_lower: DateTime<Utc>,
}

pub struct JournalRepo;

impl JournalRepo {
    /// Appends a new journal version for a WorkPackage inside an active transaction,
    /// closing the previous open `validity_period` safely without empty ranges or overlaps.
    #[allow(clippy::too_many_arguments)]
    pub async fn append_wp_journal_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp_id: i64,
        user_id: i64,
        notes: Option<&str>,
        restricted: bool,
        cause: serde_json::Value,
        changes: &[JournalChangeInput],
    ) -> Result<JournalWithChanges, DbError> {
        Self::append_wp_journal_with_ts_tx(
            tx,
            org_id,
            wp_id,
            user_id,
            notes,
            restricted,
            cause,
            changes,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn append_wp_journal_with_ts_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp_id: i64,
        user_id: i64,
        notes: Option<&str>,
        restricted: bool,
        cause: serde_json::Value,
        changes: &[JournalChangeInput],
        explicit_initial_ts: Option<DateTime<Utc>>,
    ) -> Result<JournalWithChanges, DbError> {
        let prev = sqlx::query_as::<_, OpenJournalLockRow>(
            "SELECT id, version, lower(validity_period) AS prev_lower
             FROM journals
             WHERE org_id = $1 AND journable_type = 'WorkPackage' AND journable_id = $2
               AND upper_inf(validity_period)
             ORDER BY version DESC
             LIMIT 1
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut **tx)
        .await?;

        let (cut_ts, next_version): (DateTime<Utc>, i32) = if let Some(prev_row) = prev {
            let cut: DateTime<Utc> = sqlx::query_scalar(
                "SELECT GREATEST(clock_timestamp(), $1 + interval '1 microsecond')",
            )
            .bind(prev_row.prev_lower)
            .fetch_one(&mut **tx)
            .await?;

            sqlx::query(
                "UPDATE journals
                 SET validity_period = tstzrange(lower(validity_period), $2, '[)'),
                     updated_at = NOW()
                 WHERE id = $1",
            )
            .bind(prev_row.id)
            .bind(cut)
            .execute(&mut **tx)
            .await?;

            (cut, prev_row.version + 1)
        } else {
            let max_ver: Option<i32> = sqlx::query_scalar(
                "SELECT MAX(version) FROM journals
                 WHERE org_id = $1 AND journable_type = 'WorkPackage' AND journable_id = $2",
            )
            .bind(org_id)
            .bind(wp_id)
            .fetch_one(&mut **tx)
            .await?;
            let max_upper: Option<DateTime<Utc>> = sqlx::query_scalar(
                "SELECT MAX(upper(validity_period)) FROM journals
                 WHERE org_id = $1 AND journable_type = 'WorkPackage' AND journable_id = $2",
            )
            .bind(org_id)
            .bind(wp_id)
            .fetch_one(&mut **tx)
            .await?;
            let cut: DateTime<Utc> = match max_upper {
                Some(mu) => {
                    sqlx::query_scalar("SELECT GREATEST(clock_timestamp(), $1)")
                        .bind(mu)
                        .fetch_one(&mut **tx)
                        .await?
                }
                None => match explicit_initial_ts {
                    Some(ts) => ts,
                    None => sqlx::query_scalar("SELECT clock_timestamp()")
                        .fetch_one(&mut **tx)
                        .await?,
                },
            };
            (cut, max_ver.unwrap_or(0) + 1)
        };

        let journal_id: i64 = sqlx::query_scalar(
            "INSERT INTO journals (org_id, journable_type, journable_id, user_id, version, notes, restricted, cause, validity_period)
             VALUES ($1, 'WorkPackage', $2, $3, $4, $5, $6, $7, tstzrange($8, NULL, '[)'))
             RETURNING id",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(user_id)
        .bind(next_version)
        .bind(notes)
        .bind(restricted)
        .bind(cause)
        .bind(cut_ts)
        .fetch_one(&mut **tx)
        .await?;

        let mut saved_changes = Vec::with_capacity(changes.len());
        for ch in changes {
            let crow = sqlx::query_as::<_, JournalChangeRow>(
                "INSERT INTO journal_changes (org_id, journal_id, field_name, old_value, new_value)
                 VALUES ($1, $2, $3, $4, $5)
                 RETURNING id, org_id, journal_id, field_name, old_value, new_value",
            )
            .bind(org_id)
            .bind(journal_id)
            .bind(&ch.field_name)
            .bind(&ch.old_value)
            .bind(&ch.new_value)
            .fetch_one(&mut **tx)
            .await?;
            saved_changes.push(crow);
        }

        let journal = sqlx::query_as::<_, JournalRow>(
            "SELECT j.id, j.org_id, j.journable_type, j.journable_id, j.user_id,
                    u.login AS user_login,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS user_name,
                    j.version, j.notes, j.restricted, j.cause, j.created_at, j.updated_at
             FROM journals j
             INNER JOIN users u ON u.org_id = j.org_id AND u.id = j.user_id
             WHERE j.org_id = $1 AND j.id = $2",
        )
        .bind(org_id)
        .bind(journal_id)
        .fetch_one(&mut **tx)
        .await?;

        Ok(JournalWithChanges {
            journal,
            changes: saved_changes,
        })
    }

    pub async fn list_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        include_restricted: bool,
    ) -> Result<Vec<JournalWithChanges>, DbError> {
        let journals = sqlx::query_as::<_, JournalRow>(
            "SELECT j.id, j.org_id, j.journable_type, j.journable_id, j.user_id,
                    u.login AS user_login,
                    TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS user_name,
                    j.version, j.notes, j.restricted, j.cause, j.created_at, j.updated_at
             FROM journals j
             INNER JOIN users u ON u.org_id = j.org_id AND u.id = j.user_id
             WHERE j.org_id = $1 AND j.journable_type = 'WorkPackage' AND j.journable_id = $2
               AND (NOT j.restricted OR $3)
             ORDER BY j.version ASC, j.id ASC",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(include_restricted)
        .fetch_all(pool)
        .await?;

        if journals.is_empty() {
            return Ok(Vec::new());
        }

        let jids: Vec<i64> = journals.iter().map(|j| j.id).collect();
        let changes = sqlx::query_as::<_, JournalChangeRow>(
            "SELECT id, org_id, journal_id, field_name, old_value, new_value
             FROM journal_changes
             WHERE org_id = $1 AND journal_id = ANY($2)
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(&jids)
        .fetch_all(pool)
        .await?;

        let mut ch_map: HashMap<i64, Vec<JournalChangeRow>> = HashMap::new();
        for c in changes {
            ch_map.entry(c.journal_id).or_default().push(c);
        }

        Ok(journals
            .into_iter()
            .map(|journal| {
                let changes = ch_map.remove(&journal.id).unwrap_or_default();
                JournalWithChanges { journal, changes }
            })
            .collect())
    }

    pub async fn create_wp_comment(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        user_id: i64,
        notes: &str,
        restricted: bool,
    ) -> Result<JournalWithChanges, DbError> {
        if notes.trim().is_empty() {
            return Err(DbError::Validation("Journal note cannot be empty".into()));
        }
        let mut tx = pool.begin().await?;
        let locked: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM work_packages WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut *tx)
        .await?;
        if locked.is_none() {
            return Err(DbError::NotFound("WorkPackage"));
        }

        let cause = serde_json::json!({
            "type": if restricted { "internal_comment" } else { "comment" }
        });
        let created = Self::append_wp_journal_tx(
            &mut tx,
            org_id,
            wp_id,
            user_id,
            Some(notes.trim()),
            restricted,
            cause,
            &[],
        )
        .await?;

        tx.commit().await?;
        Ok(created)
    }
}
