use crate::{
    DbError, JournalChangeInput, JournalRepo, WorkPackageHydratedRow, WorkPackageRepo,
    WorkingDaysRepo, LOCK_NS_SPRINTS_BACKLOG,
};
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{
    build_chart_window, compute_burndown_series, validate_sprint_dates,
    validate_sprint_transition, validate_story_points, validate_wp_sprint_bucket_xor,
    BurndownUnit, CoreError, SprintBurndownData, SprintLifecycleAction, SprintStatus,
    SprintWindowInput, VersionSharing,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct SprintRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub goal: Option<String>,
    pub status: String,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub sharing: String,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct SprintSummaryRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub goal: Option<String>,
    pub status: String,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub sharing: String,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub total_points: i64,
    pub completed_points: i64,
    pub work_package_count: i64,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct BacklogBucketRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateSprint {
    pub name: String,
    pub goal: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub sharing: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSprint {
    pub name: Option<String>,
    pub goal: Option<Option<String>>,
    pub start_date: Option<Option<NaiveDate>>,
    pub finish_date: Option<Option<NaiveDate>>,
    pub sharing: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnfinishedSprintAction {
    MoveToTopOfBacklog,
    MoveToBottomOfBacklog,
    MoveToSprint(i64),
    Leave,
}

#[derive(Debug, Clone)]
pub struct CompleteSprintInput {
    pub unfinished_action: UnfinishedSprintAction,
}

#[derive(Debug, Clone)]
pub struct BacklogOverview {
    pub sprints: Vec<SprintSummaryRow>,
    pub buckets: Vec<BacklogBucketRow>,
    pub backlog_items: Vec<WorkPackageHydratedRow>,
    pub sprint_items: HashMap<i64, Vec<WorkPackageHydratedRow>>,
}

#[derive(Debug, Clone)]
pub struct MoveBacklogItemInput {
    pub work_package_id: i64,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: Option<i32>,
    pub story_points: Option<Option<i32>>,
    pub lock_version: Option<i32>,
    pub ordered_ids: Option<Vec<i64>>,
}

#[derive(Debug, Clone, FromRow)]
struct CandidateWpRow {
    id: i64,
    status_id: i64,
    sprint_id: Option<i64>,
    story_points: Option<i32>,
    estimated_hours: Option<f64>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct BurndownJournalChangeRow {
    wp_id: i64,
    valid_from: DateTime<Utc>,
    field_name: String,
    old_value: Option<Value>,
}

pub struct SprintRepo;

impl SprintRepo {
    pub async fn get_row_by_id(
        pool: &PgPool,
        org_id: i64,
        sprint_id: i64,
    ) -> Result<Option<SprintRow>, DbError> {
        let row = sqlx::query_as::<_, SprintRow>(
            "SELECT id, org_id, project_id, name, goal, status, start_date, finish_date,
                    sharing, started_at, completed_at, created_at, updated_at
             FROM sprints
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(sprint_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_summary_by_id(
        pool: &PgPool,
        org_id: i64,
        sprint_id: i64,
    ) -> Result<Option<SprintSummaryRow>, DbError> {
        let row = sqlx::query_as::<_, SprintSummaryRow>(
            "SELECT s.id, s.org_id, s.project_id, s.name, s.goal, s.status,
                    s.start_date, s.finish_date, s.sharing, s.started_at, s.completed_at,
                    s.created_at, s.updated_at,
                    COALESCE(SUM(wp.story_points), 0)::bigint AS total_points,
                    COALESCE(SUM(CASE WHEN st.is_closed THEN wp.story_points ELSE 0 END), 0)::bigint AS completed_points,
                    COUNT(wp.id)::bigint AS work_package_count
             FROM sprints s
             LEFT JOIN work_packages wp ON wp.org_id = s.org_id AND wp.sprint_id = s.id
             LEFT JOIN wp_statuses st ON st.org_id = wp.org_id AND st.id = wp.status_id
             WHERE s.org_id = $1 AND s.id = $2
             GROUP BY s.id",
        )
        .bind(org_id)
        .bind(sprint_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn list_for_project(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<Vec<SprintSummaryRow>, DbError> {
        let rows = sqlx::query_as::<_, SprintSummaryRow>(
            "SELECT s.id, s.org_id, s.project_id, s.name, s.goal, s.status,
                    s.start_date, s.finish_date, s.sharing, s.started_at, s.completed_at,
                    s.created_at, s.updated_at,
                    COALESCE(SUM(wp.story_points), 0)::bigint AS total_points,
                    COALESCE(SUM(CASE WHEN st.is_closed THEN wp.story_points ELSE 0 END), 0)::bigint AS completed_points,
                    COUNT(wp.id)::bigint AS work_package_count
             FROM sprints s
             LEFT JOIN work_packages wp ON wp.org_id = s.org_id AND wp.sprint_id = s.id
             LEFT JOIN wp_statuses st ON st.org_id = wp.org_id AND st.id = wp.status_id
             WHERE s.org_id = $1 AND s.project_id = $2
             GROUP BY s.id
             ORDER BY CASE s.status WHEN 'active' THEN 0 WHEN 'planned' THEN 1 ELSE 2 END,
                      s.start_date ASC NULLS LAST,
                      s.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        input: CreateSprint,
    ) -> Result<SprintSummaryRow, DbError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(DbError::Validation("Sprint name cannot be empty".into()));
        }
        validate_sprint_dates(input.start_date, input.finish_date, false)?;
        let sharing = match input.sharing.as_deref() {
            Some(s) => VersionSharing::try_from(s)?.as_str().to_string(),
            None => "none".to_string(),
        };
        let goal = input
            .goal
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let id: i64 = sqlx::query_scalar(
            "INSERT INTO sprints (org_id, project_id, name, goal, status, start_date, finish_date, sharing)
             VALUES ($1, $2, $3, $4, 'planned', $5, $6, $7)
             RETURNING id",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(name)
        .bind(&goal)
        .bind(input.start_date)
        .bind(input.finish_date)
        .bind(&sharing)
        .fetch_one(pool)
        .await?;

        Self::get_summary_by_id(pool, org_id, id)
            .await?
            .ok_or(DbError::NotFound("Sprint"))
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        sprint_id: i64,
        input: UpdateSprint,
    ) -> Result<SprintSummaryRow, DbError> {
        let existing = Self::get_row_by_id(pool, org_id, sprint_id)
            .await?
            .ok_or(DbError::NotFound("Sprint"))?;

        let name = match input.name {
            Some(ref n) => {
                let trimmed = n.trim();
                if trimmed.is_empty() {
                    return Err(DbError::Validation("Sprint name cannot be empty".into()));
                }
                trimmed.to_string()
            }
            None => existing.name,
        };
        let goal = match input.goal {
            Some(g) => g
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            None => existing.goal,
        };
        let start_date = input.start_date.unwrap_or(existing.start_date);
        let finish_date = input.finish_date.unwrap_or(existing.finish_date);
        let status = SprintStatus::try_from(existing.status.as_str())?;
        validate_sprint_dates(start_date, finish_date, status == SprintStatus::Active)?;

        let sharing = match input.sharing.as_deref() {
            Some(s) => VersionSharing::try_from(s)?.as_str().to_string(),
            None => existing.sharing,
        };

        sqlx::query(
            "UPDATE sprints
             SET name = $3, goal = $4, start_date = $5, finish_date = $6, sharing = $7, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(sprint_id)
        .bind(&name)
        .bind(&goal)
        .bind(start_date)
        .bind(finish_date)
        .bind(&sharing)
        .execute(pool)
        .await?;

        Self::get_summary_by_id(pool, org_id, sprint_id)
            .await?
            .ok_or(DbError::NotFound("Sprint"))
    }

    pub async fn delete(pool: &PgPool, org_id: i64, sprint_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM sprints WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(sprint_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Sprint"));
        }
        Ok(())
    }

    pub async fn start(
        pool: &PgPool,
        org_id: i64,
        sprint_id: i64,
        start_date_override: Option<NaiveDate>,
        finish_date_override: Option<NaiveDate>,
    ) -> Result<SprintSummaryRow, DbError> {
        let mut tx = pool.begin().await?;
        let existing = sqlx::query_as::<_, SprintRow>(
            "SELECT id, org_id, project_id, name, goal, status, start_date, finish_date,
                    sharing, started_at, completed_at, created_at, updated_at
             FROM sprints
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(sprint_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Sprint"))?;

        let eff_start = start_date_override.or(existing.start_date);
        let eff_finish = finish_date_override.or(existing.finish_date);
        let current = SprintStatus::try_from(existing.status.as_str())?;
        let next = validate_sprint_transition(
            current,
            SprintLifecycleAction::Start,
            eff_start,
            eff_finish,
        )?;

        sqlx::query(
            "UPDATE sprints
             SET status = $3, start_date = $4, finish_date = $5, started_at = NOW(), updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(sprint_id)
        .bind(next.as_str())
        .bind(eff_start)
        .bind(eff_finish)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Self::get_summary_by_id(pool, org_id, sprint_id)
            .await?
            .ok_or(DbError::NotFound("Sprint"))
    }

    pub async fn complete(
        pool: &PgPool,
        org_id: i64,
        sprint_id: i64,
        actor_id: i64,
        input: CompleteSprintInput,
    ) -> Result<SprintSummaryRow, DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_SPRINTS_BACKLOG)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing = sqlx::query_as::<_, SprintRow>(
            "SELECT id, org_id, project_id, name, goal, status, start_date, finish_date,
                    sharing, started_at, completed_at, created_at, updated_at
             FROM sprints
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(sprint_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("Sprint"))?;

        let current = SprintStatus::try_from(existing.status.as_str())?;
        let next = validate_sprint_transition(
            current,
            SprintLifecycleAction::Complete,
            existing.start_date,
            existing.finish_date,
        )?;

        if let UnfinishedSprintAction::MoveToSprint(target_sid) = input.unfinished_action {
            if target_sid == sprint_id {
                return Err(DbError::Validation(
                    "Cannot move incomplete items to the completing sprint".into(),
                ));
            }
            let target_row: Option<(i64, String)> = sqlx::query_as(
                "SELECT project_id, status FROM sprints WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(target_sid)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((target_proj_id, target_status)) = target_row else {
                return Err(DbError::Validation(
                    "Target sprint does not exist in this organization".into(),
                ));
            };
            if target_proj_id != existing.project_id {
                return Err(DbError::Validation(
                    "Target sprint must belong to the same project".into(),
                ));
            }
            if target_status == "completed" {
                return Err(DbError::Validation(
                    "Cannot move incomplete items to an already completed sprint".into(),
                ));
            }
        }

        // Capture completion timestamp before moving unfinished WPs so burndown at completed_at
        // accurately reflects unfinished items at sprint close.
        let completed_ts: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *tx)
            .await?;

        sqlx::query(
            "UPDATE sprints
             SET status = $3, completed_at = $4, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(sprint_id)
        .bind(next.as_str())
        .bind(completed_ts)
        .execute(&mut *tx)
        .await?;

        if input.unfinished_action != UnfinishedSprintAction::Leave {
            let unfinished: Vec<(i64, i32)> = sqlx::query_as(
                "SELECT wp.id, wp.position
                 FROM work_packages wp
                 INNER JOIN wp_statuses st ON st.org_id = wp.org_id AND st.id = wp.status_id
                 WHERE wp.org_id = $1 AND wp.sprint_id = $2 AND st.is_closed = FALSE
                 ORDER BY wp.position ASC, wp.id ASC",
            )
            .bind(org_id)
            .bind(sprint_id)
            .fetch_all(&mut *tx)
            .await?;

            if !unfinished.is_empty() {
                let target_sprint_id = match input.unfinished_action {
                    UnfinishedSprintAction::MoveToSprint(sid) => Some(sid),
                    UnfinishedSprintAction::MoveToTopOfBacklog
                    | UnfinishedSprintAction::MoveToBottomOfBacklog => None,
                    UnfinishedSprintAction::Leave => unreachable!(),
                };

                let base_pos: i32 = match input.unfinished_action {
                    UnfinishedSprintAction::MoveToTopOfBacklog => {
                        let shift = unfinished.len() as i32;
                        sqlx::query(
                            "UPDATE work_packages
                             SET position = position + $3, updated_at = NOW()
                             WHERE org_id = $1 AND project_id = $2 AND sprint_id IS NULL AND backlog_bucket_id IS NULL",
                        )
                        .bind(org_id)
                        .bind(existing.project_id)
                        .bind(shift)
                        .execute(&mut *tx)
                        .await?;
                        0
                    }
                    UnfinishedSprintAction::MoveToBottomOfBacklog => {
                        sqlx::query_scalar(
                            "SELECT COALESCE(MAX(position), -1) + 1
                             FROM work_packages
                             WHERE org_id = $1 AND project_id = $2 AND sprint_id IS NULL AND backlog_bucket_id IS NULL",
                        )
                        .bind(org_id)
                        .bind(existing.project_id)
                        .fetch_one(&mut *tx)
                        .await?
                    }
                    UnfinishedSprintAction::MoveToSprint(sid) => {
                        sqlx::query_scalar(
                            "SELECT COALESCE(MAX(position), -1) + 1
                             FROM work_packages
                             WHERE org_id = $1 AND project_id = $2 AND sprint_id = $3",
                        )
                        .bind(org_id)
                        .bind(existing.project_id)
                        .bind(sid)
                        .fetch_one(&mut *tx)
                        .await?
                    }
                    UnfinishedSprintAction::Leave => 0,
                };

                for (idx, (wp_id, _old_pos)) in unfinished.into_iter().enumerate() {
                    let new_pos = base_pos + idx as i32;
                    sqlx::query(
                        "UPDATE work_packages
                         SET sprint_id = $3,
                             backlog_bucket_id = NULL,
                             position = $4,
                             lock_version = lock_version + 1,
                             updated_at = NOW()
                         WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_id)
                    .bind(wp_id)
                    .bind(target_sprint_id)
                    .bind(new_pos)
                    .execute(&mut *tx)
                    .await?;

                    let changes = vec![JournalChangeInput {
                        field_name: "sprint_id".to_string(),
                        old_value: Some(json!(sprint_id)),
                        new_value: Some(json!(target_sprint_id)),
                    }];
                    JournalRepo::append_wp_journal_tx(
                        &mut tx,
                        org_id,
                        wp_id,
                        actor_id,
                        None,
                        false,
                        json!({ "type": "sprint_completed", "sprint_id": sprint_id }),
                        &changes,
                    )
                    .await?;
                }
            }
        }

        tx.commit().await?;
        Self::get_summary_by_id(pool, org_id, sprint_id)
            .await?
            .ok_or(DbError::NotFound("Sprint"))
    }

    pub async fn compute_burndown(
        pool: &PgPool,
        org_id: i64,
        sprint_id: i64,
        unit_opt: Option<BurndownUnit>,
    ) -> Result<(SprintRow, SprintBurndownData), DbError> {
        let sprint = Self::get_row_by_id(pool, org_id, sprint_id)
            .await?
            .ok_or(DbError::NotFound("Sprint"))?;

        let status = SprintStatus::try_from(sprint.status.as_str())?;
        let cal = WorkingDaysRepo::load_calendar(pool, org_id).await?;
        let now = Utc::now();

        let window = build_chart_window(&SprintWindowInput {
            status,
            start_date: sprint.start_date,
            finish_date: sprint.finish_date,
            started_at: sprint.started_at,
            completed_at: sprint.completed_at,
            now,
        });

        let closed_status_ids: HashSet<i64> = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM wp_statuses WHERE org_id = $1 AND is_closed = TRUE",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();

        // Find every WP that is currently in this sprint OR was ever assigned to/removed from this sprint
        let candidate_wps = sqlx::query_as::<_, CandidateWpRow>(
            "SELECT wp.id, wp.status_id, wp.sprint_id, wp.story_points, wp.estimated_hours, wp.created_at
             FROM work_packages wp
             WHERE wp.org_id = $1
               AND (
                   wp.sprint_id = $2
                   OR EXISTS (
                       SELECT 1
                       FROM journals j
                       INNER JOIN journal_changes jc ON jc.org_id = j.org_id AND jc.journal_id = j.id
                       WHERE j.org_id = wp.org_id
                         AND j.journable_type = 'WorkPackage'
                         AND j.journable_id = wp.id
                         AND jc.field_name = 'sprint_id'
                         AND (jc.old_value = to_jsonb($2::bigint) OR jc.new_value = to_jsonb($2::bigint))
                   )
               )",
        )
        .bind(org_id)
        .bind(sprint_id)
        .fetch_all(pool)
        .await?;

        let wp_ids: Vec<i64> = candidate_wps.iter().map(|w| w.id).collect();
        let changes_by_wp: HashMap<i64, Vec<BurndownJournalChangeRow>> = if wp_ids.is_empty() {
            HashMap::new()
        } else {
            let rows = sqlx::query_as::<_, BurndownJournalChangeRow>(
                "SELECT j.journable_id AS wp_id,
                        lower(j.validity_period) AS valid_from,
                        jc.field_name,
                        jc.old_value
                 FROM journals j
                 INNER JOIN journal_changes jc ON jc.org_id = j.org_id AND jc.journal_id = j.id
                 WHERE j.org_id = $1
                   AND j.journable_type = 'WorkPackage'
                   AND j.journable_id = ANY($2)
                   AND j.version > 1
                   AND jc.field_name IN ('sprint_id', 'status_id', 'story_points', 'estimated_hours')
                   AND lower(j.validity_period) > $3
                 ORDER BY j.journable_id ASC, j.version DESC, jc.id DESC",
            )
            .bind(org_id)
            .bind(&wp_ids)
            .bind(window.charted_from)
            .fetch_all(pool)
            .await?;

            let mut map: HashMap<i64, Vec<BurndownJournalChangeRow>> = HashMap::new();
            for r in rows {
                map.entry(r.wp_id).or_default().push(r);
            }
            map
        };

        // Determine effective unit
        let has_any_points = candidate_wps
            .iter()
            .any(|w| w.story_points.unwrap_or(0) > 0)
            || changes_by_wp.values().flatten().any(|c| {
                c.field_name == "story_points"
                    && c.old_value.as_ref().and_then(|v| v.as_i64()).unwrap_or(0) > 0
            });
        let has_any_hours = candidate_wps
            .iter()
            .any(|w| w.estimated_hours.unwrap_or(0.0) > 0.0)
            || changes_by_wp.values().flatten().any(|c| {
                c.field_name == "estimated_hours"
                    && c.old_value.as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0) > 0.0
            });

        let unit = unit_opt.unwrap_or(if has_any_points || candidate_wps.is_empty() {
            BurndownUnit::StoryPoints
        } else if has_any_hours {
            BurndownUnit::EstimatedHours
        } else {
            BurndownUnit::WorkPackageCount
        });

        let mut remaining_values = Vec::with_capacity(window.remaining_ticks.len());
        for &tick in &window.remaining_ticks {
            let mut sum = 0.0_f64;
            for wp in &candidate_wps {
                if wp.created_at > tick {
                    continue;
                }
                let mut cur_status = wp.status_id;
                let mut cur_sprint = wp.sprint_id;
                let mut cur_sp = wp.story_points;
                let mut cur_hours = wp.estimated_hours;

                if let Some(ch_list) = changes_by_wp.get(&wp.id) {
                    for ch in ch_list {
                        if ch.valid_from <= tick {
                            break;
                        }
                        let ov = ch.old_value.as_ref();
                        match ch.field_name.as_str() {
                            "sprint_id" => {
                                cur_sprint = ov.and_then(|v| v.as_i64());
                            }
                            "status_id" => {
                                if let Some(v) = ov.and_then(|v| v.as_i64()) {
                                    cur_status = v;
                                }
                            }
                            "story_points" => {
                                cur_sp = ov.and_then(|v| v.as_i64()).map(|n| n as i32);
                            }
                            "estimated_hours" => {
                                cur_hours = ov.and_then(|v| v.as_f64());
                            }
                            _ => {}
                        }
                    }
                }

                if cur_sprint == Some(sprint_id) && !closed_status_ids.contains(&cur_status) {
                    sum += match unit {
                        BurndownUnit::StoryPoints => cur_sp.unwrap_or(0).max(0) as f64,
                        BurndownUnit::EstimatedHours => cur_hours.unwrap_or(0.0).max(0.0),
                        BurndownUnit::WorkPackageCount => 1.0,
                    };
                }
            }
            remaining_values.push(sum);
        }

        let data = compute_burndown_series(status, unit, &window, remaining_values, &cal);
        Ok((sprint, data))
    }
}

pub struct BacklogRepo;

impl BacklogRepo {
    pub async fn get_project_backlog(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
    ) -> Result<BacklogOverview, DbError> {
        let sprints = SprintRepo::list_for_project(pool, org_id, project_id).await?;
        let buckets = sqlx::query_as::<_, BacklogBucketRow>(
            "SELECT id, org_id, project_id, name, position, created_at, updated_at
             FROM backlog_buckets
             WHERE org_id = $1 AND project_id = $2
             ORDER BY position ASC, id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;

        let wps = sqlx::query_as::<_, WorkPackageHydratedRow>(
            "SELECT wp.id, wp.org_id, wp.project_id,
                    p.identifier AS project_identifier, p.name AS project_name,
                    wp.type_id, t.name AS type_name, t.color AS type_color,
                    wp.status_id, s.name AS status_name, s.color AS status_color,
                    s.is_closed AS status_is_closed, s.is_readonly AS status_is_readonly,
                    wp.priority_id, pr.name AS priority_name, pr.color AS priority_color,
                    wp.category_id, c.name AS category_name,
                    wp.version_id, v.name AS version_name,
                    wp.author_id, ua.login AS author_login,
                    TRIM(CONCAT(ua.firstname, ' ', ua.lastname)) AS author_name,
                    wp.assigned_to_id, uas.login AS assigned_to_login,
                    CASE WHEN uas.id IS NOT NULL THEN TRIM(CONCAT(uas.firstname, ' ', uas.lastname)) ELSE NULL END AS assigned_to_name,
                    wp.responsible_id, wp.parent_id,
                    wp.hierarchy_path::text AS hierarchy_path,
                    (nlevel(wp.hierarchy_path) - 1)::int4 AS depth,
                    wp.subject, wp.description, wp.start_date, wp.due_date, wp.duration,
                    wp.done_ratio, wp.derived_done_ratio, wp.estimated_hours,
                    wp.derived_estimated_hours, wp.remaining_hours, wp.schedule_manually,
                    wp.ignore_non_working_days, wp.story_points, wp.sprint_id, wp.backlog_bucket_id,
                    wp.position, wp.lock_version, wp.custom_data, wp.created_at, wp.updated_at
             FROM work_packages wp
             INNER JOIN projects p ON p.org_id = wp.org_id AND p.id = wp.project_id
             INNER JOIN wp_types t ON t.org_id = wp.org_id AND t.id = wp.type_id
             INNER JOIN wp_statuses s ON s.org_id = wp.org_id AND s.id = wp.status_id
             LEFT JOIN priorities pr ON pr.org_id = wp.org_id AND pr.id = wp.priority_id
             LEFT JOIN categories c ON c.org_id = wp.org_id AND c.id = wp.category_id
             LEFT JOIN versions v ON v.org_id = wp.org_id AND v.id = wp.version_id
             INNER JOIN users ua ON ua.org_id = wp.org_id AND ua.id = wp.author_id
             LEFT JOIN users uas ON uas.org_id = wp.org_id AND uas.id = wp.assigned_to_id
             WHERE wp.org_id = $1 AND wp.project_id = $2
             ORDER BY wp.position ASC, wp.id ASC",
        )
        .bind(org_id)
        .bind(project_id)
        .fetch_all(pool)
        .await?;

        let mut backlog_items = Vec::new();
        let mut sprint_items: HashMap<i64, Vec<WorkPackageHydratedRow>> = HashMap::new();
        for s in &sprints {
            sprint_items.insert(s.id, Vec::new());
        }

        for wp in wps {
            if let Some(sid) = wp.sprint_id {
                sprint_items.entry(sid).or_default().push(wp);
            } else {
                backlog_items.push(wp);
            }
        }

        Ok(BacklogOverview {
            sprints,
            buckets,
            backlog_items,
            sprint_items,
        })
    }

    pub async fn create_bucket(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        name: &str,
        position: Option<i32>,
    ) -> Result<BacklogBucketRow, DbError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DbError::Validation("Bucket name cannot be empty".into()));
        }
        let pos: i32 = match position {
            Some(p) => p,
            None => {
                sqlx::query_scalar(
                    "SELECT COALESCE(MAX(position), -1) + 1 FROM backlog_buckets WHERE org_id = $1 AND project_id = $2",
                )
                .bind(org_id)
                .bind(project_id)
                .fetch_one(pool)
                .await?
            }
        };
        let row = sqlx::query_as::<_, BacklogBucketRow>(
            "INSERT INTO backlog_buckets (org_id, project_id, name, position)
             VALUES ($1, $2, $3, $4)
             RETURNING id, org_id, project_id, name, position, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(trimmed)
        .bind(pos)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update_bucket(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        bucket_id: i64,
        name: Option<&str>,
        position: Option<i32>,
    ) -> Result<BacklogBucketRow, DbError> {
        let existing = sqlx::query_as::<_, BacklogBucketRow>(
            "SELECT id, org_id, project_id, name, position, created_at, updated_at
             FROM backlog_buckets
             WHERE org_id = $1 AND project_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(bucket_id)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("BacklogBucket"))?;

        let eff_name = match name {
            Some(n) => {
                let t = n.trim();
                if t.is_empty() {
                    return Err(DbError::Validation("Bucket name cannot be empty".into()));
                }
                t.to_string()
            }
            None => existing.name,
        };
        let eff_pos = position.unwrap_or(existing.position);

        let updated = sqlx::query_as::<_, BacklogBucketRow>(
            "UPDATE backlog_buckets
             SET name = $4, position = $5, updated_at = NOW()
             WHERE org_id = $1 AND project_id = $2 AND id = $3
             RETURNING id, org_id, project_id, name, position, created_at, updated_at",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(bucket_id)
        .bind(&eff_name)
        .bind(eff_pos)
        .fetch_one(pool)
        .await?;
        Ok(updated)
    }

    pub async fn delete_bucket(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        bucket_id: i64,
    ) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM backlog_buckets WHERE org_id = $1 AND project_id = $2 AND id = $3",
        )
        .bind(org_id)
        .bind(project_id)
        .bind(bucket_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("BacklogBucket"));
        }
        Ok(())
    }

    pub async fn reorder_and_assign(
        pool: &PgPool,
        org_id: i64,
        project_id: i64,
        actor_id: i64,
        input: MoveBacklogItemInput,
    ) -> Result<WorkPackageHydratedRow, DbError> {
        validate_wp_sprint_bucket_xor(input.sprint_id, input.backlog_bucket_id)?;
        if let Some(Some(sp)) = input.story_points {
            validate_story_points(Some(sp))?;
        }

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_SPRINTS_BACKLOG)
            .bind((project_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let existing: (i64, Option<i64>, Option<i64>, Option<i32>, i32, i32) = sqlx::query_as(
            "SELECT project_id, sprint_id, backlog_bucket_id, story_points, position, lock_version
             FROM work_packages
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(input.work_package_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        if existing.0 != project_id {
            return Err(DbError::Validation(
                "Work package does not belong to this project".into(),
            ));
        }
        if let Some(lv) = input.lock_version {
            if lv != existing.5 {
                return Err(DbError::Core(CoreError::LockConflict {
                    entity: "WorkPackage",
                }));
            }
        }

        if let Some(sid) = input.sprint_id {
            let sprint_status: Option<String> = sqlx::query_scalar(
                "SELECT status FROM sprints WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(project_id)
            .bind(sid)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(status) = sprint_status else {
                return Err(DbError::Validation("Invalid sprint_id for project".into()));
            };
            if status == "completed" {
                return Err(DbError::Validation(
                    "Cannot assign work packages to a completed sprint".into(),
                ));
            }
        }

        if let Some(bid) = input.backlog_bucket_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM backlog_buckets WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(project_id)
            .bind(bid)
            .fetch_optional(&mut *tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation(
                    "Invalid backlog_bucket_id for project".into(),
                ));
            }
        }

        let eff_sp = input.story_points.unwrap_or(existing.3);
        let desired_pos = input.position.unwrap_or(existing.4).max(0);

        sqlx::query(
            "UPDATE work_packages
             SET sprint_id = $3,
                 backlog_bucket_id = $4,
                 story_points = $5,
                 position = $6,
                 lock_version = lock_version + 1,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(input.work_package_id)
        .bind(input.sprint_id)
        .bind(input.backlog_bucket_id)
        .bind(eff_sp)
        .bind(desired_pos)
        .execute(&mut *tx)
        .await?;

        reindex_backlog_container_tx(
            &mut tx,
            org_id,
            project_id,
            input.sprint_id,
            input.backlog_bucket_id,
            input.work_package_id,
            desired_pos,
            input.ordered_ids.as_deref(),
        )
        .await?;

        let mut changes = Vec::new();
        if existing.1 != input.sprint_id {
            changes.push(JournalChangeInput {
                field_name: "sprint_id".to_string(),
                old_value: Some(json!(existing.1)),
                new_value: Some(json!(input.sprint_id)),
            });
        }
        if existing.2 != input.backlog_bucket_id {
            changes.push(JournalChangeInput {
                field_name: "backlog_bucket_id".to_string(),
                old_value: Some(json!(existing.2)),
                new_value: Some(json!(input.backlog_bucket_id)),
            });
        }
        if existing.3 != eff_sp {
            changes.push(JournalChangeInput {
                field_name: "story_points".to_string(),
                old_value: Some(json!(existing.3)),
                new_value: Some(json!(eff_sp)),
            });
        }
        if !changes.is_empty() {
            JournalRepo::append_wp_journal_tx(
                &mut tx,
                org_id,
                input.work_package_id,
                actor_id,
                None,
                false,
                json!({ "type": "backlog_updated" }),
                &changes,
            )
            .await?;
        }

        let hydrated = WorkPackageRepo::get_hydrated_by_id(&mut *tx, org_id, input.work_package_id)
            .await?
            .ok_or(DbError::NotFound("WorkPackage"))?;

        tx.commit().await?;
        Ok(hydrated)
    }
}

#[allow(clippy::too_many_arguments)]
async fn reindex_backlog_container_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: i64,
    project_id: i64,
    sprint_id: Option<i64>,
    backlog_bucket_id: Option<i64>,
    moved_wp_id: i64,
    desired_pos: i32,
    explicit_order: Option<&[i64]>,
) -> Result<(), DbError> {
    let mut others: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM work_packages
         WHERE org_id = $1
           AND project_id = $2
           AND sprint_id IS NOT DISTINCT FROM $3
           AND backlog_bucket_id IS NOT DISTINCT FROM $4
           AND id <> $5
         ORDER BY position ASC, id ASC",
    )
    .bind(org_id)
    .bind(project_id)
    .bind(sprint_id)
    .bind(backlog_bucket_id)
    .bind(moved_wp_id)
    .fetch_all(&mut **tx)
    .await?;

    let final_order: Vec<i64> = if let Some(req_order) = explicit_order {
        let mut all_valid: HashSet<i64> = others.iter().copied().collect();
        all_valid.insert(moved_wp_id);
        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(all_valid.len());
        for &id in req_order {
            if all_valid.contains(&id) && seen.insert(id) {
                out.push(id);
            }
        }
        if seen.insert(moved_wp_id) {
            let idx = (desired_pos.max(0) as usize).min(out.len());
            out.insert(idx, moved_wp_id);
        }
        for id in others {
            if seen.insert(id) {
                out.push(id);
            }
        }
        out
    } else {
        let idx = (desired_pos.max(0) as usize).min(others.len());
        others.insert(idx, moved_wp_id);
        others
    };

    for (pos, id) in final_order.into_iter().enumerate() {
        sqlx::query(
            "UPDATE work_packages SET position = $3, updated_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(id)
        .bind(pos as i32)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
