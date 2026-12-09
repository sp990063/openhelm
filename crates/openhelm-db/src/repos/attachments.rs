use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct AttachmentRow {
    pub id: i64,
    pub org_id: i64,
    pub container_type: String,
    pub container_id: i64,
    pub filename: String,
    pub disk_path: String,
    pub content_type: String,
    pub filesize: i64,
    pub sha256: String,
    pub description: Option<String>,
    pub author_id: i64,
    pub downloads: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateAttachment {
    pub container_type: String,
    pub container_id: i64,
    pub filename: String,
    pub disk_path: String,
    pub content_type: String,
    pub filesize: i64,
    pub sha256: String,
    pub description: Option<String>,
    pub author_id: i64,
}

pub struct AttachmentRepo;

impl AttachmentRepo {
    pub async fn list_for_container(
        pool: &PgPool,
        org_id: i64,
        container_type: &str,
        container_id: i64,
    ) -> Result<Vec<AttachmentRow>, DbError> {
        let rows = sqlx::query_as::<_, AttachmentRow>(
            "SELECT id, org_id, container_type, container_id, filename, disk_path, content_type,
                    filesize, sha256, description, author_id, downloads, created_at
             FROM attachments
             WHERE org_id = $1 AND container_type = $2 AND container_id = $3
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(container_type)
        .bind(container_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        attachment_id: i64,
    ) -> Result<Option<AttachmentRow>, DbError> {
        let row = sqlx::query_as::<_, AttachmentRow>(
            "SELECT id, org_id, container_type, container_id, filename, disk_path, content_type,
                    filesize, sha256, description, author_id, downloads, created_at
             FROM attachments
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(attachment_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateAttachment,
    ) -> Result<AttachmentRow, DbError> {
        let row = sqlx::query_as::<_, AttachmentRow>(
            "INSERT INTO attachments (org_id, container_type, container_id, filename, disk_path, content_type, filesize, sha256, description, author_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             RETURNING id, org_id, container_type, container_id, filename, disk_path, content_type,
                       filesize, sha256, description, author_id, downloads, created_at",
        )
        .bind(org_id)
        .bind(input.container_type)
        .bind(input.container_id)
        .bind(input.filename)
        .bind(input.disk_path)
        .bind(input.content_type)
        .bind(input.filesize)
        .bind(input.sha256)
        .bind(input.description)
        .bind(input.author_id)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn increment_downloads(
        pool: &PgPool,
        org_id: i64,
        attachment_id: i64,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE attachments SET downloads = downloads + 1 WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(attachment_id)
        .execute(pool)
        .await?;
        Ok(())
    }

    pub async fn delete_for_container(
        pool: &PgPool,
        org_id: i64,
        container_type: &str,
        container_id: i64,
        attachment_id: i64,
    ) -> Result<AttachmentRow, DbError> {
        let row = sqlx::query_as::<_, AttachmentRow>(
            "DELETE FROM attachments
             WHERE org_id = $1 AND container_type = $2 AND container_id = $3 AND id = $4
             RETURNING id, org_id, container_type, container_id, filename, disk_path, content_type,
                       filesize, sha256, description, author_id, downloads, created_at",
        )
        .bind(org_id)
        .bind(container_type)
        .bind(container_id)
        .bind(attachment_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Attachment"))?;
        Ok(row)
    }
}
