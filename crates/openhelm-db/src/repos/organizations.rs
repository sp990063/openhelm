use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct OrganizationRow {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub is_default: bool,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateOrganization {
    pub slug: String,
    pub name: String,
    pub is_default: bool,
    pub settings: serde_json::Value,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateOrganization {
    pub name: Option<String>,
    pub settings: Option<serde_json::Value>,
}

pub struct OrganizationRepo;

impl OrganizationRepo {
    pub async fn get_by_id(pool: &PgPool, id: i64) -> Result<Option<OrganizationRow>, DbError> {
        let row = sqlx::query_as::<_, OrganizationRow>(
            "SELECT id, slug, name, is_default, settings, created_at, updated_at
             FROM organizations WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_by_slug(pool: &PgPool, slug: &str) -> Result<Option<OrganizationRow>, DbError> {
        let row = sqlx::query_as::<_, OrganizationRow>(
            "SELECT id, slug, name, is_default, settings, created_at, updated_at
             FROM organizations WHERE slug = $1",
        )
        .bind(slug)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn list(pool: &PgPool) -> Result<Vec<OrganizationRow>, DbError> {
        let rows = sqlx::query_as::<_, OrganizationRow>(
            "SELECT id, slug, name, is_default, settings, created_at, updated_at
             FROM organizations ORDER BY id ASC",
        )
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        input: CreateOrganization,
    ) -> Result<OrganizationRow, DbError> {
        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, OrganizationRow>(
            "INSERT INTO organizations (slug, name, is_default, settings)
             VALUES ($1, $2, $3, $4)
             RETURNING id, slug, name, is_default, settings, created_at, updated_at",
        )
        .bind(input.slug)
        .bind(input.name)
        .bind(input.is_default)
        .bind(input.settings)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO working_days (org_id) VALUES ($1) ON CONFLICT (org_id) DO NOTHING",
        )
        .bind(row.id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO time_entry_activities (org_id, project_id, name, position, is_default, active)
             SELECT $1, NULL, a.name, a.pos, a.is_def, TRUE
             FROM (VALUES
                 ('Management', 1, FALSE),
                 ('Specification', 2, FALSE),
                 ('Development', 3, TRUE),
                 ('Testing', 4, FALSE),
                 ('Support', 5, FALSE)
             ) AS a(name, pos, is_def)
             ON CONFLICT DO NOTHING",
        )
        .bind(row.id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        id: i64,
        input: UpdateOrganization,
    ) -> Result<OrganizationRow, DbError> {
        let row = sqlx::query_as::<_, OrganizationRow>(
            "UPDATE organizations
             SET name = COALESCE($2, name),
                 settings = COALESCE($3, settings),
                 updated_at = NOW()
             WHERE id = $1
             RETURNING id, slug, name, is_default, settings, created_at, updated_at",
        )
        .bind(id)
        .bind(input.name)
        .bind(input.settings)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Organization"))?;
        Ok(row)
    }
}
