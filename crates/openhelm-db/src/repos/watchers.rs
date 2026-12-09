use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WatcherViewRow {
    pub id: i64,
    pub org_id: i64,
    pub watchable_type: String,
    pub watchable_id: i64,
    pub user_id: i64,
    pub login: String,
    pub firstname: String,
    pub lastname: String,
    pub mail: String,
    pub created_at: DateTime<Utc>,
}

pub struct WatcherRepo;

impl WatcherRepo {
    pub async fn list_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Vec<WatcherViewRow>, DbError> {
        let rows = sqlx::query_as::<_, WatcherViewRow>(
            "SELECT w.id, w.org_id, w.watchable_type, w.watchable_id, w.user_id,
                    u.login, u.firstname, u.lastname, u.mail, w.created_at
             FROM watchers w
             INNER JOIN users u ON u.org_id = w.org_id AND u.id = w.user_id
             WHERE w.org_id = $1 AND w.watchable_type = 'WorkPackage' AND w.watchable_id = $2
             ORDER BY w.id ASC",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn list_user_ids_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Vec<i64>, DbError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT user_id FROM watchers
             WHERE org_id = $1 AND watchable_type = 'WorkPackage' AND watchable_id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_all(pool)
        .await?;
        Ok(ids)
    }

    pub async fn add_wp_watcher(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        user_id: i64,
    ) -> Result<WatcherViewRow, DbError> {
        let exists: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
        if exists.is_none() {
            return Err(DbError::Validation(
                "Watcher user_id does not exist in this organization".into(),
            ));
        }

        sqlx::query(
            "INSERT INTO watchers (org_id, watchable_type, watchable_id, user_id)
             VALUES ($1, 'WorkPackage', $2, $3)
             ON CONFLICT (org_id, watchable_type, watchable_id, user_id) DO NOTHING",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(user_id)
        .execute(pool)
        .await?;

        let row = sqlx::query_as::<_, WatcherViewRow>(
            "SELECT w.id, w.org_id, w.watchable_type, w.watchable_id, w.user_id,
                    u.login, u.firstname, u.lastname, u.mail, w.created_at
             FROM watchers w
             INNER JOIN users u ON u.org_id = w.org_id AND u.id = w.user_id
             WHERE w.org_id = $1 AND w.watchable_type = 'WorkPackage' AND w.watchable_id = $2 AND w.user_id = $3",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(user_id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn remove_wp_watcher(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        user_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM watchers
             WHERE org_id = $1 AND watchable_type = 'WorkPackage' AND watchable_id = $2 AND user_id = $3",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(user_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Watcher"));
        }
        Ok(())
    }
}
