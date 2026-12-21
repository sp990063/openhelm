use crate::{CustomFieldRepo, DbError, PageParams, PagedResult, LOCK_NS_TIME_ENTRIES};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use openhelm_core::{
    compute_timer_hours, round_currency_4, validate_and_normalize_custom_data, validate_cost_units,
    validate_pg_date, validate_rate, validate_time_entry_hours, CoreError,
    CustomFieldValidationSpec,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::{BTreeMap, HashSet};

// =========================================================================
// 1. Activities
// =========================================================================

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct TimeEntryActivityRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: Option<i64>,
    pub name: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ProjectActivityRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: Option<i64>,
    pub name: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
    pub is_project_override: bool,
}

#[derive(Debug, Clone)]
pub struct CreateActivity {
    pub project_id: Option<i64>,
    pub name: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateActivity {
    pub name: Option<String>,
    pub position: Option<i32>,
    pub is_default: Option<bool>,
    pub active: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ProjectActivitySetting {
    pub activity_id: i64,
    pub active: bool,
    pub is_default: Option<bool>,
}

pub struct ActivityRepo;

impl ActivityRepo {
    pub async fn list_for_org(
        pool: &PgPool,
        org_id: i64,
        only_active: bool,
    ) -> Result<Vec<TimeEntryActivityRow>, DbError> {
        let rows = sqlx::query_as::<_, TimeEntryActivityRow>(
            "SELECT id, org_id, project_id, name, position, is_default, active, created_at, updated_at
             FROM time_entry_activities
             WHERE org_id = $1 AND project_id IS NULL
               AND ($2::bool = FALSE OR active = TRUE)
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(only_active)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn list_effective_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<ProjectActivityRow>, DbError> {
        let rows = sqlx::query_as::<_, ProjectActivityRow>(
            "SELECT a.id, a.org_id, a.project_id, a.name, a.position,
                    COALESCE(pa.is_default, a.is_default) AS is_default,
                    COALESCE(pa.active, a.active) AS active,
                    (pa.id IS NOT NULL) AS is_project_override
             FROM time_entry_activities a
             LEFT JOIN project_time_entry_activities pa
               ON pa.org_id = a.org_id AND pa.project_id = $2 AND pa.activity_id = a.id
             WHERE a.org_id = $1 AND (a.project_id IS NULL OR a.project_id = $2)
             ORDER BY a.position ASC, a.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create_activity(
        pool: &PgPool,
        org_id: i64,
        input: CreateActivity,
    ) -> Result<TimeEntryActivityRow, DbError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(DbError::Validation("Activity name cannot be empty".into()));
        }
        let mut tx = pool.begin().await?;
        if input.is_default && input.project_id.is_none() {
            sqlx::query(
                "UPDATE time_entry_activities SET is_default = FALSE WHERE org_id = $1 AND project_id IS NULL",
            )
            .bind(org_id)
            .execute(&mut *tx)
            .await?;
        }
        let row = sqlx::query_as::<_, TimeEntryActivityRow>(
            "INSERT INTO time_entry_activities (org_id, project_id, name, position, is_default, active)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING id, org_id, project_id, name, position, is_default, active, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.project_id)
        .bind(name)
        .bind(input.position)
        .bind(input.is_default)
        .bind(input.active)
        .fetch_one(&mut *tx)
        .await?;

        if let Some(pid) = input.project_id {
            sqlx::query(
                "INSERT INTO project_time_entry_activities (org_id, project_id, activity_id, active, is_default)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (org_id, project_id, activity_id) DO NOTHING",
            )
            .bind(org_id)
            .bind(pid)
            .bind(row.id)
            .bind(input.active)
            .bind(input.is_default)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(row)
    }

    pub async fn update_activity(
        pool: &PgPool,
        org_id: i64,
        activity_id: i64,
        input: UpdateActivity,
    ) -> Result<TimeEntryActivityRow, DbError> {
        let mut tx = pool.begin().await?;
        let current = sqlx::query_as::<_, TimeEntryActivityRow>(
            "SELECT id, org_id, project_id, name, position, is_default, active, created_at, updated_at
             FROM time_entry_activities WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(activity_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("TimeEntryActivity"))?;

        let name = match input.name {
            Some(n) => {
                let t = n.trim().to_string();
                if t.is_empty() {
                    return Err(DbError::Validation("Activity name cannot be empty".into()));
                }
                t
            }
            None => current.name,
        };
        let is_default = input.is_default.unwrap_or(current.is_default);
        if is_default && current.project_id.is_none() {
            sqlx::query(
                "UPDATE time_entry_activities SET is_default = FALSE WHERE org_id = $1 AND project_id IS NULL AND id <> $2",
            )
            .bind(org_id)
            .bind(activity_id)
            .execute(&mut *tx)
            .await?;
        }
        let updated = sqlx::query_as::<_, TimeEntryActivityRow>(
            "UPDATE time_entry_activities
             SET name = $3,
                 position = $4,
                 is_default = $5,
                 active = $6,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, project_id, name, position, is_default, active, created_at, updated_at",
        )
        .bind(org_id)
        .bind(activity_id)
        .bind(name)
        .bind(input.position.unwrap_or(current.position))
        .bind(is_default)
        .bind(input.active.unwrap_or(current.active))
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(updated)
    }

    pub async fn delete_activity(
        pool: &PgPool,
        org_id: i64,
        activity_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM time_entry_activities WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(activity_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("TimeEntryActivity"));
        }
        Ok(())
    }

    pub async fn upsert_project_activities(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        items: &[ProjectActivitySetting],
    ) -> Result<Vec<ProjectActivityRow>, DbError> {
        let mut tx = pool.begin().await?;
        let has_default = items.iter().any(|i| i.is_default == Some(true));
        if has_default {
            sqlx::query(
                "UPDATE project_time_entry_activities
                 SET is_default = FALSE
                 WHERE org_id = $1 AND project_id = $2",
            )
            .bind(org_id)
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        }

        for item in items {
            let valid: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM time_entry_activities
                 WHERE org_id = $1 AND id = $2 AND (project_id IS NULL OR project_id = $3)",
            )
            .bind(org_id)
            .bind(item.activity_id)
            .bind(project_id)
            .fetch_optional(&mut *tx)
            .await?;
            if valid.is_none() {
                return Err(DbError::NotFound("TimeEntryActivity"));
            }

            sqlx::query(
                "INSERT INTO project_time_entry_activities (org_id, project_id, activity_id, active, is_default)
                 VALUES ($1, $2, $3, $4, COALESCE($5, FALSE))
                 ON CONFLICT (org_id, project_id, activity_id)
                 DO UPDATE SET active = EXCLUDED.active,
                               is_default = COALESCE($5, project_time_entry_activities.is_default),
                               updated_at = NOW()",
            )
            .bind(org_id)
            .bind(project_id)
            .bind(item.activity_id)
            .bind(item.active)
            .bind(item.is_default)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Self::list_effective_for_project(pool, org_id, project_id).await
    }

    pub async fn is_active_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        activity_id: i64,
    ) -> Result<bool, DbError> {
        let active: Option<bool> = sqlx::query_scalar(
            "SELECT COALESCE(pa.active, a.active)
             FROM time_entry_activities a
             LEFT JOIN project_time_entry_activities pa
               ON pa.org_id = a.org_id AND pa.project_id = $2 AND pa.activity_id = a.id
             WHERE a.org_id = $1 AND a.id = $3 AND (a.project_id IS NULL OR a.project_id = $2)",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(activity_id)
        .fetch_optional(pool)
        .await?;
        Ok(active.unwrap_or(false))
    }
}

// =========================================================================
// 2. Time Entries
// =========================================================================

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct TimeEntryDetailRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub work_package_id: Option<i64>,
    pub work_package_subject: Option<String>,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub logged_by_id: i64,
    pub activity_id: i64,
    pub activity_name: String,
    pub hours: f64,
    pub comments: Option<String>,
    pub spent_on: NaiveDate,
    pub start_time: Option<DateTime<Utc>>,
    pub end_time: Option<DateTime<Utc>>,
    pub ongoing: bool,
    pub overridden_costs: Option<f64>,
    pub effective_hourly_rate: Option<f64>,
    pub computed_cost: Option<f64>,
    pub currency: Option<String>,
    pub custom_data: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct TimeEntryFilter {
    pub project_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub user_id: Option<i64>,
    pub activity_id: Option<i64>,
    pub from_date: Option<NaiveDate>,
    pub to_date: Option<NaiveDate>,
    pub ongoing: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CreateTimeEntry {
    pub project_id: i64,
    pub work_package_id: Option<i64>,
    pub user_id: i64,
    pub activity_id: i64,
    pub hours: f64,
    pub comments: Option<String>,
    pub spent_on: NaiveDate,
    pub ongoing: bool,
    pub start_time: Option<DateTime<Utc>>,
    pub overridden_costs: Option<f64>,
    pub custom_data: serde_json::Value,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateTimeEntry {
    pub project_id: Option<i64>,
    pub work_package_id: Option<Option<i64>>,
    pub activity_id: Option<i64>,
    pub hours: Option<f64>,
    pub comments: Option<Option<String>>,
    pub spent_on: Option<NaiveDate>,
    pub overridden_costs: Option<Option<f64>>,
    pub custom_data: Option<serde_json::Value>,
}

const TIME_ENTRY_SELECT: &str = "
SELECT te.id, te.org_id, te.project_id,
       p.identifier AS project_identifier, p.name AS project_name,
       te.work_package_id, wp.subject AS work_package_subject,
       te.user_id, u.login AS user_login,
       TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS user_name,
       te.logged_by_id,
       te.activity_id, act.name AS activity_name,
       te.hours, te.comments, te.spent_on,
       te.start_time, te.end_time, te.ongoing,
       te.overridden_costs::float8 AS overridden_costs,
       eff.rate::float8 AS effective_hourly_rate,
       COALESCE(
           te.overridden_costs::float8,
           CASE WHEN eff.rate IS NOT NULL THEN ROUND((te.hours::numeric * eff.rate), 4)::float8 ELSE 0.0::float8 END
       ) AS computed_cost,
       COALESCE(eff.currency, 'USD') AS currency,
       te.custom_data, te.created_at, te.updated_at
FROM time_entries te
INNER JOIN projects p ON p.org_id = te.org_id AND p.id = te.project_id
INNER JOIN users u ON u.org_id = te.org_id AND u.id = te.user_id
INNER JOIN time_entry_activities act ON act.org_id = te.org_id AND act.id = te.activity_id
LEFT JOIN work_packages wp ON wp.org_id = te.org_id AND wp.id = te.work_package_id
LEFT JOIN LATERAL (
    SELECT hr.rate, hr.currency
    FROM hourly_rates hr
    WHERE hr.org_id = te.org_id
      AND hr.valid_from <= te.spent_on
      AND (hr.user_id IS NULL OR hr.user_id = te.user_id)
      AND (hr.project_id IS NULL OR hr.project_id = te.project_id)
    ORDER BY (CASE
        WHEN hr.user_id IS NOT NULL AND hr.project_id IS NOT NULL THEN 1
        WHEN hr.user_id IS NOT NULL AND hr.project_id IS NULL THEN 2
        WHEN hr.user_id IS NULL AND hr.project_id IS NOT NULL THEN 3
        ELSE 4
    END) ASC, hr.valid_from DESC, hr.id DESC
    LIMIT 1
) eff ON TRUE
";

async fn validate_time_entry_custom_data(
    pool: &PgPool,
    org_id: i64,
    existing: Option<&serde_json::Value>,
    custom_data: &serde_json::Value,
    is_create: bool,
) -> Result<serde_json::Value, DbError> {
    let fields = CustomFieldRepo::list(pool, org_id, Some("TimeEntry")).await?;
    if fields.is_empty() && (custom_data.is_null() || custom_data == &serde_json::json!({})) {
        return Ok(serde_json::json!({}));
    }
    let specs: Vec<CustomFieldValidationSpec> = fields
        .iter()
        .filter_map(|cf| {
            let fmt = openhelm_core::CustomFieldFormat::try_from(cf.field.field_format.as_str()).ok()?;
            Some(CustomFieldValidationSpec {
                field_key: cf.field.field_key.clone(),
                name: cf.field.name.clone(),
                field_format: fmt,
                is_required: cf.field.is_required,
                editable: cf.field.editable,
                multi_value: cf.field.multi_value,
                admin_only: cf.field.admin_only,
                default_value: cf.field.default_value.clone(),
                settings: cf.field.settings.clone(),
                options: cf.options.iter().map(|o| o.value.clone()).collect(),
            })
        })
        .collect();
    let normalized =
        validate_and_normalize_custom_data(&specs, existing, Some(custom_data), is_create, true)?;
    Ok(normalized)
}

pub struct TimeEntryRepo;

impl TimeEntryRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        all_project_ids: &[i64],
        own_only_project_ids: &[i64],
        viewer_user_id: i64,
        filter: TimeEntryFilter,
        page_params: PageParams,
    ) -> Result<PagedResult<TimeEntryDetailRow>, DbError> {
        let (page, page_size, offset) = page_params.normalized();
        if all_project_ids.is_empty() && own_only_project_ids.is_empty() {
            return Ok(PagedResult {
                items: Vec::new(),
                total: 0,
                page,
                page_size,
            });
        }

        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint
             FROM time_entries te
             WHERE te.org_id = $1
               AND (te.project_id = ANY($2) OR (te.project_id = ANY($3) AND te.user_id = $4))
               AND ($5::bigint IS NULL OR te.project_id = $5)
               AND ($6::bigint IS NULL OR te.work_package_id = $6)
               AND ($7::bigint IS NULL OR te.user_id = $7)
               AND ($8::bigint IS NULL OR te.activity_id = $8)
               AND ($9::date IS NULL OR te.spent_on >= $9)
               AND ($10::date IS NULL OR te.spent_on <= $10)
               AND ($11::bool IS NULL OR te.ongoing = $11)",
        )
        .bind(org_id)
        .bind(all_project_ids)
        .bind(own_only_project_ids)
        .bind(viewer_user_id)
        .bind(filter.project_id)
        .bind(filter.work_package_id)
        .bind(filter.user_id)
        .bind(filter.activity_id)
        .bind(filter.from_date)
        .bind(filter.to_date)
        .bind(filter.ongoing)
        .fetch_one(pool)
        .await?;

        let sql = format!(
            "{TIME_ENTRY_SELECT}
             WHERE te.org_id = $1
               AND (te.project_id = ANY($2) OR (te.project_id = ANY($3) AND te.user_id = $4))
               AND ($5::bigint IS NULL OR te.project_id = $5)
               AND ($6::bigint IS NULL OR te.work_package_id = $6)
               AND ($7::bigint IS NULL OR te.user_id = $7)
               AND ($8::bigint IS NULL OR te.activity_id = $8)
               AND ($9::date IS NULL OR te.spent_on >= $9)
               AND ($10::date IS NULL OR te.spent_on <= $10)
               AND ($11::bool IS NULL OR te.ongoing = $11)
             ORDER BY te.spent_on DESC, te.id DESC
             LIMIT $12 OFFSET $13"
        );
        let items = sqlx::query_as::<_, TimeEntryDetailRow>(&sql)
            .bind(org_id)
            .bind(all_project_ids)
            .bind(own_only_project_ids)
            .bind(viewer_user_id)
            .bind(filter.project_id)
            .bind(filter.work_package_id)
            .bind(filter.user_id)
            .bind(filter.activity_id)
            .bind(filter.from_date)
            .bind(filter.to_date)
            .bind(filter.ongoing)
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await?;

        Ok(PagedResult {
            items,
            total,
            page,
            page_size,
        })
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        id: i64,
    ) -> Result<Option<TimeEntryDetailRow>, DbError> {
        let sql = format!("{TIME_ENTRY_SELECT} WHERE te.org_id = $1 AND te.id = $2");
        let row = sqlx::query_as::<_, TimeEntryDetailRow>(&sql)
            .bind(org_id)
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        logged_by_id: i64,
        input: CreateTimeEntry,
    ) -> Result<TimeEntryDetailRow, DbError> {
        validate_pg_date(input.spent_on, "spent_on")?;
        validate_time_entry_hours(input.hours, input.ongoing)?;
        if let Some(oc) = input.overridden_costs {
            validate_rate(oc)?;
        }

        if let Some(wp_id) = input.work_package_id {
            let wp_proj: Option<i64> = sqlx::query_scalar(
                "SELECT project_id FROM work_packages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(wp_id)
            .fetch_optional(pool)
            .await?;
            match wp_proj {
                Some(pid) if pid == input.project_id => {}
                Some(_) => {
                    return Err(DbError::Validation(
                        "Work package does not belong to the specified project".into(),
                    ))
                }
                None => return Err(DbError::NotFound("WorkPackage")),
            }
        }

        if !ActivityRepo::is_active_for_project(
            pool,
            org_id,
            input.project_id,
            input.activity_id,
        )
        .await?
        {
            return Err(DbError::Validation(
                "Selected activity is not active for this project".into(),
            ));
        }

        let custom_data =
            validate_time_entry_custom_data(pool, org_id, None, &input.custom_data, true).await?;

        let mut tx = pool.begin().await?;
        if input.ongoing {
            sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
                .bind(LOCK_NS_TIME_ENTRIES)
                .bind((org_id ^ input.user_id) as i32)
                .execute(&mut *tx)
                .await?;
            let existing_ongoing: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM time_entries WHERE org_id = $1 AND user_id = $2 AND ongoing = TRUE",
            )
            .bind(org_id)
            .bind(input.user_id)
            .fetch_optional(&mut *tx)
            .await?;
            if existing_ongoing.is_some() {
                return Err(DbError::Conflict(
                    "An active timer is already running for this user".into(),
                ));
            }
        }

        let start_time = if input.ongoing {
            Some(input.start_time.unwrap_or_else(Utc::now))
        } else {
            input.start_time
        };
        let hours = if input.ongoing { 0.0 } else { input.hours };

        let id: i64 = sqlx::query_scalar(
            "INSERT INTO time_entries (
                 org_id, project_id, work_package_id, user_id, logged_by_id, activity_id,
                 hours, comments, spent_on, start_time, ongoing, overridden_costs, custom_data
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             RETURNING id",
        )
        .bind(org_id)
        .bind(input.project_id)
        .bind(input.work_package_id)
        .bind(input.user_id)
        .bind(logged_by_id)
        .bind(input.activity_id)
        .bind(hours)
        .bind(input.comments)
        .bind(input.spent_on)
        .bind(start_time)
        .bind(input.ongoing)
        .bind(input.overridden_costs)
        .bind(custom_data)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("TimeEntry"))
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        id: i64,
        input: UpdateTimeEntry,
    ) -> Result<TimeEntryDetailRow, DbError> {
        let current = Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("TimeEntry"))?;

        let new_project_id = input.project_id.unwrap_or(current.project_id);
        let new_wp_id = match input.work_package_id {
            Some(w) => w,
            None => current.work_package_id,
        };
        if let Some(wp_id) = new_wp_id {
            let wp_proj: Option<i64> = sqlx::query_scalar(
                "SELECT project_id FROM work_packages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(wp_id)
            .fetch_optional(pool)
            .await?;
            match wp_proj {
                Some(pid) if pid == new_project_id => {}
                Some(_) => {
                    return Err(DbError::Validation(
                        "Work package does not belong to the specified project".into(),
                    ))
                }
                None => return Err(DbError::NotFound("WorkPackage")),
            }
        }

        let new_activity_id = input.activity_id.unwrap_or(current.activity_id);
        if (input.activity_id.is_some() || input.project_id.is_some())
            && !ActivityRepo::is_active_for_project(
                pool,
                org_id,
                new_project_id,
                new_activity_id,
            )
            .await?
        {
            return Err(DbError::Validation(
                "Selected activity is not active for this project".into(),
            ));
        }

        let new_hours = input.hours.unwrap_or(current.hours);
        validate_time_entry_hours(new_hours, current.ongoing)?;

        let new_spent_on = input.spent_on.unwrap_or(current.spent_on);
        validate_pg_date(new_spent_on, "spent_on")?;

        let new_comments = match input.comments {
            Some(c) => c,
            None => current.comments,
        };
        let new_overridden = match input.overridden_costs {
            Some(o) => {
                if let Some(val) = o {
                    validate_rate(val)?;
                }
                o
            }
            None => current.overridden_costs,
        };
        let new_custom_data = match input.custom_data {
            Some(cd) => {
                validate_time_entry_custom_data(
                    pool,
                    org_id,
                    Some(&current.custom_data),
                    &cd,
                    false,
                )
                .await?
            }
            None => current.custom_data,
        };

        sqlx::query(
            "UPDATE time_entries
             SET project_id = $3,
                 work_package_id = $4,
                 activity_id = $5,
                 hours = $6,
                 comments = $7,
                 spent_on = $8,
                 overridden_costs = $9,
                 custom_data = $10,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .bind(new_project_id)
        .bind(new_wp_id)
        .bind(new_activity_id)
        .bind(new_hours)
        .bind(new_comments)
        .bind(new_spent_on)
        .bind(new_overridden)
        .bind(new_custom_data)
        .execute(pool)
        .await?;

        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("TimeEntry"))
    }

    pub async fn stop_timer(
        pool: &PgPool,
        org_id: i64,
        id: i64,
        hours_override: Option<f64>,
        comments: Option<String>,
    ) -> Result<TimeEntryDetailRow, DbError> {
        let mut tx = pool.begin().await?;
        let row: Option<(bool, Option<DateTime<Utc>>, Option<String>)> = sqlx::query_as(
            "SELECT ongoing, start_time, comments FROM time_entries WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((ongoing, start_time, existing_comments)) = row else {
            return Err(DbError::NotFound("TimeEntry"));
        };
        if !ongoing {
            return Err(DbError::Conflict(
                "Time entry timer is already stopped".into(),
            ));
        }
        let end_time = Utc::now();
        let started = start_time.unwrap_or(end_time);
        let final_hours = match hours_override {
            Some(h) => {
                validate_time_entry_hours(h, false)?;
                h
            }
            None => compute_timer_hours(started, end_time)?,
        };
        let final_comments = comments.or(existing_comments);

        sqlx::query(
            "UPDATE time_entries
             SET ongoing = FALSE,
                 end_time = $3,
                 hours = $4,
                 comments = $5,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .bind(end_time)
        .bind(final_hours)
        .bind(final_comments)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("TimeEntry"))
    }

    pub async fn delete(pool: &PgPool, org_id: i64, id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM time_entries WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("TimeEntry"));
        }
        Ok(())
    }
}

// =========================================================================
// 3. Hourly Rates
// =========================================================================

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct HourlyRateRow {
    pub id: i64,
    pub org_id: i64,
    pub user_id: Option<i64>,
    pub user_login: Option<String>,
    pub user_name: Option<String>,
    pub project_id: Option<i64>,
    pub project_identifier: Option<String>,
    pub project_name: Option<String>,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
    pub rate_scope: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct UpsertHourlyRate {
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
}

#[derive(Debug, Clone)]
pub struct UpdateHourlyRate {
    pub valid_from: Option<NaiveDate>,
    pub rate: Option<f64>,
    pub currency: Option<String>,
}

const HOURLY_RATE_SELECT: &str = "
SELECT hr.id, hr.org_id, hr.user_id,
       u.login AS user_login,
       CASE WHEN u.id IS NOT NULL THEN TRIM(CONCAT(u.firstname, ' ', u.lastname)) ELSE NULL END AS user_name,
       hr.project_id,
       p.identifier AS project_identifier,
       p.name AS project_name,
       hr.valid_from,
       hr.rate::float8 AS rate,
       hr.currency,
       CASE
           WHEN hr.user_id IS NOT NULL AND hr.project_id IS NOT NULL THEN 'user_project'
           WHEN hr.user_id IS NOT NULL AND hr.project_id IS NULL THEN 'user_default'
           WHEN hr.user_id IS NULL AND hr.project_id IS NOT NULL THEN 'project_default'
           ELSE 'global'
       END AS rate_scope,
       hr.created_at, hr.updated_at
FROM hourly_rates hr
LEFT JOIN users u ON u.org_id = hr.org_id AND u.id = hr.user_id
LEFT JOIN projects p ON p.org_id = hr.org_id AND p.id = hr.project_id
";

pub struct HourlyRateRepo;

impl HourlyRateRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        user_id: Option<i64>,
        project_id: Option<i64>,
        global_only: bool,
    ) -> Result<Vec<HourlyRateRow>, DbError> {
        let sql = format!(
            "{HOURLY_RATE_SELECT}
             WHERE hr.org_id = $1
               AND ($2::bigint IS NULL OR hr.user_id = $2)
               AND ($3::bigint IS NULL OR hr.project_id = $3)
               AND ($4::bool = FALSE OR hr.project_id IS NULL)
             ORDER BY hr.valid_from DESC, hr.id DESC"
        );
        let rows = sqlx::query_as::<_, HourlyRateRow>(&sql)
            .bind(org_id)
            .bind(user_id)
            .bind(project_id)
            .bind(global_only)
            .fetch_all(pool)
            .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        id: i64,
    ) -> Result<Option<HourlyRateRow>, DbError> {
        let sql = format!("{HOURLY_RATE_SELECT} WHERE hr.org_id = $1 AND hr.id = $2");
        let row = sqlx::query_as::<_, HourlyRateRow>(&sql)
            .bind(org_id)
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(row)
    }

    pub async fn upsert(
        pool: &PgPool,
        org_id: i64,
        input: UpsertHourlyRate,
    ) -> Result<HourlyRateRow, DbError> {
        validate_pg_date(input.valid_from, "valid_from")?;
        validate_rate(input.rate)?;
        let currency = openhelm_core::validate_currency(&input.currency)?;

        let id: i64 = sqlx::query_scalar(
            "INSERT INTO hourly_rates (org_id, user_id, project_id, valid_from, rate, currency)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (org_id, user_id, project_id, valid_from)
             DO UPDATE SET rate = EXCLUDED.rate,
                           currency = EXCLUDED.currency,
                           updated_at = NOW()
             RETURNING id",
        )
        .bind(org_id)
        .bind(input.user_id)
        .bind(input.project_id)
        .bind(input.valid_from)
        .bind(input.rate)
        .bind(currency)
        .fetch_one(pool)
        .await?;

        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("HourlyRate"))
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        id: i64,
        input: UpdateHourlyRate,
    ) -> Result<HourlyRateRow, DbError> {
        let current = Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("HourlyRate"))?;
        let valid_from = input.valid_from.unwrap_or(current.valid_from);
        validate_pg_date(valid_from, "valid_from")?;
        let rate = input.rate.unwrap_or(current.rate);
        validate_rate(rate)?;
        let currency = match input.currency {
            Some(c) => openhelm_core::validate_currency(&c)?,
            None => current.currency,
        };

        sqlx::query(
            "UPDATE hourly_rates
             SET valid_from = $3, rate = $4, currency = $5, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .bind(valid_from)
        .bind(rate)
        .bind(currency)
        .execute(pool)
        .await?;

        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("HourlyRate"))
    }

    pub async fn delete(pool: &PgPool, org_id: i64, id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM hourly_rates WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("HourlyRate"));
        }
        Ok(())
    }

    pub async fn resolve_for_user_project_date(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        project_id: i64,
        spent_on: NaiveDate,
    ) -> Result<Option<(f64, String)>, DbError> {
        let row: Option<(f64, String)> = sqlx::query_as(
            "SELECT rate::float8, currency
             FROM hourly_rates
             WHERE org_id = $1
               AND valid_from <= $4
               AND (user_id IS NULL OR user_id = $2)
               AND (project_id IS NULL OR project_id = $3)
             ORDER BY (CASE
                 WHEN user_id IS NOT NULL AND project_id IS NOT NULL THEN 1
                 WHEN user_id IS NOT NULL AND project_id IS NULL THEN 2
                 WHEN user_id IS NULL AND project_id IS NOT NULL THEN 3
                 ELSE 4
             END) ASC, valid_from DESC, id DESC
             LIMIT 1",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(project_id)
        .bind(spent_on)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }
}

// =========================================================================
// 4. Cost Types & Cost Rates
// =========================================================================

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CostTypeRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub unit: String,
    pub unit_plural: String,
    pub is_default: bool,
    pub deleted_at: Option<DateTime<Utc>>,
    pub current_rate: Option<f64>,
    pub currency: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CostRateRow {
    pub id: i64,
    pub org_id: i64,
    pub cost_type_id: i64,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateCostType {
    pub name: String,
    pub unit: String,
    pub unit_plural: String,
    pub is_default: bool,
    pub initial_rate: Option<(NaiveDate, f64, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCostType {
    pub name: Option<String>,
    pub unit: Option<String>,
    pub unit_plural: Option<String>,
    pub is_default: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct UpsertCostRate {
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
}

const COST_TYPE_SELECT: &str = "
SELECT ct.id, ct.org_id, ct.name, ct.unit, ct.unit_plural, ct.is_default, ct.deleted_at,
       cr.rate::float8 AS current_rate,
       cr.currency,
       ct.created_at, ct.updated_at
FROM cost_types ct
LEFT JOIN LATERAL (
    SELECT rate, currency
    FROM cost_rates
    WHERE org_id = ct.org_id AND cost_type_id = ct.id AND valid_from <= CURRENT_DATE
    ORDER BY valid_from DESC, id DESC
    LIMIT 1
) cr ON TRUE
";

pub struct CostTypeRepo;

impl CostTypeRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        include_deleted: bool,
    ) -> Result<Vec<CostTypeRow>, DbError> {
        let sql = format!(
            "{COST_TYPE_SELECT}
             WHERE ct.org_id = $1 AND ($2::bool = TRUE OR ct.deleted_at IS NULL)
             ORDER BY ct.is_default DESC, ct.name ASC, ct.id ASC"
        );
        let rows = sqlx::query_as::<_, CostTypeRow>(&sql)
            .bind(org_id)
            .bind(include_deleted)
            .fetch_all(pool)
            .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        id: i64,
    ) -> Result<Option<CostTypeRow>, DbError> {
        let sql = format!("{COST_TYPE_SELECT} WHERE ct.org_id = $1 AND ct.id = $2");
        let row = sqlx::query_as::<_, CostTypeRow>(&sql)
            .bind(org_id)
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateCostType,
    ) -> Result<CostTypeRow, DbError> {
        let name = input.name.trim().to_string();
        let unit = input.unit.trim().to_string();
        let unit_plural = input.unit_plural.trim().to_string();
        if name.is_empty() || unit.is_empty() || unit_plural.is_empty() {
            return Err(DbError::Validation(
                "Cost type name, unit, and unit_plural are required".into(),
            ));
        }

        let mut tx = pool.begin().await?;
        if input.is_default {
            sqlx::query("UPDATE cost_types SET is_default = FALSE WHERE org_id = $1")
                .bind(org_id)
                .execute(&mut *tx)
                .await?;
        }
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO cost_types (org_id, name, unit, unit_plural, is_default)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING id",
        )
        .bind(org_id)
        .bind(name)
        .bind(unit)
        .bind(unit_plural)
        .bind(input.is_default)
        .fetch_one(&mut *tx)
        .await?;

        if let Some((valid_from, rate, currency)) = input.initial_rate {
            validate_pg_date(valid_from, "valid_from")?;
            validate_rate(rate)?;
            let curr = openhelm_core::validate_currency(&currency)?;
            sqlx::query(
                "INSERT INTO cost_rates (org_id, cost_type_id, valid_from, rate, currency)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(org_id)
            .bind(id)
            .bind(valid_from)
            .bind(rate)
            .bind(curr)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("CostType"))
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        id: i64,
        input: UpdateCostType,
    ) -> Result<CostTypeRow, DbError> {
        let current = Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("CostType"))?;
        let name = input
            .name
            .map(|s| s.trim().to_string())
            .unwrap_or(current.name);
        let unit = input
            .unit
            .map(|s| s.trim().to_string())
            .unwrap_or(current.unit);
        let unit_plural = input
            .unit_plural
            .map(|s| s.trim().to_string())
            .unwrap_or(current.unit_plural);
        if name.is_empty() || unit.is_empty() || unit_plural.is_empty() {
            return Err(DbError::Validation(
                "Cost type name, unit, and unit_plural cannot be empty".into(),
            ));
        }
        let is_default = input.is_default.unwrap_or(current.is_default);
        let mut tx = pool.begin().await?;
        if is_default {
            sqlx::query(
                "UPDATE cost_types SET is_default = FALSE WHERE org_id = $1 AND id <> $2",
            )
            .bind(org_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE cost_types
             SET name = $3, unit = $4, unit_plural = $5, is_default = $6, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .bind(name)
        .bind(unit)
        .bind(unit_plural)
        .bind(is_default)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("CostType"))
    }

    pub async fn soft_delete(pool: &PgPool, org_id: i64, id: i64) -> Result<(), DbError> {
        let res = sqlx::query(
            "UPDATE cost_types SET deleted_at = NOW(), updated_at = NOW()
             WHERE org_id = $1 AND id = $2 AND deleted_at IS NULL",
        )
        .bind(org_id)
        .bind(id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("CostType"));
        }
        Ok(())
    }

    pub async fn list_rates(
        pool: &PgPool,
        org_id: i64,
        cost_type_id: i64,
    ) -> Result<Vec<CostRateRow>, DbError> {
        let rows = sqlx::query_as::<_, CostRateRow>(
            "SELECT id, org_id, cost_type_id, valid_from, rate::float8 AS rate, currency, created_at, updated_at
             FROM cost_rates
             WHERE org_id = $1 AND cost_type_id = $2
             ORDER BY valid_from DESC, id DESC",
        )
        .bind(org_id)
        .bind(cost_type_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn upsert_rate(
        pool: &PgPool,
        org_id: i64,
        cost_type_id: i64,
        input: UpsertCostRate,
    ) -> Result<CostRateRow, DbError> {
        validate_pg_date(input.valid_from, "valid_from")?;
        validate_rate(input.rate)?;
        let currency = openhelm_core::validate_currency(&input.currency)?;

        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM cost_types WHERE org_id = $1 AND id = $2")
                .bind(org_id)
                .bind(cost_type_id)
                .fetch_optional(pool)
                .await?;
        if exists.is_none() {
            return Err(DbError::NotFound("CostType"));
        }

        let row = sqlx::query_as::<_, CostRateRow>(
            "INSERT INTO cost_rates (org_id, cost_type_id, valid_from, rate, currency)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (org_id, cost_type_id, valid_from)
             DO UPDATE SET rate = EXCLUDED.rate,
                           currency = EXCLUDED.currency,
                           updated_at = NOW()
             RETURNING id, org_id, cost_type_id, valid_from, rate::float8 AS rate, currency, created_at, updated_at",
        )
        .bind(org_id)
        .bind(cost_type_id)
        .bind(input.valid_from)
        .bind(input.rate)
        .bind(currency)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn delete_rate(
        pool: &PgPool,
        org_id: i64,
        cost_type_id: i64,
        rate_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM cost_rates WHERE org_id = $1 AND cost_type_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(cost_type_id)
        .bind(rate_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("CostRate"));
        }
        Ok(())
    }
}

// =========================================================================
// 5. Cost Entries
// =========================================================================

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CostEntryDetailRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub work_package_id: Option<i64>,
    pub work_package_subject: Option<String>,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub logged_by_id: i64,
    pub cost_type_id: i64,
    pub cost_type_name: String,
    pub cost_unit: String,
    pub cost_unit_plural: String,
    pub units: f64,
    pub spent_on: NaiveDate,
    pub comments: Option<String>,
    pub overridden_costs: Option<f64>,
    pub effective_unit_rate: Option<f64>,
    pub computed_cost: Option<f64>,
    pub currency: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct CostEntryFilter {
    pub project_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub user_id: Option<i64>,
    pub cost_type_id: Option<i64>,
    pub from_date: Option<NaiveDate>,
    pub to_date: Option<NaiveDate>,
}

#[derive(Debug, Clone)]
pub struct CreateCostEntry {
    pub project_id: i64,
    pub work_package_id: Option<i64>,
    pub user_id: i64,
    pub cost_type_id: i64,
    pub units: f64,
    pub spent_on: NaiveDate,
    pub comments: Option<String>,
    pub overridden_costs: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCostEntry {
    pub project_id: Option<i64>,
    pub work_package_id: Option<Option<i64>>,
    pub cost_type_id: Option<i64>,
    pub units: Option<f64>,
    pub spent_on: Option<NaiveDate>,
    pub comments: Option<Option<String>>,
    pub overridden_costs: Option<Option<f64>>,
}

const COST_ENTRY_SELECT: &str = "
SELECT ce.id, ce.org_id, ce.project_id,
       p.identifier AS project_identifier, p.name AS project_name,
       ce.work_package_id, wp.subject AS work_package_subject,
       ce.user_id, u.login AS user_login,
       TRIM(CONCAT(u.firstname, ' ', u.lastname)) AS user_name,
       ce.logged_by_id,
       ce.cost_type_id, ct.name AS cost_type_name,
       ct.unit AS cost_unit, ct.unit_plural AS cost_unit_plural,
       ce.units, ce.spent_on, ce.comments,
       ce.overridden_costs::float8 AS overridden_costs,
       eff.rate::float8 AS effective_unit_rate,
       COALESCE(
           ce.overridden_costs::float8,
           CASE WHEN eff.rate IS NOT NULL THEN ROUND((ce.units::numeric * eff.rate), 4)::float8 ELSE 0.0::float8 END
       ) AS computed_cost,
       COALESCE(eff.currency, 'USD') AS currency,
       ce.created_at, ce.updated_at
FROM cost_entries ce
INNER JOIN projects p ON p.org_id = ce.org_id AND p.id = ce.project_id
INNER JOIN users u ON u.org_id = ce.org_id AND u.id = ce.user_id
INNER JOIN cost_types ct ON ct.org_id = ce.org_id AND ct.id = ce.cost_type_id
LEFT JOIN work_packages wp ON wp.org_id = ce.org_id AND wp.id = ce.work_package_id
LEFT JOIN LATERAL (
    SELECT cr.rate, cr.currency
    FROM cost_rates cr
    WHERE cr.org_id = ce.org_id
      AND cr.cost_type_id = ce.cost_type_id
      AND cr.valid_from <= ce.spent_on
    ORDER BY cr.valid_from DESC, cr.id DESC
    LIMIT 1
) eff ON TRUE
";

pub struct CostEntryRepo;

impl CostEntryRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        all_project_ids: &[i64],
        own_only_project_ids: &[i64],
        viewer_user_id: i64,
        filter: CostEntryFilter,
        page_params: PageParams,
    ) -> Result<PagedResult<CostEntryDetailRow>, DbError> {
        let (page, page_size, offset) = page_params.normalized();
        if all_project_ids.is_empty() && own_only_project_ids.is_empty() {
            return Ok(PagedResult {
                items: Vec::new(),
                total: 0,
                page,
                page_size,
            });
        }

        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint
             FROM cost_entries ce
             WHERE ce.org_id = $1
               AND (ce.project_id = ANY($2) OR (ce.project_id = ANY($3) AND ce.user_id = $4))
               AND ($5::bigint IS NULL OR ce.project_id = $5)
               AND ($6::bigint IS NULL OR ce.work_package_id = $6)
               AND ($7::bigint IS NULL OR ce.user_id = $7)
               AND ($8::bigint IS NULL OR ce.cost_type_id = $8)
               AND ($9::date IS NULL OR ce.spent_on >= $9)
               AND ($10::date IS NULL OR ce.spent_on <= $10)",
        )
        .bind(org_id)
        .bind(all_project_ids)
        .bind(own_only_project_ids)
        .bind(viewer_user_id)
        .bind(filter.project_id)
        .bind(filter.work_package_id)
        .bind(filter.user_id)
        .bind(filter.cost_type_id)
        .bind(filter.from_date)
        .bind(filter.to_date)
        .fetch_one(pool)
        .await?;

        let sql = format!(
            "{COST_ENTRY_SELECT}
             WHERE ce.org_id = $1
               AND (ce.project_id = ANY($2) OR (ce.project_id = ANY($3) AND ce.user_id = $4))
               AND ($5::bigint IS NULL OR ce.project_id = $5)
               AND ($6::bigint IS NULL OR ce.work_package_id = $6)
               AND ($7::bigint IS NULL OR ce.user_id = $7)
               AND ($8::bigint IS NULL OR ce.cost_type_id = $8)
               AND ($9::date IS NULL OR ce.spent_on >= $9)
               AND ($10::date IS NULL OR ce.spent_on <= $10)
             ORDER BY ce.spent_on DESC, ce.id DESC
             LIMIT $11 OFFSET $12"
        );
        let items = sqlx::query_as::<_, CostEntryDetailRow>(&sql)
            .bind(org_id)
            .bind(all_project_ids)
            .bind(own_only_project_ids)
            .bind(viewer_user_id)
            .bind(filter.project_id)
            .bind(filter.work_package_id)
            .bind(filter.user_id)
            .bind(filter.cost_type_id)
            .bind(filter.from_date)
            .bind(filter.to_date)
            .bind(page_size)
            .bind(offset)
            .fetch_all(pool)
            .await?;

        Ok(PagedResult {
            items,
            total,
            page,
            page_size,
        })
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        id: i64,
    ) -> Result<Option<CostEntryDetailRow>, DbError> {
        let sql = format!("{COST_ENTRY_SELECT} WHERE ce.org_id = $1 AND ce.id = $2");
        let row = sqlx::query_as::<_, CostEntryDetailRow>(&sql)
            .bind(org_id)
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        logged_by_id: i64,
        input: CreateCostEntry,
    ) -> Result<CostEntryDetailRow, DbError> {
        validate_pg_date(input.spent_on, "spent_on")?;
        validate_cost_units(input.units)?;
        if let Some(oc) = input.overridden_costs {
            validate_rate(oc)?;
        }

        let ct_active: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
            "SELECT deleted_at FROM cost_types WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(input.cost_type_id)
        .fetch_optional(pool)
        .await?;
        match ct_active {
            Some(None) => {}
            Some(Some(_)) => {
                return Err(DbError::Validation("Cost type has been deleted".into()))
            }
            None => return Err(DbError::NotFound("CostType")),
        }

        if let Some(wp_id) = input.work_package_id {
            let wp_proj: Option<i64> = sqlx::query_scalar(
                "SELECT project_id FROM work_packages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(wp_id)
            .fetch_optional(pool)
            .await?;
            match wp_proj {
                Some(pid) if pid == input.project_id => {}
                Some(_) => {
                    return Err(DbError::Validation(
                        "Work package does not belong to the specified project".into(),
                    ))
                }
                None => return Err(DbError::NotFound("WorkPackage")),
            }
        }

        let id: i64 = sqlx::query_scalar(
            "INSERT INTO cost_entries (
                 org_id, project_id, work_package_id, user_id, logged_by_id,
                 cost_type_id, units, spent_on, comments, overridden_costs
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
             RETURNING id",
        )
        .bind(org_id)
        .bind(input.project_id)
        .bind(input.work_package_id)
        .bind(input.user_id)
        .bind(logged_by_id)
        .bind(input.cost_type_id)
        .bind(input.units)
        .bind(input.spent_on)
        .bind(input.comments)
        .bind(input.overridden_costs)
        .fetch_one(pool)
        .await?;

        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("CostEntry"))
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        id: i64,
        input: UpdateCostEntry,
    ) -> Result<CostEntryDetailRow, DbError> {
        let current = Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("CostEntry"))?;

        let new_project_id = input.project_id.unwrap_or(current.project_id);
        let new_wp_id = match input.work_package_id {
            Some(w) => w,
            None => current.work_package_id,
        };
        if let Some(wp_id) = new_wp_id {
            let wp_proj: Option<i64> = sqlx::query_scalar(
                "SELECT project_id FROM work_packages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(wp_id)
            .fetch_optional(pool)
            .await?;
            match wp_proj {
                Some(pid) if pid == new_project_id => {}
                Some(_) => {
                    return Err(DbError::Validation(
                        "Work package does not belong to the specified project".into(),
                    ))
                }
                None => return Err(DbError::NotFound("WorkPackage")),
            }
        }

        let new_cost_type_id = match input.cost_type_id {
            Some(ct_id) => {
                let ct_active: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
                    "SELECT deleted_at FROM cost_types WHERE org_id = $1 AND id = $2",
                )
                .bind(org_id)
                .bind(ct_id)
                .fetch_optional(pool)
                .await?;
                match ct_active {
                    Some(None) => ct_id,
                    Some(Some(_)) => {
                        return Err(DbError::Validation("Cost type has been deleted".into()))
                    }
                    None => {
                        return Err(DbError::Validation(
                            "Cost type does not exist in this organization".into(),
                        ))
                    }
                }
            }
            None => current.cost_type_id,
        };
        let new_units = input.units.unwrap_or(current.units);
        validate_cost_units(new_units)?;
        let new_spent_on = input.spent_on.unwrap_or(current.spent_on);
        validate_pg_date(new_spent_on, "spent_on")?;
        let new_comments = match input.comments {
            Some(c) => c,
            None => current.comments,
        };
        let new_overridden = match input.overridden_costs {
            Some(o) => {
                if let Some(val) = o {
                    validate_rate(val)?;
                }
                o
            }
            None => current.overridden_costs,
        };

        sqlx::query(
            "UPDATE cost_entries
             SET project_id = $3,
                 work_package_id = $4,
                 cost_type_id = $5,
                 units = $6,
                 spent_on = $7,
                 comments = $8,
                 overridden_costs = $9,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .bind(new_project_id)
        .bind(new_wp_id)
        .bind(new_cost_type_id)
        .bind(new_units)
        .bind(new_spent_on)
        .bind(new_comments)
        .bind(new_overridden)
        .execute(pool)
        .await?;

        Self::get_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("CostEntry"))
    }

    pub async fn delete(pool: &PgPool, org_id: i64, id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM cost_entries WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("CostEntry"));
        }
        Ok(())
    }
}

// =========================================================================
// 6. Time & Costs Reporting
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeCostReportItem {
    pub entry_kind: String, // "time" | "cost"
    pub id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub work_package_id: Option<i64>,
    pub work_package_subject: Option<String>,
    pub user_id: i64,
    pub user_login: String,
    pub user_name: String,
    pub activity_id: Option<i64>,
    pub activity_name: Option<String>,
    pub cost_type_id: Option<i64>,
    pub cost_type_name: Option<String>,
    pub cost_unit: Option<String>,
    pub hours: f64,
    pub units: f64,
    pub effective_rate: Option<f64>,
    pub labor_cost: Option<f64>,
    pub material_cost: Option<f64>,
    pub total_cost: Option<f64>,
    pub currency: Option<String>,
    pub spent_on: NaiveDate,
    pub comments: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeCostReportGroup {
    pub group_key: String,
    pub group_label: String,
    pub total_hours: f64,
    pub total_units: f64,
    pub total_labor_cost: Option<f64>,
    pub total_material_cost: Option<f64>,
    pub total_cost: Option<f64>,
    pub items: Vec<TimeCostReportItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeCostReportTotals {
    pub total_hours: f64,
    pub total_units: f64,
    pub total_labor_cost: Option<f64>,
    pub total_material_cost: Option<f64>,
    pub total_cost: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeCostReportResult {
    pub groups: Vec<TimeCostReportGroup>,
    pub entries: Vec<TimeCostReportItem>,
    pub totals: TimeCostReportTotals,
}

#[derive(Debug, Clone, Default)]
pub struct TimeCostReportQuery {
    pub project_id: Option<i64>,
    pub include_subprojects: bool,
    pub user_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub activity_id: Option<i64>,
    pub cost_type_id: Option<i64>,
    pub from_date: Option<NaiveDate>,
    pub to_date: Option<NaiveDate>,
    pub group_by: Option<String>,
    pub entry_type: Option<String>,
}

pub struct TimeCostReportRepo;

impl TimeCostReportRepo {
    #[allow(clippy::too_many_arguments)]
    pub async fn query_report(
        pool: &PgPool,
        org_id: i64,
        time_all_projects: &[i64],
        time_own_only_projects: &[i64],
        cost_all_projects: &[i64],
        cost_own_only_projects: &[i64],
        hourly_rate_all_projects: &HashSet<i64>,
        hourly_rate_own_projects: &HashSet<i64>,
        cost_rate_projects: &HashSet<i64>,
        viewer_user_id: i64,
        is_admin: bool,
        query: TimeCostReportQuery,
    ) -> Result<TimeCostReportResult, DbError> {
        let scope_project_ids: Option<Vec<i64>> = if let Some(pid) = query.project_id {
            if query.include_subprojects {
                let ids: Vec<i64> = sqlx::query_scalar(
                    "SELECT c.id
                     FROM projects root
                     INNER JOIN projects c ON c.org_id = root.org_id AND c.path <@ root.path
                     WHERE root.org_id = $1 AND root.id = $2",
                )
                .bind(org_id)
                .bind(pid)
                .fetch_all(pool)
                .await?;
                Some(ids)
            } else {
                Some(vec![pid])
            }
        } else {
            None
        };

        let entry_type = query
            .entry_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("all")
            .to_lowercase();
        if !matches!(entry_type.as_str(), "all" | "time" | "cost") {
            return Err(DbError::Core(CoreError::validation(
                "entry_type must be 'all', 'time', or 'cost'",
            )));
        }

        let group_by = query
            .group_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "none")
            .map(str::to_lowercase);
        if let Some(ref gb) = group_by {
            if !matches!(
                gb.as_str(),
                "project" | "work_package" | "user" | "activity" | "cost_type" | "month" | "week" | "day" | "spent_on"
            ) {
                return Err(DbError::Core(CoreError::validation(format!(
                    "Unsupported group_by: {gb}"
                ))));
            }
        }

        let mut items: Vec<TimeCostReportItem> = Vec::new();
        let mut any_monetary_visible = is_admin;

        if entry_type == "all" || entry_type == "time" {
            let mut time_projects: Vec<i64> = time_all_projects
                .iter()
                .chain(time_own_only_projects.iter())
                .copied()
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            if let Some(ref scoped) = scope_project_ids {
                let scoped_set: HashSet<i64> = scoped.iter().copied().collect();
                time_projects.retain(|id| scoped_set.contains(id));
            }
            let own_only_set: HashSet<i64> = time_own_only_projects.iter().copied().collect();
            let all_set: HashSet<i64> = time_all_projects.iter().copied().collect();

            if !time_projects.is_empty() && query.cost_type_id.is_none() {
                let sql = format!(
                    "{TIME_ENTRY_SELECT}
                     WHERE te.org_id = $1
                       AND te.ongoing = FALSE
                       AND te.project_id = ANY($2)
                       AND ($3::bigint IS NULL OR te.user_id = $3)
                       AND ($4::bigint IS NULL OR te.work_package_id = $4)
                       AND ($5::bigint IS NULL OR te.activity_id = $5)
                       AND ($6::date IS NULL OR te.spent_on >= $6)
                       AND ($7::date IS NULL OR te.spent_on <= $7)
                     ORDER BY te.spent_on DESC, te.id DESC"
                );
                let rows = sqlx::query_as::<_, TimeEntryDetailRow>(&sql)
                    .bind(org_id)
                    .bind(&time_projects)
                    .bind(query.user_id)
                    .bind(query.work_package_id)
                    .bind(query.activity_id)
                    .bind(query.from_date)
                    .bind(query.to_date)
                    .fetch_all(pool)
                    .await?;

                for r in rows {
                    if !is_admin
                        && !all_set.contains(&r.project_id)
                        && own_only_set.contains(&r.project_id)
                        && r.user_id != viewer_user_id
                    {
                        continue;
                    }
                    let can_see_rate = is_admin
                        || hourly_rate_all_projects.contains(&r.project_id)
                        || (hourly_rate_own_projects.contains(&r.project_id)
                            && r.user_id == viewer_user_id);
                    if can_see_rate {
                        any_monetary_visible = true;
                    }
                    let labor = if can_see_rate {
                        r.computed_cost.map(round_currency_4)
                    } else {
                        None
                    };
                    items.push(TimeCostReportItem {
                        entry_kind: "time".into(),
                        id: r.id,
                        project_id: r.project_id,
                        project_identifier: r.project_identifier,
                        project_name: r.project_name,
                        work_package_id: r.work_package_id,
                        work_package_subject: r.work_package_subject,
                        user_id: r.user_id,
                        user_login: r.user_login,
                        user_name: r.user_name,
                        activity_id: Some(r.activity_id),
                        activity_name: Some(r.activity_name),
                        cost_type_id: None,
                        cost_type_name: None,
                        cost_unit: None,
                        hours: r.hours,
                        units: 0.0,
                        effective_rate: if can_see_rate {
                            r.effective_hourly_rate
                        } else {
                            None
                        },
                        labor_cost: labor,
                        material_cost: if can_see_rate { Some(0.0) } else { None },
                        total_cost: labor,
                        currency: if can_see_rate { r.currency } else { None },
                        spent_on: r.spent_on,
                        comments: r.comments,
                    });
                }
            }
        }

        if entry_type == "all" || entry_type == "cost" {
            let mut cost_projects: Vec<i64> = cost_all_projects
                .iter()
                .chain(cost_own_only_projects.iter())
                .copied()
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            if let Some(ref scoped) = scope_project_ids {
                let scoped_set: HashSet<i64> = scoped.iter().copied().collect();
                cost_projects.retain(|id| scoped_set.contains(id));
            }
            let own_only_set: HashSet<i64> = cost_own_only_projects.iter().copied().collect();
            let all_set: HashSet<i64> = cost_all_projects.iter().copied().collect();

            if !cost_projects.is_empty() && query.activity_id.is_none() {
                let sql = format!(
                    "{COST_ENTRY_SELECT}
                     WHERE ce.org_id = $1
                       AND ce.project_id = ANY($2)
                       AND ($3::bigint IS NULL OR ce.user_id = $3)
                       AND ($4::bigint IS NULL OR ce.work_package_id = $4)
                       AND ($5::bigint IS NULL OR ce.cost_type_id = $5)
                       AND ($6::date IS NULL OR ce.spent_on >= $6)
                       AND ($7::date IS NULL OR ce.spent_on <= $7)
                     ORDER BY ce.spent_on DESC, ce.id DESC"
                );
                let rows = sqlx::query_as::<_, CostEntryDetailRow>(&sql)
                    .bind(org_id)
                    .bind(&cost_projects)
                    .bind(query.user_id)
                    .bind(query.work_package_id)
                    .bind(query.cost_type_id)
                    .bind(query.from_date)
                    .bind(query.to_date)
                    .fetch_all(pool)
                    .await?;

                for r in rows {
                    if !is_admin
                        && !all_set.contains(&r.project_id)
                        && own_only_set.contains(&r.project_id)
                        && r.user_id != viewer_user_id
                    {
                        continue;
                    }
                    let can_see_rate = is_admin || cost_rate_projects.contains(&r.project_id);
                    if can_see_rate {
                        any_monetary_visible = true;
                    }
                    let mat = if can_see_rate {
                        r.computed_cost.map(round_currency_4)
                    } else {
                        None
                    };
                    items.push(TimeCostReportItem {
                        entry_kind: "cost".into(),
                        id: r.id,
                        project_id: r.project_id,
                        project_identifier: r.project_identifier,
                        project_name: r.project_name,
                        work_package_id: r.work_package_id,
                        work_package_subject: r.work_package_subject,
                        user_id: r.user_id,
                        user_login: r.user_login,
                        user_name: r.user_name,
                        activity_id: None,
                        activity_name: None,
                        cost_type_id: Some(r.cost_type_id),
                        cost_type_name: Some(r.cost_type_name),
                        cost_unit: Some(r.cost_unit),
                        hours: 0.0,
                        units: r.units,
                        effective_rate: if can_see_rate {
                            r.effective_unit_rate
                        } else {
                            None
                        },
                        labor_cost: if can_see_rate { Some(0.0) } else { None },
                        material_cost: mat,
                        total_cost: mat,
                        currency: if can_see_rate { r.currency } else { None },
                        spent_on: r.spent_on,
                        comments: r.comments,
                    });
                }
            }
        }

        items.sort_by(|a, b| {
            b.spent_on
                .cmp(&a.spent_on)
                .then_with(|| b.id.cmp(&a.id))
        });

        let mut total_hours = 0.0_f64;
        let mut total_units = 0.0_f64;
        let mut total_labor = 0.0_f64;
        let mut total_mat = 0.0_f64;

        for item in &items {
            total_hours += item.hours;
            total_units += item.units;
            if let Some(lc) = item.labor_cost {
                total_labor += lc;
            }
            if let Some(mc) = item.material_cost {
                total_mat += mc;
            }
        }

        let mut grouped: BTreeMap<(String, String), Vec<TimeCostReportItem>> = BTreeMap::new();
        if let Some(ref gb) = group_by {
            for item in &items {
                let (key, label) = match gb.as_str() {
                    "project" => (
                        format!("project:{}", item.project_id),
                        item.project_name.clone(),
                    ),
                    "work_package" => match (item.work_package_id, &item.work_package_subject) {
                        (Some(wp_id), Some(subj)) => {
                            (format!("wp:{wp_id}"), format!("#{wp_id} {subj}"))
                        }
                        _ => ("wp:none".into(), "Unassigned Work Package".into()),
                    },
                    "user" => (
                        format!("user:{}", item.user_id),
                        if item.user_name.is_empty() {
                            item.user_login.clone()
                        } else {
                            item.user_name.clone()
                        },
                    ),
                    "activity" => match (item.activity_id, &item.activity_name) {
                        (Some(aid), Some(name)) => (format!("act:{aid}"), name.clone()),
                        _ => ("act:none".into(), "Unit Costs / No Activity".into()),
                    },
                    "cost_type" => match (item.cost_type_id, &item.cost_type_name) {
                        (Some(ctid), Some(name)) => (format!("ct:{ctid}"), name.clone()),
                        _ => ("ct:time".into(), "Time Entries".into()),
                    },
                    "month" => {
                        let m = item.spent_on.format("%Y-%m").to_string();
                        (m.clone(), m)
                    }
                    "week" => {
                        let iso = item.spent_on.iso_week();
                        let w = format!("{:04}-W{:02}", iso.year(), iso.week());
                        (w.clone(), w)
                    }
                    _ => {
                        let d = item.spent_on.format("%Y-%m-%d").to_string();
                        (d.clone(), d)
                    }
                };
                grouped.entry((key, label)).or_default().push(item.clone());
            }
        }

        let groups = grouped
            .into_iter()
            .map(|((group_key, group_label), group_items)| {
                let g_hours: f64 = group_items.iter().map(|i| i.hours).sum();
                let g_units: f64 = group_items.iter().map(|i| i.units).sum();
                let g_has_money = group_items.iter().any(|i| i.total_cost.is_some());
                let (g_labor, g_mat, g_total) = if g_has_money {
                    let l: f64 = group_items.iter().filter_map(|i| i.labor_cost).sum();
                    let m: f64 = group_items.iter().filter_map(|i| i.material_cost).sum();
                    (
                        Some(round_currency_4(l)),
                        Some(round_currency_4(m)),
                        Some(round_currency_4(l + m)),
                    )
                } else {
                    (None, None, None)
                };
                TimeCostReportGroup {
                    group_key,
                    group_label,
                    total_hours: round_currency_4(g_hours),
                    total_units: round_currency_4(g_units),
                    total_labor_cost: g_labor,
                    total_material_cost: g_mat,
                    total_cost: g_total,
                    items: group_items,
                }
            })
            .collect();

        let totals = TimeCostReportTotals {
            total_hours: round_currency_4(total_hours),
            total_units: round_currency_4(total_units),
            total_labor_cost: if any_monetary_visible {
                Some(round_currency_4(total_labor))
            } else {
                None
            },
            total_material_cost: if any_monetary_visible {
                Some(round_currency_4(total_mat))
            } else {
                None
            },
            total_cost: if any_monetary_visible {
                Some(round_currency_4(total_labor + total_mat))
            } else {
                None
            },
        };

        Ok(TimeCostReportResult {
            groups,
            entries: items,
            totals,
        })
    }
}
