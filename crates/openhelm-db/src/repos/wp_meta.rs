use crate::DbError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::HashMap;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WpTypeRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_milestone: bool,
    pub is_in_roadmap: bool,
    pub is_standard: bool,
    pub description: Option<String>,
    pub attribute_groups: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateWpType {
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_milestone: bool,
    pub is_in_roadmap: bool,
    pub is_standard: bool,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateWpType {
    pub name: Option<String>,
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub is_milestone: Option<bool>,
    pub is_in_roadmap: Option<bool>,
    pub description: Option<Option<String>>,
}

pub struct WpTypeRepo;

impl WpTypeRepo {
    pub async fn list(pool: &PgPool, org_id: i64) -> Result<Vec<WpTypeRow>, DbError> {
        let rows = sqlx::query_as::<_, WpTypeRow>(
            "SELECT id, org_id, name, color, position, is_default, is_milestone, is_in_roadmap,
                    is_standard, description, attribute_groups, created_at, updated_at
             FROM wp_types WHERE org_id = $1 ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        type_id: i64,
    ) -> Result<Option<WpTypeRow>, DbError> {
        let row = sqlx::query_as::<_, WpTypeRow>(
            "SELECT id, org_id, name, color, position, is_default, is_milestone, is_in_roadmap,
                    is_standard, description, attribute_groups, created_at, updated_at
             FROM wp_types WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(type_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateWpType,
    ) -> Result<WpTypeRow, DbError> {
        let row = sqlx::query_as::<_, WpTypeRow>(
            "INSERT INTO wp_types (org_id, name, color, position, is_default, is_milestone, is_in_roadmap, is_standard, description)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             RETURNING id, org_id, name, color, position, is_default, is_milestone, is_in_roadmap,
                       is_standard, description, attribute_groups, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.name.trim())
        .bind(input.color)
        .bind(input.position)
        .bind(input.is_default)
        .bind(input.is_milestone)
        .bind(input.is_in_roadmap)
        .bind(input.is_standard)
        .bind(input.description)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        type_id: i64,
        input: UpdateWpType,
    ) -> Result<WpTypeRow, DbError> {
        let existing = Self::get_by_id(pool, org_id, type_id)
            .await?
            .ok_or(DbError::NotFound("WpType"))?;
        let row = sqlx::query_as::<_, WpTypeRow>(
            "UPDATE wp_types
             SET name = $3, color = $4, position = $5, is_default = $6,
                 is_milestone = $7, is_in_roadmap = $8, description = $9, updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, name, color, position, is_default, is_milestone, is_in_roadmap,
                       is_standard, description, attribute_groups, created_at, updated_at",
        )
        .bind(org_id)
        .bind(type_id)
        .bind(input.name.unwrap_or(existing.name).trim().to_string())
        .bind(input.color.unwrap_or(existing.color))
        .bind(input.position.unwrap_or(existing.position))
        .bind(input.is_default.unwrap_or(existing.is_default))
        .bind(input.is_milestone.unwrap_or(existing.is_milestone))
        .bind(input.is_in_roadmap.unwrap_or(existing.is_in_roadmap))
        .bind(input.description.unwrap_or(existing.description))
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("WpType"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, type_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM wp_types WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(type_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("WpType"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WpStatusRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_closed: bool,
    pub is_readonly: bool,
    pub excluded_from_totals: bool,
    pub default_done_ratio: i32,
    pub category: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateWpStatus {
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_closed: bool,
    pub is_readonly: bool,
    pub excluded_from_totals: bool,
    pub default_done_ratio: i32,
    pub category: String,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateWpStatus {
    pub name: Option<String>,
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub is_closed: Option<bool>,
    pub is_readonly: Option<bool>,
    pub excluded_from_totals: Option<bool>,
    pub default_done_ratio: Option<i32>,
    pub category: Option<String>,
}

pub struct WpStatusRepo;

impl WpStatusRepo {
    pub async fn list(pool: &PgPool, org_id: i64) -> Result<Vec<WpStatusRow>, DbError> {
        let rows = sqlx::query_as::<_, WpStatusRow>(
            "SELECT id, org_id, name, color, position, is_default, is_closed, is_readonly,
                    excluded_from_totals, default_done_ratio, category, created_at, updated_at
             FROM wp_statuses WHERE org_id = $1 ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        status_id: i64,
    ) -> Result<Option<WpStatusRow>, DbError> {
        let row = sqlx::query_as::<_, WpStatusRow>(
            "SELECT id, org_id, name, color, position, is_default, is_closed, is_readonly,
                    excluded_from_totals, default_done_ratio, category, created_at, updated_at
             FROM wp_statuses WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(status_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateWpStatus,
    ) -> Result<WpStatusRow, DbError> {
        let row = sqlx::query_as::<_, WpStatusRow>(
            "INSERT INTO wp_statuses (org_id, name, color, position, is_default, is_closed, is_readonly, excluded_from_totals, default_done_ratio, category)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             RETURNING id, org_id, name, color, position, is_default, is_closed, is_readonly,
                       excluded_from_totals, default_done_ratio, category, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.name.trim())
        .bind(input.color)
        .bind(input.position)
        .bind(input.is_default)
        .bind(input.is_closed)
        .bind(input.is_readonly)
        .bind(input.excluded_from_totals)
        .bind(input.default_done_ratio)
        .bind(input.category)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        status_id: i64,
        input: UpdateWpStatus,
    ) -> Result<WpStatusRow, DbError> {
        let row = sqlx::query_as::<_, WpStatusRow>(
            "UPDATE wp_statuses
             SET name = COALESCE($3, name),
                 color = COALESCE($4, color),
                 position = COALESCE($5, position),
                 is_default = COALESCE($6, is_default),
                 is_closed = COALESCE($7, is_closed),
                 is_readonly = COALESCE($8, is_readonly),
                 excluded_from_totals = COALESCE($9, excluded_from_totals),
                 default_done_ratio = COALESCE($10, default_done_ratio),
                 category = COALESCE($11, category),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, name, color, position, is_default, is_closed, is_readonly,
                       excluded_from_totals, default_done_ratio, category, created_at, updated_at",
        )
        .bind(org_id)
        .bind(status_id)
        .bind(input.name)
        .bind(input.color)
        .bind(input.position)
        .bind(input.is_default)
        .bind(input.is_closed)
        .bind(input.is_readonly)
        .bind(input.excluded_from_totals)
        .bind(input.default_done_ratio)
        .bind(input.category)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("WpStatus"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, status_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM wp_statuses WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(status_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("WpStatus"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct PriorityRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreatePriority {
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdatePriority {
    pub name: Option<String>,
    pub color: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub active: Option<bool>,
}

pub struct PriorityRepo;

impl PriorityRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        active_only: bool,
    ) -> Result<Vec<PriorityRow>, DbError> {
        let rows = if active_only {
            sqlx::query_as::<_, PriorityRow>(
                "SELECT id, org_id, name, color, position, is_default, active, created_at, updated_at
                 FROM priorities WHERE org_id = $1 AND active = TRUE ORDER BY position ASC, id ASC",
            )
            .bind(org_id)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_as::<_, PriorityRow>(
                "SELECT id, org_id, name, color, position, is_default, active, created_at, updated_at
                 FROM priorities WHERE org_id = $1 ORDER BY position ASC, id ASC",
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
        priority_id: i64,
    ) -> Result<Option<PriorityRow>, DbError> {
        let row = sqlx::query_as::<_, PriorityRow>(
            "SELECT id, org_id, name, color, position, is_default, active, created_at, updated_at
             FROM priorities WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(priority_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreatePriority,
    ) -> Result<PriorityRow, DbError> {
        let row = sqlx::query_as::<_, PriorityRow>(
            "INSERT INTO priorities (org_id, name, color, position, is_default, active)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING id, org_id, name, color, position, is_default, active, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.name.trim())
        .bind(input.color)
        .bind(input.position)
        .bind(input.is_default)
        .bind(input.active)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        priority_id: i64,
        input: UpdatePriority,
    ) -> Result<PriorityRow, DbError> {
        let row = sqlx::query_as::<_, PriorityRow>(
            "UPDATE priorities
             SET name = COALESCE($3, name),
                 color = COALESCE($4, color),
                 position = COALESCE($5, position),
                 is_default = COALESCE($6, is_default),
                 active = COALESCE($7, active),
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, name, color, position, is_default, active, created_at, updated_at",
        )
        .bind(org_id)
        .bind(priority_id)
        .bind(input.name)
        .bind(input.color)
        .bind(input.position)
        .bind(input.is_default)
        .bind(input.active)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Priority"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, priority_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM priorities WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(priority_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Priority"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CustomFieldRow {
    pub id: i64,
    pub org_id: i64,
    pub customized_type: String,
    pub name: String,
    pub field_key: String,
    pub field_format: String,
    pub is_required: bool,
    pub is_for_all: bool,
    pub is_filter: bool,
    pub searchable: bool,
    pub editable: bool,
    pub multi_value: bool,
    pub admin_only: bool,
    pub default_value: Option<String>,
    pub position: i32,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CustomFieldOptionRow {
    pub id: i64,
    pub org_id: i64,
    pub custom_field_id: i64,
    pub value: String,
    pub position: i32,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomFieldWithOptions {
    pub field: CustomFieldRow,
    pub options: Vec<CustomFieldOptionRow>,
    pub project_ids: Vec<i64>,
    pub type_ids: Vec<i64>,
}

#[derive(Debug, Clone)]
pub struct CreateCustomField {
    pub customized_type: String,
    pub name: String,
    pub field_key: String,
    pub field_format: String,
    pub is_required: bool,
    pub is_for_all: bool,
    pub is_filter: bool,
    pub searchable: bool,
    pub editable: bool,
    pub multi_value: bool,
    pub admin_only: bool,
    pub default_value: Option<String>,
    pub position: i32,
    pub settings: serde_json::Value,
    pub project_ids: Vec<i64>,
    pub type_ids: Vec<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCustomField {
    pub name: Option<String>,
    pub is_required: Option<bool>,
    pub is_for_all: Option<bool>,
    pub is_filter: Option<bool>,
    pub searchable: Option<bool>,
    pub editable: Option<bool>,
    pub multi_value: Option<bool>,
    pub admin_only: Option<bool>,
    pub default_value: Option<Option<String>>,
    pub position: Option<i32>,
    pub settings: Option<serde_json::Value>,
    pub project_ids: Option<Vec<i64>>,
    pub type_ids: Option<Vec<i64>>,
}

#[derive(Debug, Clone)]
pub struct UpsertCustomFieldOption {
    pub value: String,
    pub position: i32,
    pub is_default: bool,
}

pub struct CustomFieldRepo;

impl CustomFieldRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        customized_type: Option<&str>,
    ) -> Result<Vec<CustomFieldWithOptions>, DbError> {
        let mut conn = pool.acquire().await?;
        Self::list_conn(&mut conn, org_id, customized_type).await
    }

    pub async fn list_conn(
        conn: &mut sqlx::PgConnection,
        org_id: i64,
        customized_type: Option<&str>,
    ) -> Result<Vec<CustomFieldWithOptions>, DbError> {
        let fields = sqlx::query_as::<_, CustomFieldRow>(
            "SELECT id, org_id, customized_type, name, field_key, field_format, is_required,
                    is_for_all, is_filter, searchable, editable, multi_value, admin_only,
                    default_value, position, settings, created_at, updated_at
             FROM custom_fields
             WHERE org_id = $1 AND ($2::text IS NULL OR customized_type = $2)
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(customized_type)
        .fetch_all(&mut *conn)
        .await?;

        let opts = sqlx::query_as::<_, CustomFieldOptionRow>(
            "SELECT id, org_id, custom_field_id, value, position, is_default, created_at
             FROM custom_field_options
             WHERE org_id = $1
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .fetch_all(&mut *conn)
        .await?;

        let proj_links: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT custom_field_id, project_id FROM custom_field_projects
             WHERE org_id = $1 ORDER BY project_id ASC",
        )
        .bind(org_id)
        .fetch_all(&mut *conn)
        .await?;

        let type_links: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT custom_field_id, type_id FROM custom_field_types
             WHERE org_id = $1 ORDER BY type_id ASC",
        )
        .bind(org_id)
        .fetch_all(&mut *conn)
        .await?;

        let mut map: HashMap<i64, Vec<CustomFieldOptionRow>> = HashMap::new();
        for o in opts {
            map.entry(o.custom_field_id).or_default().push(o);
        }
        let mut proj_map: HashMap<i64, Vec<i64>> = HashMap::new();
        for (cf_id, pid) in proj_links {
            proj_map.entry(cf_id).or_default().push(pid);
        }
        let mut type_map: HashMap<i64, Vec<i64>> = HashMap::new();
        for (cf_id, tid) in type_links {
            type_map.entry(cf_id).or_default().push(tid);
        }

        Ok(fields
            .into_iter()
            .map(|field| {
                let id = field.id;
                let options = map.remove(&id).unwrap_or_default();
                let project_ids = proj_map.remove(&id).unwrap_or_default();
                let type_ids = type_map.remove(&id).unwrap_or_default();
                CustomFieldWithOptions {
                    field,
                    options,
                    project_ids,
                    type_ids,
                }
            })
            .collect())
    }

    pub async fn list_applicable_for_wp(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        type_id: i64,
    ) -> Result<Vec<CustomFieldWithOptions>, DbError> {
        let mut conn = pool.acquire().await?;
        Self::list_applicable_for_wp_conn(&mut conn, org_id, project_id, type_id).await
    }

    pub async fn list_applicable_for_wp_conn(
        conn: &mut sqlx::PgConnection,
        org_id: i64,
        project_id: i64,
        type_id: i64,
    ) -> Result<Vec<CustomFieldWithOptions>, DbError> {
        let all = Self::list_conn(conn, org_id, Some("WorkPackage")).await?;
        Ok(all
            .into_iter()
            .filter(|cf| {
                let proj_ok = cf.field.is_for_all || cf.project_ids.contains(&project_id);
                let type_ok = cf.type_ids.is_empty() || cf.type_ids.contains(&type_id);
                proj_ok && type_ok
            })
            .collect())
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        field_id: i64,
    ) -> Result<Option<CustomFieldWithOptions>, DbError> {
        let field = sqlx::query_as::<_, CustomFieldRow>(
            "SELECT id, org_id, customized_type, name, field_key, field_format, is_required,
                    is_for_all, is_filter, searchable, editable, multi_value, admin_only,
                    default_value, position, settings, created_at, updated_at
             FROM custom_fields WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(field_id)
        .fetch_optional(pool)
        .await?;

        let Some(field) = field else {
            return Ok(None);
        };
        let options = CustomFieldOptionRepo::list_for_field(pool, org_id, field_id).await?;
        let project_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT project_id FROM custom_field_projects
             WHERE org_id = $1 AND custom_field_id = $2 ORDER BY project_id ASC",
        )
        .bind(org_id)
        .bind(field_id)
        .fetch_all(pool)
        .await?;
        let type_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT type_id FROM custom_field_types
             WHERE org_id = $1 AND custom_field_id = $2 ORDER BY type_id ASC",
        )
        .bind(org_id)
        .bind(field_id)
        .fetch_all(pool)
        .await?;
        Ok(Some(CustomFieldWithOptions {
            field,
            options,
            project_ids,
            type_ids,
        }))
    }

    async fn replace_projects_and_types(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        custom_field_id: i64,
        project_ids: Option<&[i64]>,
        type_ids: Option<&[i64]>,
    ) -> Result<(Vec<i64>, Vec<i64>), DbError> {
        let saved_projects = if let Some(pids) = project_ids {
            let mut dedup = pids.to_vec();
            dedup.sort_unstable();
            dedup.dedup();
            if !dedup.is_empty() {
                let cnt: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM projects WHERE org_id = $1 AND id = ANY($2)",
                )
                .bind(org_id)
                .bind(&dedup)
                .fetch_one(&mut **tx)
                .await?;
                if cnt != dedup.len() as i64 {
                    return Err(DbError::Validation(
                        "One or more project_ids do not exist in this organization".into(),
                    ));
                }
            }
            sqlx::query(
                "DELETE FROM custom_field_projects WHERE org_id = $1 AND custom_field_id = $2",
            )
            .bind(org_id)
            .bind(custom_field_id)
            .execute(&mut **tx)
            .await?;
            for pid in &dedup {
                sqlx::query(
                    "INSERT INTO custom_field_projects (org_id, custom_field_id, project_id)
                     VALUES ($1, $2, $3)",
                )
                .bind(org_id)
                .bind(custom_field_id)
                .bind(pid)
                .execute(&mut **tx)
                .await?;
            }
            dedup
        } else {
            sqlx::query_scalar(
                "SELECT project_id FROM custom_field_projects
                 WHERE org_id = $1 AND custom_field_id = $2 ORDER BY project_id ASC",
            )
            .bind(org_id)
            .bind(custom_field_id)
            .fetch_all(&mut **tx)
            .await?
        };

        let saved_types = if let Some(tids) = type_ids {
            let mut dedup = tids.to_vec();
            dedup.sort_unstable();
            dedup.dedup();
            if !dedup.is_empty() {
                let cnt: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM wp_types WHERE org_id = $1 AND id = ANY($2)",
                )
                .bind(org_id)
                .bind(&dedup)
                .fetch_one(&mut **tx)
                .await?;
                if cnt != dedup.len() as i64 {
                    return Err(DbError::Validation(
                        "One or more type_ids do not exist in this organization".into(),
                    ));
                }
            }
            sqlx::query(
                "DELETE FROM custom_field_types WHERE org_id = $1 AND custom_field_id = $2",
            )
            .bind(org_id)
            .bind(custom_field_id)
            .execute(&mut **tx)
            .await?;
            for tid in &dedup {
                sqlx::query(
                    "INSERT INTO custom_field_types (org_id, custom_field_id, type_id)
                     VALUES ($1, $2, $3)",
                )
                .bind(org_id)
                .bind(custom_field_id)
                .bind(tid)
                .execute(&mut **tx)
                .await?;
            }
            dedup
        } else {
            sqlx::query_scalar(
                "SELECT type_id FROM custom_field_types
                 WHERE org_id = $1 AND custom_field_id = $2 ORDER BY type_id ASC",
            )
            .bind(org_id)
            .bind(custom_field_id)
            .fetch_all(&mut **tx)
            .await?
        };

        Ok((saved_projects, saved_types))
    }

    pub async fn create_with_options(
        pool: &PgPool,
        org_id: i64,
        input: CreateCustomField,
        options: &[UpsertCustomFieldOption],
    ) -> Result<CustomFieldWithOptions, DbError> {
        let mut tx = pool.begin().await?;
        let field = sqlx::query_as::<_, CustomFieldRow>(
            "INSERT INTO custom_fields (org_id, customized_type, name, field_key, field_format,
                                        is_required, is_for_all, is_filter, searchable, editable,
                                        multi_value, admin_only, default_value, position, settings)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
             RETURNING id, org_id, customized_type, name, field_key, field_format, is_required,
                       is_for_all, is_filter, searchable, editable, multi_value, admin_only,
                       default_value, position, settings, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.customized_type)
        .bind(input.name.trim())
        .bind(input.field_key.trim())
        .bind(input.field_format)
        .bind(input.is_required)
        .bind(input.is_for_all)
        .bind(input.is_filter)
        .bind(input.searchable)
        .bind(input.editable)
        .bind(input.multi_value)
        .bind(input.admin_only)
        .bind(input.default_value)
        .bind(input.position)
        .bind(input.settings)
        .fetch_one(&mut *tx)
        .await?;

        let opts = CustomFieldOptionRepo::replace_for_field(&mut tx, org_id, field.id, options).await?;
        let (project_ids, type_ids) = Self::replace_projects_and_types(
            &mut tx,
            org_id,
            field.id,
            Some(&input.project_ids),
            Some(&input.type_ids),
        )
        .await?;
        tx.commit().await?;
        Ok(CustomFieldWithOptions {
            field,
            options: opts,
            project_ids,
            type_ids,
        })
    }

    pub async fn update_with_options(
        pool: &PgPool,
        org_id: i64,
        field_id: i64,
        input: UpdateCustomField,
        options: Option<&[UpsertCustomFieldOption]>,
    ) -> Result<CustomFieldWithOptions, DbError> {
        let existing = Self::get_by_id(pool, org_id, field_id)
            .await?
            .ok_or(DbError::NotFound("CustomField"))?;
        let mut tx = pool.begin().await?;

        let field = sqlx::query_as::<_, CustomFieldRow>(
            "UPDATE custom_fields
             SET name = $3, is_required = $4, is_for_all = $5, is_filter = $6,
                 searchable = $7, editable = $8, multi_value = $9, admin_only = $10,
                 default_value = $11, position = $12, settings = $13, updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, customized_type, name, field_key, field_format, is_required,
                       is_for_all, is_filter, searchable, editable, multi_value, admin_only,
                       default_value, position, settings, created_at, updated_at",
        )
        .bind(org_id)
        .bind(field_id)
        .bind(input.name.unwrap_or(existing.field.name).trim().to_string())
        .bind(input.is_required.unwrap_or(existing.field.is_required))
        .bind(input.is_for_all.unwrap_or(existing.field.is_for_all))
        .bind(input.is_filter.unwrap_or(existing.field.is_filter))
        .bind(input.searchable.unwrap_or(existing.field.searchable))
        .bind(input.editable.unwrap_or(existing.field.editable))
        .bind(input.multi_value.unwrap_or(existing.field.multi_value))
        .bind(input.admin_only.unwrap_or(existing.field.admin_only))
        .bind(input.default_value.unwrap_or(existing.field.default_value))
        .bind(input.position.unwrap_or(existing.field.position))
        .bind(input.settings.unwrap_or(existing.field.settings))
        .fetch_one(&mut *tx)
        .await?;

        let opts = if let Some(o) = options {
            CustomFieldOptionRepo::replace_for_field(&mut tx, org_id, field_id, o).await?
        } else {
            existing.options
        };
        let (project_ids, type_ids) = Self::replace_projects_and_types(
            &mut tx,
            org_id,
            field_id,
            input.project_ids.as_deref(),
            input.type_ids.as_deref(),
        )
        .await?;
        tx.commit().await?;
        Ok(CustomFieldWithOptions {
            field,
            options: opts,
            project_ids,
            type_ids,
        })
    }

    pub async fn delete(pool: &PgPool, org_id: i64, field_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM custom_fields WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(field_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("CustomField"));
        }
        Ok(())
    }
}

pub struct CustomFieldOptionRepo;

impl CustomFieldOptionRepo {
    pub async fn list_for_field(
        pool: &PgPool,
        org_id: i64,
        custom_field_id: i64,
    ) -> Result<Vec<CustomFieldOptionRow>, DbError> {
        let rows = sqlx::query_as::<_, CustomFieldOptionRow>(
            "SELECT id, org_id, custom_field_id, value, position, is_default, created_at
             FROM custom_field_options
             WHERE org_id = $1 AND custom_field_id = $2
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(custom_field_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn replace_for_field(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        custom_field_id: i64,
        options: &[UpsertCustomFieldOption],
    ) -> Result<Vec<CustomFieldOptionRow>, DbError> {
        sqlx::query(
            "DELETE FROM custom_field_options WHERE org_id = $1 AND custom_field_id = $2",
        )
        .bind(org_id)
        .bind(custom_field_id)
        .execute(&mut **tx)
        .await?;

        let mut inserted = Vec::with_capacity(options.len());
        for opt in options {
            let row = sqlx::query_as::<_, CustomFieldOptionRow>(
                "INSERT INTO custom_field_options (org_id, custom_field_id, value, position, is_default)
                 VALUES ($1, $2, $3, $4, $5)
                 RETURNING id, org_id, custom_field_id, value, position, is_default, created_at",
            )
            .bind(org_id)
            .bind(custom_field_id)
            .bind(opt.value.trim())
            .bind(opt.position)
            .bind(opt.is_default)
            .fetch_one(&mut **tx)
            .await?;
            inserted.push(row);
        }
        Ok(inserted)
    }
}
