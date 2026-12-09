use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct NotificationRow {
    pub id: i64,
    pub org_id: i64,
    pub recipient_id: i64,
    pub actor_id: Option<i64>,
    pub resource_type: String,
    pub resource_id: i64,
    pub journal_id: Option<i64>,
    pub reason: String,
    pub payload: serde_json::Value,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateNotification {
    pub recipient_id: i64,
    pub actor_id: Option<i64>,
    pub resource_type: String,
    pub resource_id: i64,
    pub journal_id: Option<i64>,
    pub reason: String,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationListResult {
    pub items: Vec<NotificationRow>,
    pub unread_count: i64,
}

pub struct NotificationRepo;

impl NotificationRepo {
    pub async fn create_many_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        items: &[CreateNotification],
    ) -> Result<Vec<NotificationRow>, DbError> {
        let mut created = Vec::with_capacity(items.len());
        for item in items {
            let row = sqlx::query_as::<_, NotificationRow>(
                "INSERT INTO notifications (org_id, recipient_id, actor_id, resource_type, resource_id, journal_id, reason, payload)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 RETURNING id, org_id, recipient_id, actor_id, resource_type, resource_id, journal_id, reason, payload, read_at, created_at",
            )
            .bind(org_id)
            .bind(item.recipient_id)
            .bind(item.actor_id)
            .bind(&item.resource_type)
            .bind(item.resource_id)
            .bind(item.journal_id)
            .bind(&item.reason)
            .bind(&item.payload)
            .fetch_one(&mut **tx)
            .await?;
            created.push(row);
        }
        Ok(created)
    }

    pub async fn create_many(
        pool: &PgPool,
        org_id: i64,
        items: &[CreateNotification],
    ) -> Result<Vec<NotificationRow>, DbError> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let mut tx = pool.begin().await?;
        let rows = Self::create_many_tx(&mut tx, org_id, items).await?;
        tx.commit().await?;
        Ok(rows)
    }

    pub async fn list_for_user(
        pool: &PgPool,
        org_id: i64,
        recipient_id: i64,
        unread_only: bool,
        limit: i64,
    ) -> Result<NotificationListResult, DbError> {
        let clamped_limit = limit.clamp(1, 200);
        let items = sqlx::query_as::<_, NotificationRow>(
            "SELECT id, org_id, recipient_id, actor_id, resource_type, resource_id, journal_id, reason, payload, read_at, created_at
             FROM notifications
             WHERE org_id = $1 AND recipient_id = $2
               AND ($3::boolean = FALSE OR read_at IS NULL)
             ORDER BY created_at DESC, id DESC
             LIMIT $4",
        )
        .bind(org_id)
        .bind(recipient_id)
        .bind(unread_only)
        .bind(clamped_limit)
        .fetch_all(pool)
        .await?;

        let unread_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM notifications WHERE org_id = $1 AND recipient_id = $2 AND read_at IS NULL",
        )
        .bind(org_id)
        .bind(recipient_id)
        .fetch_one(pool)
        .await?;

        Ok(NotificationListResult {
            items,
            unread_count,
        })
    }

    pub async fn mark_read(
        pool: &PgPool,
        org_id: i64,
        recipient_id: i64,
        notification_id: i64,
    ) -> Result<NotificationRow, DbError> {
        let row = sqlx::query_as::<_, NotificationRow>(
            "UPDATE notifications
             SET read_at = COALESCE(read_at, NOW())
             WHERE org_id = $1 AND recipient_id = $2 AND id = $3
             RETURNING id, org_id, recipient_id, actor_id, resource_type, resource_id, journal_id, reason, payload, read_at, created_at",
        )
        .bind(org_id)
        .bind(recipient_id)
        .bind(notification_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Notification"))?;
        Ok(row)
    }

    pub async fn mark_all_read(
        pool: &PgPool,
        org_id: i64,
        recipient_id: i64,
    ) -> Result<u64, DbError> {
        let res = sqlx::query(
            "UPDATE notifications SET read_at = NOW()
             WHERE org_id = $1 AND recipient_id = $2 AND read_at IS NULL",
        )
        .bind(org_id)
        .bind(recipient_id)
        .execute(pool)
        .await?;
        Ok(res.rows_affected())
    }
}
