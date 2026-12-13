use crate::{DbError, RescheduleEngine};
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{validate_pg_date, WorkingCalendar, WorkingDaysConfig};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkingDaysRow {
    pub org_id: i64,
    pub monday: bool,
    pub tuesday: bool,
    pub wednesday: bool,
    pub thursday: bool,
    pub friday: bool,
    pub saturday: bool,
    pub sunday: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl WorkingDaysRow {
    pub fn default_for_org(org_id: i64) -> Self {
        let now = Utc::now();
        Self {
            org_id,
            monday: true,
            tuesday: true,
            wednesday: true,
            thursday: true,
            friday: true,
            saturday: false,
            sunday: false,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn to_config(&self) -> WorkingDaysConfig {
        WorkingDaysConfig {
            monday: self.monday,
            tuesday: self.tuesday,
            wednesday: self.wednesday,
            thursday: self.thursday,
            friday: self.friday,
            saturday: self.saturday,
            sunday: self.sunday,
        }
    }

    pub fn to_iso_weekdays(&self) -> Vec<u8> {
        self.to_config().to_iso_weekdays()
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct NonWorkingDayRow {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub date: NaiveDate,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct WorkingDaysRepo;

impl WorkingDaysRepo {
    pub async fn get_working_days(pool: &PgPool, org_id: i64) -> Result<WorkingDaysRow, DbError> {
        let row = sqlx::query_as::<_, WorkingDaysRow>(
            "SELECT org_id, monday, tuesday, wednesday, thursday, friday, saturday, sunday,
                    created_at, updated_at
             FROM working_days
             WHERE org_id = $1",
        )
        .bind(org_id)
        .fetch_optional(pool)
        .await?;
        Ok(row.unwrap_or_else(|| WorkingDaysRow::default_for_org(org_id)))
    }

    pub async fn load_calendar(pool: &PgPool, org_id: i64) -> Result<WorkingCalendar, DbError> {
        let wd = Self::get_working_days(pool, org_id).await?;
        let dates: Vec<NaiveDate> = sqlx::query_scalar(
            "SELECT date FROM non_working_days WHERE org_id = $1 ORDER BY date ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;
        Ok(WorkingCalendar::new(&wd.to_config(), dates)?)
    }

    pub async fn load_calendar_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
    ) -> Result<WorkingCalendar, DbError> {
        let wd = sqlx::query_as::<_, WorkingDaysRow>(
            "SELECT org_id, monday, tuesday, wednesday, thursday, friday, saturday, sunday,
                    created_at, updated_at
             FROM working_days
             WHERE org_id = $1",
        )
        .bind(org_id)
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or_else(|| WorkingDaysRow::default_for_org(org_id));

        let dates: Vec<NaiveDate> = sqlx::query_scalar(
            "SELECT date FROM non_working_days WHERE org_id = $1 ORDER BY date ASC",
        )
        .bind(org_id)
        .fetch_all(&mut **tx)
        .await?;
        Ok(WorkingCalendar::new(&wd.to_config(), dates)?)
    }

    pub async fn update_working_days(
        pool: &PgPool,
        org_id: i64,
        actor_id: i64,
        weekdays: &[u8],
        reschedule_affected: bool,
    ) -> Result<(WorkingDaysRow, Vec<i64>), DbError> {
        let cfg = WorkingDaysConfig::from_iso_weekdays(weekdays)?;
        let mut tx = pool.begin().await?;

        let row = sqlx::query_as::<_, WorkingDaysRow>(
            "INSERT INTO working_days (org_id, monday, tuesday, wednesday, thursday, friday, saturday, sunday)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (org_id) DO UPDATE
             SET monday = EXCLUDED.monday,
                 tuesday = EXCLUDED.tuesday,
                 wednesday = EXCLUDED.wednesday,
                 thursday = EXCLUDED.thursday,
                 friday = EXCLUDED.friday,
                 saturday = EXCLUDED.saturday,
                 sunday = EXCLUDED.sunday,
                 updated_at = NOW()
             RETURNING org_id, monday, tuesday, wednesday, thursday, friday, saturday, sunday,
                       created_at, updated_at",
        )
        .bind(org_id)
        .bind(cfg.monday)
        .bind(cfg.tuesday)
        .bind(cfg.wednesday)
        .bind(cfg.thursday)
        .bind(cfg.friday)
        .bind(cfg.saturday)
        .bind(cfg.sunday)
        .fetch_one(&mut *tx)
        .await?;

        let rescheduled = if reschedule_affected {
            RescheduleEngine::recompute_auto_org_tx(
                &mut tx,
                org_id,
                actor_id,
                serde_json::json!({ "type": "working_day_change" }),
            )
            .await?
        } else {
            Vec::new()
        };

        tx.commit().await?;
        Ok((row, rescheduled))
    }

    pub async fn list_non_working_days(
        pool: &PgPool,
        org_id: i64,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<NonWorkingDayRow>, DbError> {
        if let Some(f) = from {
            validate_pg_date(f, "from")?;
        }
        if let Some(t) = to {
            validate_pg_date(t, "to")?;
        }
        let rows = sqlx::query_as::<_, NonWorkingDayRow>(
            "SELECT id, org_id, name, date, created_at, updated_at
             FROM non_working_days
             WHERE org_id = $1
               AND ($2::date IS NULL OR date >= $2)
               AND ($3::date IS NULL OR date <= $3)
             ORDER BY date ASC, id ASC",
        )
        .bind(org_id)
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create_non_working_day(
        pool: &PgPool,
        org_id: i64,
        actor_id: i64,
        name: &str,
        date: NaiveDate,
        reschedule_affected: bool,
    ) -> Result<(NonWorkingDayRow, Vec<i64>), DbError> {
        validate_pg_date(date, "date")?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DbError::Validation(
                "Non-working day name cannot be empty".into(),
            ));
        }

        let mut tx = pool.begin().await?;
        let row = sqlx::query_as::<_, NonWorkingDayRow>(
            "INSERT INTO non_working_days (org_id, name, date)
             VALUES ($1, $2, $3)
             RETURNING id, org_id, name, date, created_at, updated_at",
        )
        .bind(org_id)
        .bind(trimmed)
        .bind(date)
        .fetch_one(&mut *tx)
        .await?;

        let rescheduled = if reschedule_affected {
            RescheduleEngine::recompute_auto_org_tx(
                &mut tx,
                org_id,
                actor_id,
                serde_json::json!({ "type": "working_day_change", "non_working_day_id": row.id }),
            )
            .await?
        } else {
            Vec::new()
        };

        tx.commit().await?;
        Ok((row, rescheduled))
    }

    pub async fn delete_non_working_day(
        pool: &PgPool,
        org_id: i64,
        actor_id: i64,
        id: i64,
        reschedule_affected: bool,
    ) -> Result<Vec<i64>, DbError> {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "DELETE FROM non_working_days WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("NonWorkingDay"));
        }

        let rescheduled = if reschedule_affected {
            RescheduleEngine::recompute_auto_org_tx(
                &mut tx,
                org_id,
                actor_id,
                serde_json::json!({ "type": "working_day_change", "deleted_non_working_day_id": id }),
            )
            .await?
        } else {
            Vec::new()
        };

        tx.commit().await?;
        Ok(rescheduled)
    }
}
