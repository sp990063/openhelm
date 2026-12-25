use crate::{
    ApprovalEngineRepo, ApprovalRequestDetail, CreateNotification, CustomFieldRepo,
    CustomFieldWithOptions, DbError, JournalChangeInput, JournalRepo, NotificationRepo,
    NotificationRow, RescheduleEngine, WorkflowApprovalGateRepo, WorkflowApprovalGateRow,
    WorkingDaysRepo, LOCK_NS_WORK_PACKAGES,
};
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{
    normalize_wp_schedule_fields, validate_and_normalize_custom_data,
    validate_direct_status_transition, validate_story_points, validate_wp_dates_and_metrics,
    validate_wp_sprint_bucket_xor, ApprovalGateId, ApprovalRequest, ApprovalRequestId,
    ApprovalRequestStatus, BulkWorkPackageAction, CoreError, CustomFieldFormat,
    CustomFieldValidationSpec, EnabledModule, OrgId, Permission, ScheduleFieldInput, StatusId,
    TransitionAction, TypeId, UserId, WorkPackageId, WorkflowApprovalGate,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkPackageRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub type_id: i64,
    pub status_id: i64,
    pub priority_id: Option<i64>,
    pub category_id: Option<i64>,
    pub version_id: Option<i64>,
    pub author_id: i64,
    pub assigned_to_id: Option<i64>,
    pub responsible_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub hierarchy_path: String,
    pub depth: i32,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: i32,
    pub derived_done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub derived_estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub schedule_manually: bool,
    pub ignore_non_working_days: bool,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: i32,
    pub lock_version: i32,
    pub custom_data: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkPackageHydratedRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub type_id: i64,
    pub type_name: String,
    pub type_color: String,
    pub status_id: i64,
    pub status_name: String,
    pub status_color: String,
    pub status_is_closed: bool,
    pub status_is_readonly: bool,
    pub priority_id: Option<i64>,
    pub priority_name: Option<String>,
    pub priority_color: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub version_id: Option<i64>,
    pub version_name: Option<String>,
    pub author_id: i64,
    pub author_login: String,
    pub author_name: String,
    pub assigned_to_id: Option<i64>,
    pub assigned_to_login: Option<String>,
    pub assigned_to_name: Option<String>,
    pub responsible_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub hierarchy_path: String,
    pub depth: i32,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: i32,
    pub derived_done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub derived_estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub schedule_manually: bool,
    pub ignore_non_working_days: bool,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: i32,
    pub lock_version: i32,
    pub custom_data: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct CreateWorkPackage {
    pub project_id: i64,
    pub type_id: Option<i64>,
    pub status_id: Option<i64>,
    pub priority_id: Option<i64>,
    pub category_id: Option<i64>,
    pub version_id: Option<i64>,
    pub author_id: i64,
    pub assigned_to_id: Option<i64>,
    pub responsible_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub schedule_manually: bool,
    pub ignore_non_working_days: bool,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: i32,
    pub custom_data: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateWorkPackage {
    pub lock_version: Option<i32>,
    pub project_id: Option<i64>,
    pub type_id: Option<i64>,
    pub status_id: Option<i64>,
    pub initiate_approval: Option<bool>,
    pub priority_id: Option<Option<i64>>,
    pub category_id: Option<Option<i64>>,
    pub version_id: Option<Option<i64>>,
    pub assigned_to_id: Option<Option<i64>>,
    pub responsible_id: Option<Option<i64>>,
    pub parent_id: Option<Option<i64>>,
    pub subject: Option<String>,
    pub description: Option<Option<String>>,
    pub start_date: Option<Option<NaiveDate>>,
    pub due_date: Option<Option<NaiveDate>>,
    pub duration: Option<Option<i32>>,
    pub done_ratio: Option<i32>,
    pub estimated_hours: Option<Option<f64>>,
    pub remaining_hours: Option<Option<f64>>,
    pub schedule_manually: Option<bool>,
    pub ignore_non_working_days: Option<bool>,
    pub story_points: Option<Option<i32>>,
    pub sprint_id: Option<Option<i64>>,
    pub backlog_bucket_id: Option<Option<i64>>,
    pub position: Option<i32>,
    pub custom_data: Option<Value>,
    pub comment: Option<String>,
    pub comment_is_internal: bool,
}

#[derive(Debug, Clone)]
pub struct BulkExecuteInput {
    pub action: BulkWorkPackageAction,
    pub work_package_ids: Vec<i64>,
    pub target_project_id: Option<i64>,
    pub updates: UpdateWorkPackage,
}

#[derive(Debug, Clone)]
pub struct BulkExecuteOutcome {
    pub action: BulkWorkPackageAction,
    pub updated_count: usize,
    pub deleted_count: usize,
    pub work_package_ids: Vec<i64>,
    pub work_packages: Vec<WorkPackageHydratedRow>,
    pub notifications: Vec<NotificationRow>,
}

#[derive(Debug, Clone)]
pub struct UpdateWorkPackageOutcome {
    pub wp: WorkPackageHydratedRow,
    pub pending_approval: Option<ApprovalRequestDetail>,
    pub approval_locked_initiated: bool,
    pub notifications: Vec<NotificationRow>,
    pub cascaded_work_packages: Vec<WorkPackageHydratedRow>,
}

fn to_validation_specs(cfs: &[CustomFieldWithOptions]) -> Vec<CustomFieldValidationSpec> {
    cfs.iter()
        .filter_map(|cf| {
            let fmt = CustomFieldFormat::try_from(cf.field.field_format.as_str()).ok()?;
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
        .collect()
}

async fn validate_cf_entity_refs_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: i64,
    specs: &[CustomFieldValidationSpec],
    custom_data: &Value,
) -> Result<(), DbError> {
    let Some(obj) = custom_data.as_object() else {
        return Ok(());
    };
    for spec in specs {
        let Some(val) = obj.get(&spec.field_key) else {
            continue;
        };
        if val.is_null() {
            continue;
        }
        match spec.field_format {
            CustomFieldFormat::User => {
                if let Some(uid) = val.as_i64() {
                    let exists: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
                    )
                    .bind(org_id)
                    .bind(uid)
                    .fetch_optional(&mut **tx)
                    .await?;
                    if exists.is_none() {
                        return Err(DbError::Validation(format!(
                            "Custom field '{}' references unknown user {}",
                            spec.field_key, uid
                        )));
                    }
                }
            }
            CustomFieldFormat::Version => {
                if let Some(vid) = val.as_i64() {
                    let exists: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM versions WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_id)
                    .bind(vid)
                    .fetch_optional(&mut **tx)
                    .await?;
                    if exists.is_none() {
                        return Err(DbError::Validation(format!(
                            "Custom field '{}' references unknown version {}",
                            spec.field_key, vid
                        )));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub struct WorkPackageRepo;

impl WorkPackageRepo {
    pub async fn get_raw_by_id(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Option<WorkPackageRow>, DbError> {
        let row = sqlx::query_as::<_, WorkPackageRow>(
            "SELECT id, org_id, project_id, type_id, status_id, priority_id, category_id,
                    version_id, author_id, assigned_to_id, responsible_id, parent_id,
                    hierarchy_path::text AS hierarchy_path,
                    (nlevel(hierarchy_path) - 1)::int4 AS depth,
                    subject, description, start_date, due_date, duration, done_ratio,
                    derived_done_ratio, estimated_hours, derived_estimated_hours,
                    remaining_hours, schedule_manually, ignore_non_working_days,
                    story_points, sprint_id, backlog_bucket_id, position, lock_version, custom_data,
                    created_at, updated_at
             FROM work_packages
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn get_hydrated_by_id<'e, E: sqlx::PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Option<WorkPackageHydratedRow>, DbError> {
        let row = sqlx::query_as::<_, WorkPackageHydratedRow>(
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
             WHERE wp.org_id = $1 AND wp.id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(exec)
        .await?;
        Ok(row)
    }

    pub async fn list_hydrated_by_ids<'e, E: sqlx::PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        wp_ids: &[i64],
    ) -> Result<Vec<WorkPackageHydratedRow>, DbError> {
        if wp_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, WorkPackageHydratedRow>(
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
             WHERE wp.org_id = $1 AND wp.id = ANY($2)
             ORDER BY wp.id ASC",
        )
        .bind(org_id)
        .bind(wp_ids)
        .fetch_all(exec)
        .await?;
        Ok(rows)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        is_admin: bool,
        input: CreateWorkPackage,
    ) -> Result<(WorkPackageHydratedRow, Vec<NotificationRow>), DbError> {
        if input.subject.trim().is_empty() {
            return Err(DbError::Validation("Work package subject cannot be empty".into()));
        }

        // Resolve default type/status if omitted
        let (type_id, is_milestone): (i64, bool) = match input.type_id {
            Some(tid) => {
                let row: Option<(i64, bool)> = sqlx::query_as(
                    "SELECT id, is_milestone FROM wp_types WHERE org_id = $1 AND id = $2",
                )
                .bind(org_id)
                .bind(tid)
                .fetch_optional(pool)
                .await?;
                row.ok_or(DbError::Validation("Invalid type_id".into()))?
            }
            None => {
                let def: Option<(i64, bool)> = sqlx::query_as(
                    "SELECT id, is_milestone FROM wp_types WHERE org_id = $1 ORDER BY is_default DESC, position ASC, id ASC LIMIT 1",
                )
                .bind(org_id)
                .fetch_optional(pool)
                .await?;
                def.ok_or(DbError::Validation("No work package type configured in organization".into()))?
            }
        };

        let (status_id, default_done_ratio): (i64, i32) = match input.status_id {
            Some(sid) => {
                let row: Option<(i64, i32)> = sqlx::query_as(
                    "SELECT id, default_done_ratio FROM wp_statuses WHERE org_id = $1 AND id = $2",
                )
                .bind(org_id)
                .bind(sid)
                .fetch_optional(pool)
                .await?;
                row.ok_or(DbError::Validation("Invalid status_id".into()))?
            }
            None => {
                let row: Option<(i64, i32)> = sqlx::query_as(
                    "SELECT id, default_done_ratio FROM wp_statuses WHERE org_id = $1 ORDER BY is_default DESC, position ASC, id ASC LIMIT 1",
                )
                .bind(org_id)
                .fetch_optional(pool)
                .await?;
                row.ok_or(DbError::Validation("No work package status configured in organization".into()))?
            }
        };

        let done_ratio = input.done_ratio.unwrap_or(default_done_ratio);
        validate_wp_dates_and_metrics(input.start_date, input.due_date, input.duration, done_ratio)?;
        validate_wp_sprint_bucket_xor(input.sprint_id, input.backlog_bucket_id)?;
        validate_story_points(input.story_points)?;

        let applicable_cfs =
            CustomFieldRepo::list_applicable_for_wp(pool, org_id, input.project_id, type_id).await?;
        let cf_specs = to_validation_specs(&applicable_cfs);
        let normalized_incoming_cf =
            normalize_custom_data_keys(&applicable_cfs, input.custom_data.as_ref());
        let validated_custom_data = validate_and_normalize_custom_data(
            &cf_specs,
            None,
            normalized_incoming_cf.as_ref(),
            true,
            is_admin,
        )?;

        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_WORK_PACKAGES)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        // Validate optional FKs in org_id
        if let Some(pid) = input.priority_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM priorities WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(pid)
            .fetch_optional(&mut *tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation("Invalid priority_id".into()));
            }
        }
        if let Some(cid) = input.category_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM categories WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(input.project_id)
            .bind(cid)
            .fetch_optional(&mut *tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation(
                    "Invalid category_id for this project".into(),
                ));
            }
        }
        if let Some(vid) = input.version_id {
            validate_version_for_project_tx(&mut tx, org_id, input.project_id, vid).await?;
        }
        if let Some(sid) = input.sprint_id {
            let sprint_status: Option<String> = sqlx::query_scalar(
                "SELECT status FROM sprints WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(input.project_id)
            .bind(sid)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(status) = sprint_status else {
                return Err(DbError::Validation(
                    "Invalid sprint_id for this project".into(),
                ));
            };
            if status == "completed" {
                return Err(DbError::Validation(
                    "Cannot assign work packages to a completed sprint".into(),
                ));
            }
        }
        if !is_admin {
            let is_gated_target: bool = sqlx::query_scalar(
                "SELECT EXISTS(
                    SELECT 1 FROM workflow_approval_gates
                    WHERE org_id = $1 AND type_id = $2 AND to_status_id = $3 AND enabled = TRUE
                )",
            )
            .bind(org_id)
            .bind(type_id)
            .bind(status_id)
            .fetch_one(&mut *tx)
            .await?;
            if is_gated_target {
                return Err(DbError::Validation(
                    "Cannot create a work package directly in an approval-gated target status"
                        .into(),
                ));
            }
        }
        if let Some(bid) = input.backlog_bucket_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM backlog_buckets WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(input.project_id)
            .bind(bid)
            .fetch_optional(&mut *tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation(
                    "Invalid backlog_bucket_id for this project".into(),
                ));
            }
        }
        for (label, uid_opt) in [
            ("assigned_to_id", input.assigned_to_id),
            ("responsible_id", input.responsible_id),
        ] {
            if let Some(uid) = uid_opt {
                let ok: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
                )
                .bind(org_id)
                .bind(uid)
                .fetch_optional(&mut *tx)
                .await?;
                if ok.is_none() {
                    return Err(DbError::Validation(format!("Invalid {label}")));
                }
            }
        }

        validate_cf_entity_refs_tx(&mut tx, org_id, &cf_specs, &validated_custom_data).await?;

        let parent_path: Option<String> = if let Some(parent_id) = input.parent_id {
            let p: Option<String> = sqlx::query_scalar(
                "SELECT hierarchy_path::text FROM work_packages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(parent_id)
            .fetch_optional(&mut *tx)
            .await?;
            Some(p.ok_or(DbError::Validation(
                "parent_id does not exist in this organization".into(),
            ))?)
        } else {
            None
        };

        let cal = WorkingDaysRepo::load_calendar_tx(&mut tx, org_id).await?;
        let norm_sched = normalize_wp_schedule_fields(
            &cal,
            ScheduleFieldInput {
                start_date: input.start_date,
                due_date: input.due_date,
                duration: input.duration,
                start_date_changed: input.start_date.is_some(),
                due_date_changed: input.due_date.is_some(),
                duration_changed: input.duration.is_some(),
                ignore_nwd: input.ignore_non_working_days,
                ignore_nwd_changed: false,
                is_milestone,
            },
        )?;
        validate_wp_dates_and_metrics(
            norm_sched.start_date,
            norm_sched.due_date,
            norm_sched.duration,
            done_ratio,
        )?;

        let created_ts: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *tx)
            .await?;

        let next_id: i64 = sqlx::query_scalar(
            "SELECT nextval(pg_get_serial_sequence('work_packages', 'id'))",
        )
        .fetch_one(&mut *tx)
        .await?;

        let hierarchy_path = match parent_path {
            Some(pp) => format!("{pp}.{next_id}"),
            None => next_id.to_string(),
        };

        sqlx::query(
            "INSERT INTO work_packages (
                id, org_id, project_id, type_id, status_id, priority_id, category_id,
                version_id, author_id, assigned_to_id, responsible_id, parent_id,
                hierarchy_path, subject, description, start_date, due_date, duration,
                done_ratio, estimated_hours, remaining_hours, schedule_manually,
                ignore_non_working_days, story_points, sprint_id, backlog_bucket_id,
                position, custom_data, created_at, updated_at
             )
             VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11, $12,
                $13::text::ltree, $14, $15, $16, $17, $18,
                $19, $20, $21, $22,
                $23, $24, $25, $26,
                $27, $28, $29, $29
             )",
        )
        .bind(next_id)
        .bind(org_id)
        .bind(input.project_id)
        .bind(type_id)
        .bind(status_id)
        .bind(input.priority_id)
        .bind(input.category_id)
        .bind(input.version_id)
        .bind(input.author_id)
        .bind(input.assigned_to_id)
        .bind(input.responsible_id)
        .bind(input.parent_id)
        .bind(&hierarchy_path)
        .bind(input.subject.trim())
        .bind(&input.description)
        .bind(norm_sched.start_date)
        .bind(norm_sched.due_date)
        .bind(norm_sched.duration)
        .bind(done_ratio)
        .bind(input.estimated_hours)
        .bind(input.remaining_hours)
        .bind(input.schedule_manually)
        .bind(input.ignore_non_working_days)
        .bind(input.story_points)
        .bind(input.sprint_id)
        .bind(input.backlog_bucket_id)
        .bind(input.position)
        .bind(&validated_custom_data)
        .bind(created_ts)
        .execute(&mut *tx)
        .await?;

        let mut init_changes = vec![
            JournalChangeInput {
                field_name: "subject".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(input.subject.trim())),
            },
            JournalChangeInput {
                field_name: "status_id".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(status_id)),
            },
            JournalChangeInput {
                field_name: "type_id".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(type_id)),
            },
        ];
        if let Some(aid) = input.assigned_to_id {
            init_changes.push(JournalChangeInput {
                field_name: "assigned_to_id".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(aid)),
            });
        }
        if let Some(sd) = norm_sched.start_date {
            init_changes.push(JournalChangeInput {
                field_name: "start_date".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(sd)),
            });
        }
        if let Some(dd) = norm_sched.due_date {
            init_changes.push(JournalChangeInput {
                field_name: "due_date".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(dd)),
            });
        }
        if let Some(dur) = norm_sched.duration {
            init_changes.push(JournalChangeInput {
                field_name: "duration".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(dur)),
            });
        }
        if let Some(sp) = input.story_points {
            init_changes.push(JournalChangeInput {
                field_name: "story_points".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(sp)),
            });
        }
        if let Some(eh) = input.estimated_hours {
            init_changes.push(JournalChangeInput {
                field_name: "estimated_hours".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(eh)),
            });
        }
        if let Some(sid) = input.sprint_id {
            init_changes.push(JournalChangeInput {
                field_name: "sprint_id".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(sid)),
            });
        }
        if let Some(bid) = input.backlog_bucket_id {
            init_changes.push(JournalChangeInput {
                field_name: "backlog_bucket_id".to_string(),
                old_value: None,
                new_value: Some(serde_json::json!(bid)),
            });
        }

        let jwc = JournalRepo::append_wp_journal_with_ts_tx(
            &mut tx,
            org_id,
            next_id,
            input.author_id,
            None,
            false,
            serde_json::json!({ "type": "created" }),
            &init_changes,
            Some(created_ts),
        )
        .await?;

        if input.parent_id.is_some() || !input.schedule_manually {
            RescheduleEngine::recompute_from_seeds_tx(
                &mut tx,
                org_id,
                input.author_id,
                &[next_id],
                serde_json::json!({ "type": "auto_schedule", "trigger_wp_id": next_id }),
            )
            .await?;
        }

        let mut notifs = Vec::new();
        if let Some(aid) = input.assigned_to_id {
            if aid != input.author_id {
                notifs = NotificationRepo::create_many_tx(
                    &mut tx,
                    org_id,
                    &[CreateNotification {
                        recipient_id: aid,
                        actor_id: Some(input.author_id),
                        resource_type: "WorkPackage".to_string(),
                        resource_id: next_id,
                        journal_id: Some(jwc.journal.id),
                        reason: "assigned".to_string(),
                        payload: serde_json::json!({
                            "work_package_id": next_id,
                            "subject": input.subject.trim(),
                            "project_id": input.project_id,
                        }),
                    }],
                )
                .await?;
            }
        }

        let hydrated = Self::get_hydrated_by_id(&mut *tx, org_id, next_id)
            .await?
            .ok_or(DbError::NotFound("WorkPackage"))?;
        tx.commit().await?;
        Ok((hydrated, notifs))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        actor_id: i64,
        is_admin: bool,
        user_role_ids: &[i64],
        input: UpdateWorkPackage,
    ) -> Result<UpdateWorkPackageOutcome, DbError> {
        let mut tx = pool.begin().await?;
        let outcome = Self::update_tx(
            &mut tx,
            org_id,
            wp_id,
            actor_id,
            is_admin,
            user_role_ids,
            input,
        )
        .await?;
        tx.commit().await?;
        Ok(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp_id: i64,
        actor_id: i64,
        is_admin: bool,
        user_role_ids: &[i64],
        input: UpdateWorkPackage,
    ) -> Result<UpdateWorkPackageOutcome, DbError> {
        if input.parent_id.is_some() {
            sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
                .bind(LOCK_NS_WORK_PACKAGES)
                .bind((org_id & 0x7FFF_FFFF) as i32)
                .execute(&mut **tx)
                .await?;
        }

        let existing = sqlx::query_as::<_, WorkPackageRow>(
            "SELECT id, org_id, project_id, type_id, status_id, priority_id, category_id,
                    version_id, author_id, assigned_to_id, responsible_id, parent_id,
                    hierarchy_path::text AS hierarchy_path,
                    (nlevel(hierarchy_path) - 1)::int4 AS depth,
                    subject, description, start_date, due_date, duration, done_ratio,
                    derived_done_ratio, estimated_hours, derived_estimated_hours,
                    remaining_hours, schedule_manually, ignore_non_working_days,
                    story_points, sprint_id, backlog_bucket_id, position, lock_version, custom_data,
                    created_at, updated_at
             FROM work_packages
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        if let Some(expected_lv) = input.lock_version {
            if expected_lv != existing.lock_version {
                return Err(DbError::Core(CoreError::LockConflict {
                    entity: "WorkPackage",
                }));
            }
        }

        let eff_type_id = input.type_id.unwrap_or(existing.type_id);
        let requested_status_id = input.status_id.unwrap_or(existing.status_id);
        let status_changing = requested_status_id != existing.status_id;

        let current_status_readonly: bool = sqlx::query_scalar(
            "SELECT is_readonly FROM wp_statuses WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(existing.status_id)
        .fetch_one(&mut **tx)
        .await?;
        let has_non_status_edits = input.project_id.is_some_and(|v| v != existing.project_id)
            || input.type_id.is_some_and(|v| v != existing.type_id)
            || input.priority_id.is_some_and(|v| v != existing.priority_id)
            || input.category_id.is_some_and(|v| v != existing.category_id)
            || input.version_id.is_some_and(|v| v != existing.version_id)
            || input.assigned_to_id.is_some_and(|v| v != existing.assigned_to_id)
            || input.responsible_id.is_some_and(|v| v != existing.responsible_id)
            || input.parent_id.is_some_and(|v| v != existing.parent_id)
            || input.subject.as_ref().is_some_and(|v| v.trim() != existing.subject)
            || input.description.as_ref().is_some_and(|v| *v != existing.description)
            || input.start_date.is_some_and(|v| v != existing.start_date)
            || input.due_date.is_some_and(|v| v != existing.due_date)
            || input.duration.is_some_and(|v| v != existing.duration)
            || input.done_ratio.is_some_and(|v| v != existing.done_ratio)
            || input.estimated_hours.is_some_and(|v| v != existing.estimated_hours)
            || input.remaining_hours.is_some_and(|v| v != existing.remaining_hours)
            || input.schedule_manually.is_some_and(|v| v != existing.schedule_manually)
            || input.ignore_non_working_days.is_some_and(|v| v != existing.ignore_non_working_days)
            || input.story_points.is_some_and(|v| v != existing.story_points)
            || input.sprint_id.is_some_and(|v| v != existing.sprint_id)
            || input.backlog_bucket_id.is_some_and(|v| v != existing.backlog_bucket_id)
            || input.position.is_some_and(|v| v != existing.position)
            || input.custom_data.is_some();
        if current_status_readonly && !is_admin && (!status_changing || has_non_status_edits) {
            return Err(DbError::Validation(
                "Work package is in a read-only status".into(),
            ));
        }

        let eff_subject = match &input.subject {
            Some(s) => {
                if s.trim().is_empty() {
                    return Err(DbError::Validation("Subject cannot be empty".into()));
                }
                s.trim().to_string()
            }
            None => existing.subject.clone(),
        };
        let eff_description = input
            .description
            .clone()
            .unwrap_or_else(|| existing.description.clone());
        let eff_priority_id = input.priority_id.unwrap_or(existing.priority_id);
        let eff_project_id = input.project_id.unwrap_or(existing.project_id);
        let mut eff_category_id = input.category_id.unwrap_or(existing.category_id);
        let mut eff_version_id = input.version_id.unwrap_or(existing.version_id);
        let eff_assigned_to_id = input.assigned_to_id.unwrap_or(existing.assigned_to_id);
        let eff_responsible_id = input.responsible_id.unwrap_or(existing.responsible_id);
        let raw_start_date = input.start_date.unwrap_or(existing.start_date);
        let raw_due_date = input.due_date.unwrap_or(existing.due_date);
        let raw_duration = input.duration.unwrap_or(existing.duration);
        let eff_done_ratio = input.done_ratio.unwrap_or(existing.done_ratio);
        let eff_estimated_hours = input.estimated_hours.unwrap_or(existing.estimated_hours);
        let eff_remaining_hours = input.remaining_hours.unwrap_or(existing.remaining_hours);
        let eff_schedule_manually = input
            .schedule_manually
            .unwrap_or(existing.schedule_manually);
        let eff_ignore_nwd = input
            .ignore_non_working_days
            .unwrap_or(existing.ignore_non_working_days);
        let eff_story_points = input.story_points.unwrap_or(existing.story_points);
        let mut eff_sprint_id = input.sprint_id.unwrap_or(existing.sprint_id);
        let mut eff_backlog_bucket_id = input.backlog_bucket_id.unwrap_or(existing.backlog_bucket_id);
        let eff_position = input.position.unwrap_or(existing.position);

        validate_story_points(eff_story_points)?;

        let eff_is_milestone: bool = if let Some(tid) = input.type_id {
            sqlx::query_scalar::<_, bool>(
                "SELECT is_milestone FROM wp_types WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(tid)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(DbError::Validation("Invalid type_id".into()))?
        } else {
            sqlx::query_scalar::<_, bool>(
                "SELECT is_milestone FROM wp_types WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(existing.type_id)
            .fetch_optional(&mut **tx)
            .await?
            .unwrap_or(false)
        };

        let pairwise_start_dur = input.start_date.flatten().is_some()
            && input.duration.flatten().is_some()
            && input.due_date.is_none();
        let pairwise_due_dur = input.due_date.flatten().is_some()
            && input.duration.flatten().is_some()
            && input.start_date.is_none();
        let cal = WorkingDaysRepo::load_calendar_tx(tx, org_id).await?;
        let norm_sched = normalize_wp_schedule_fields(
            &cal,
            ScheduleFieldInput {
                start_date: raw_start_date,
                due_date: raw_due_date,
                duration: raw_duration,
                start_date_changed: input.start_date.is_some_and(|v| v != existing.start_date)
                    || pairwise_start_dur,
                due_date_changed: input.due_date.is_some_and(|v| v != existing.due_date)
                    || pairwise_due_dur,
                duration_changed: input.duration.is_some_and(|v| v != existing.duration)
                    || pairwise_start_dur
                    || pairwise_due_dur,
                ignore_nwd: eff_ignore_nwd,
                ignore_nwd_changed: input
                    .ignore_non_working_days
                    .is_some_and(|v| v != existing.ignore_non_working_days),
                is_milestone: eff_is_milestone,
            },
        )?;
        let eff_start_date = norm_sched.start_date;
        let eff_due_date = norm_sched.due_date;
        let eff_duration = norm_sched.duration;

        validate_wp_dates_and_metrics(eff_start_date, eff_due_date, eff_duration, eff_done_ratio)?;

        // Validate changed optional FKs & project_id move
        if eff_project_id != existing.project_id {
            let proj_ok: Option<(bool, Vec<String>)> = sqlx::query_as(
                "SELECT active, enabled_modules FROM projects WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(eff_project_id)
            .fetch_optional(&mut **tx)
            .await?;
            let Some((_active, mods)) = proj_ok else {
                return Err(DbError::Validation("Target project_id does not exist".into()));
            };
            if !mods.iter().any(|m| m == "work_package_tracking") {
                return Err(DbError::Core(CoreError::Forbidden(
                    "Module 'work_package_tracking' is disabled for target project".into(),
                )));
            }
            if input.category_id.is_none() {
                if let Some(cid) = eff_category_id {
                    let cat_ok: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM categories WHERE org_id = $1 AND project_id = $2 AND id = $3",
                    )
                    .bind(org_id)
                    .bind(eff_project_id)
                    .bind(cid)
                    .fetch_optional(&mut **tx)
                    .await?;
                    if cat_ok.is_none() {
                        eff_category_id = None;
                    }
                }
            }
            if input.backlog_bucket_id.is_none() {
                eff_backlog_bucket_id = None;
            }
            if input.sprint_id.is_none() {
                if let Some(sid) = eff_sprint_id {
                    let sprint_ok: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM sprints WHERE org_id = $1 AND project_id = $2 AND id = $3",
                    )
                    .bind(org_id)
                    .bind(eff_project_id)
                    .bind(sid)
                    .fetch_optional(&mut **tx)
                    .await?;
                    if sprint_ok.is_none() {
                        eff_sprint_id = None;
                    }
                }
            }
            if input.version_id.is_none() {
                if let Some(vid) = eff_version_id {
                    match validate_version_for_project_tx(tx, org_id, eff_project_id, vid).await {
                        Ok(()) => {}
                        Err(DbError::Validation(_)) => {
                            eff_version_id = None;
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        validate_wp_sprint_bucket_xor(eff_sprint_id, eff_backlog_bucket_id)?;
        if let Some(tid) = input.type_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM wp_types WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(tid)
            .fetch_optional(&mut **tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation("Invalid type_id".into()));
            }
        }
        if let Some(Some(pid)) = input.priority_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM priorities WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(pid)
            .fetch_optional(&mut **tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation("Invalid priority_id".into()));
            }
        }
        if let Some(Some(cid)) = input.category_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM categories WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(eff_project_id)
            .bind(cid)
            .fetch_optional(&mut **tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation("Invalid category_id for project".into()));
            }
        }
        if let Some(Some(vid)) = input.version_id {
            if eff_project_id != existing.project_id || Some(vid) != existing.version_id {
                validate_version_for_project_tx(tx, org_id, eff_project_id, vid).await?;
            }
        }
        if let Some(Some(sid)) = input.sprint_id {
            let sprint_status: Option<String> = sqlx::query_scalar(
                "SELECT status FROM sprints WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(eff_project_id)
            .bind(sid)
            .fetch_optional(&mut **tx)
            .await?;
            let Some(status) = sprint_status else {
                return Err(DbError::Validation("Invalid sprint_id for project".into()));
            };
            if Some(sid) != existing.sprint_id && status == "completed" {
                return Err(DbError::Validation(
                    "Cannot assign work packages to a completed sprint".into(),
                ));
            }
        }
        if let Some(Some(bid)) = input.backlog_bucket_id {
            let ok: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM backlog_buckets WHERE org_id = $1 AND project_id = $2 AND id = $3",
            )
            .bind(org_id)
            .bind(eff_project_id)
            .bind(bid)
            .fetch_optional(&mut **tx)
            .await?;
            if ok.is_none() {
                return Err(DbError::Validation(
                    "Invalid backlog_bucket_id for project".into(),
                ));
            }
        }
        for (label, uid_opt) in [
            ("assigned_to_id", input.assigned_to_id.flatten()),
            ("responsible_id", input.responsible_id.flatten()),
        ] {
            if let Some(uid) = uid_opt {
                let ok: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status <> 'deleted'",
                )
                .bind(org_id)
                .bind(uid)
                .fetch_optional(&mut **tx)
                .await?;
                if ok.is_none() {
                    return Err(DbError::Validation(format!("Invalid {label}")));
                }
            }
        }

        // Custom fields validation
        let applicable_cfs = CustomFieldRepo::list_applicable_for_wp_conn(
            tx,
            org_id,
            eff_project_id,
            eff_type_id,
        )
        .await?;
        let cf_specs = to_validation_specs(&applicable_cfs);
        let normalized_incoming_cf =
            normalize_custom_data_keys(&applicable_cfs, input.custom_data.as_ref());
        let eff_custom_data = if normalized_incoming_cf.is_some() {
            let normalized = validate_and_normalize_custom_data(
                &cf_specs,
                Some(&existing.custom_data),
                normalized_incoming_cf.as_ref(),
                false,
                is_admin,
            )?;
            validate_cf_entity_refs_tx(tx, org_id, &cf_specs, &normalized).await?;
            normalized
        } else {
            existing.custom_data.clone()
        };

        // Parent re-parenting with ltree cycle check
        let mut eff_parent_id = existing.parent_id;
        if let Some(req_parent) = input.parent_id {
            if req_parent != existing.parent_id {
                if req_parent == Some(wp_id) {
                    return Err(DbError::Validation(
                        "Work package cannot be its own parent".into(),
                    ));
                }

                let old_path = existing.hierarchy_path.clone();
                let new_path = match req_parent {
                    Some(pid) => {
                        let parent_path: Option<String> = sqlx::query_scalar(
                            "SELECT hierarchy_path::text FROM work_packages WHERE org_id = $1 AND id = $2",
                        )
                        .bind(org_id)
                        .bind(pid)
                        .fetch_optional(&mut **tx)
                        .await?;
                        let parent_path = parent_path.ok_or(DbError::Validation(
                            "Target parent work package does not exist in this organization".into(),
                        ))?;

                        let is_cycle: bool = sqlx::query_scalar(
                            "SELECT $1::text::ltree <@ $2::text::ltree",
                        )
                        .bind(&parent_path)
                        .bind(&old_path)
                        .fetch_one(&mut **tx)
                        .await?;
                        if is_cycle {
                            return Err(DbError::Validation(
                                "Work package hierarchy cycle detected".into(),
                            ));
                        }
                        format!("{parent_path}.{wp_id}")
                    }
                    None => wp_id.to_string(),
                };

                sqlx::query(
                    "UPDATE work_packages
                     SET hierarchy_path = CASE
                             WHEN id = $2 THEN $3::text::ltree
                             ELSE $3::text::ltree || subpath(hierarchy_path, nlevel($4::text::ltree))
                         END,
                         updated_at = NOW()
                     WHERE org_id = $1 AND hierarchy_path <@ $4::text::ltree",
                )
                .bind(org_id)
                .bind(wp_id)
                .bind(&new_path)
                .bind(&old_path)
                .execute(&mut **tx)
                .await?;

                eff_parent_id = req_parent;
            }
        }

        // Unconditionally check pending approval lock so routing/type/project fields cannot be hijacked
        let pending_row = ApprovalEngineRepo::get_pending_request_tx(tx, org_id, wp_id).await?;
        if let Some(ref pending) = pending_row {
            let routing_mutated = eff_type_id != existing.type_id
                || eff_project_id != existing.project_id
                || eff_assigned_to_id != existing.assigned_to_id
                || eff_responsible_id != existing.responsible_id;
            if routing_mutated {
                return Err(DbError::Core(CoreError::ApprovalGateLocked {
                    request_id: pending.id,
                }));
            }
        }

        // Workflow & Status Gate check when status changes
        let mut gate_to_initiate: Option<WorkflowApprovalGateRow> = None;
        if status_changing {
            let status_exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM wp_statuses WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(requested_status_id)
            .fetch_optional(&mut **tx)
            .await?;
            if status_exists.is_none() {
                return Err(DbError::Validation("Invalid target status_id".into()));
            }

            if !is_admin {
                let allowed: bool = sqlx::query_scalar(
                    "SELECT EXISTS(
                        SELECT 1 FROM workflows
                        WHERE org_id = $1 AND type_id = $2
                          AND old_status_id = $3 AND new_status_id = $4
                          AND role_id = ANY($5)
                          AND (NOT assignee OR $6 = $7)
                          AND (NOT author OR $6 = $8)
                    )",
                )
                .bind(org_id)
                .bind(eff_type_id)
                .bind(existing.status_id)
                .bind(requested_status_id)
                .bind(user_role_ids)
                .bind(actor_id)
                .bind(eff_assigned_to_id)
                .bind(existing.author_id)
                .fetch_one(&mut **tx)
                .await?;

                if !allowed {
                    return Err(DbError::Core(CoreError::InvalidWorkflowTransition {
                        from_status_id: existing.status_id,
                        to_status_id: requested_status_id,
                    }));
                }
            }

            let core_pending = pending_row.as_ref().map(|r| ApprovalRequest {
                id: ApprovalRequestId::new(r.id),
                org_id: OrgId::new(r.org_id),
                work_package_id: WorkPackageId::new(r.work_package_id),
                gate_id: ApprovalGateId::new(r.gate_id),
                from_status_id: StatusId::new(r.from_status_id),
                target_status_id: StatusId::new(r.target_status_id),
                reject_to_status_id: StatusId::new(r.reject_to_status_id),
                requested_by_id: UserId::new(r.requested_by_id),
                current_step_order: r.current_step_order,
                total_steps: r.total_steps,
                status: ApprovalRequestStatus::Pending,
            });

            let existing_type_gate = WorkflowApprovalGateRepo::find_matching_gate_row(
                &mut **tx,
                org_id,
                existing.type_id,
                existing.status_id,
                requested_status_id,
            )
            .await?;
            let eff_type_gate = if eff_type_id != existing.type_id {
                WorkflowApprovalGateRepo::find_matching_gate_row(
                    &mut **tx,
                    org_id,
                    eff_type_id,
                    existing.status_id,
                    requested_status_id,
                )
                .await?
            } else {
                None
            };

            if eff_type_id != existing.type_id {
                if let Some(gate_block) = existing_type_gate.as_ref().or(eff_type_gate.as_ref()) {
                    return Err(DbError::Core(CoreError::ApprovalGateMoveLocked {
                        request_id: pending_row.as_ref().map_or(0, |p| p.id),
                        gate_id: Some(gate_block.id),
                        gate_name: Some(gate_block.name.clone()),
                        from_status_id: existing.status_id,
                        to_status_id: requested_status_id,
                    }));
                }
            }

            let matching_gate_row = existing_type_gate;
            let core_gate = matching_gate_row.as_ref().map(|g| WorkflowApprovalGate {
                id: ApprovalGateId::new(g.id),
                org_id: OrgId::new(g.org_id),
                type_id: TypeId::new(g.type_id),
                from_status_id: StatusId::new(g.from_status_id),
                to_status_id: StatusId::new(g.to_status_id),
                reject_to_status_id: StatusId::new(g.reject_to_status_id),
                name: g.name.clone(),
                enabled: g.enabled,
                require_comment_on_approve: g.require_comment_on_approve,
            });

            match validate_direct_status_transition(
                core_pending.as_ref(),
                core_gate.as_ref(),
                StatusId::new(requested_status_id),
            ) {
                Ok(TransitionAction::ProceedDirectly) => {}
                Ok(TransitionAction::LockAndCreateRequest { .. }) => {
                    if input.initiate_approval == Some(false) {
                        return Err(DbError::Core(CoreError::ApprovalGateMoveLocked {
                            request_id: 0,
                            gate_id: matching_gate_row.as_ref().map(|g| g.id),
                            gate_name: matching_gate_row.as_ref().map(|g| g.name.clone()),
                            from_status_id: existing.status_id,
                            to_status_id: requested_status_id,
                        }));
                    }
                    gate_to_initiate = matching_gate_row;
                }
                Err(CoreError::ApprovalGateLocked { request_id }) => {
                    if input.initiate_approval == Some(false) {
                        return Err(DbError::Core(CoreError::ApprovalGateMoveLocked {
                            request_id,
                            gate_id: pending_row.as_ref().map(|p| p.gate_id),
                            gate_name: matching_gate_row.as_ref().map(|g| g.name.clone()),
                            from_status_id: existing.status_id,
                            to_status_id: requested_status_id,
                        }));
                    }
                    return Err(DbError::Core(CoreError::ApprovalGateLocked { request_id }));
                }
                Err(e) => return Err(DbError::Core(e)),
            }
        }

        // Keep wp.status_id locked at existing.status_id when Status Gate triggers
        let final_status_id = if gate_to_initiate.is_some() {
            existing.status_id
        } else {
            requested_status_id
        };

        let updated_res = sqlx::query(
            "UPDATE work_packages
             SET project_id = $3,
                 type_id = $4,
                 status_id = $5,
                 priority_id = $6,
                 category_id = $7,
                 version_id = $8,
                 assigned_to_id = $9,
                 responsible_id = $10,
                 parent_id = $11,
                 subject = $12,
                 description = $13,
                 start_date = $14,
                 due_date = $15,
                 duration = $16,
                 done_ratio = $17,
                 estimated_hours = $18,
                 remaining_hours = $19,
                 schedule_manually = $20,
                 ignore_non_working_days = $21,
                 story_points = $22,
                 sprint_id = $23,
                 backlog_bucket_id = $24,
                 position = $25,
                 custom_data = $26,
                 lock_version = lock_version + 1,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2 AND lock_version = $27",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(eff_project_id)
        .bind(eff_type_id)
        .bind(final_status_id)
        .bind(eff_priority_id)
        .bind(eff_category_id)
        .bind(eff_version_id)
        .bind(eff_assigned_to_id)
        .bind(eff_responsible_id)
        .bind(eff_parent_id)
        .bind(&eff_subject)
        .bind(&eff_description)
        .bind(eff_start_date)
        .bind(eff_due_date)
        .bind(eff_duration)
        .bind(eff_done_ratio)
        .bind(eff_estimated_hours)
        .bind(eff_remaining_hours)
        .bind(eff_schedule_manually)
        .bind(eff_ignore_nwd)
        .bind(eff_story_points)
        .bind(eff_sprint_id)
        .bind(eff_backlog_bucket_id)
        .bind(eff_position)
        .bind(&eff_custom_data)
        .bind(existing.lock_version)
        .execute(&mut **tx)
        .await?;

        if updated_res.rows_affected() == 0 {
            return Err(DbError::Core(CoreError::LockConflict {
                entity: "WorkPackage",
            }));
        }

        // Compute journal_changes diff
        let changes = compute_wp_changes(
            &existing,
            eff_project_id,
            eff_type_id,
            final_status_id,
            eff_priority_id,
            eff_category_id,
            eff_version_id,
            eff_assigned_to_id,
            eff_responsible_id,
            eff_parent_id,
            &eff_subject,
            &eff_description,
            eff_start_date,
            eff_due_date,
            eff_duration,
            eff_done_ratio,
            eff_estimated_hours,
            eff_remaining_hours,
            eff_schedule_manually,
            eff_ignore_nwd,
            eff_story_points,
            eff_sprint_id,
            eff_backlog_bucket_id,
            &eff_custom_data,
        );

        let mut pending_approval: Option<ApprovalRequestDetail> = None;
        let mut notifications: Vec<NotificationRow> = Vec::new();
        let mut approval_locked_initiated = false;
        let trimmed_comment = input
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let effective_is_internal = input.comment_is_internal && trimmed_comment.is_some();

        if let Some(gate_row) = gate_to_initiate {
            approval_locked_initiated = true;
            let (req_row, _jid, gate_notifs) = ApprovalEngineRepo::initiate_gate_in_tx(
                tx,
                org_id,
                wp_id,
                actor_id,
                &gate_row,
                &changes,
            )
            .await?;
            notifications.extend(gate_notifs);
            pending_approval = Some(
                ApprovalEngineRepo::get_pending_for_wp_tx(tx, org_id, req_row.id).await?,
            );

            if let Some(comment_text) = trimmed_comment {
                let comment_jwc = JournalRepo::append_wp_journal_tx(
                    tx,
                    org_id,
                    wp_id,
                    actor_id,
                    Some(comment_text),
                    effective_is_internal,
                    serde_json::json!({ "type": "updated" }),
                    &[],
                )
                .await?;
                notifications.extend(
                    notify_wp_journal_recipients_tx(
                        tx,
                        org_id,
                        eff_project_id,
                        wp_id,
                        actor_id,
                        eff_assigned_to_id,
                        &eff_subject,
                        comment_jwc.journal.id,
                        effective_is_internal,
                    )
                    .await?,
                );
            }
        } else if !changes.is_empty() && effective_is_internal {
            // Emit non-internal field change journal + notifications, then separate internal comment journal + ViewInternalComments-filtered notifications
            let change_jwc = JournalRepo::append_wp_journal_tx(
                tx,
                org_id,
                wp_id,
                actor_id,
                None,
                false,
                serde_json::json!({ "type": "updated" }),
                &changes,
            )
            .await?;
            notifications.extend(
                notify_wp_journal_recipients_tx(
                    tx,
                    org_id,
                    eff_project_id,
                    wp_id,
                    actor_id,
                    eff_assigned_to_id,
                    &eff_subject,
                    change_jwc.journal.id,
                    false,
                )
                .await?,
            );

            let comment_jwc = JournalRepo::append_wp_journal_tx(
                tx,
                org_id,
                wp_id,
                actor_id,
                trimmed_comment,
                true,
                serde_json::json!({ "type": "updated" }),
                &[],
            )
            .await?;
            notifications.extend(
                notify_wp_journal_recipients_tx(
                    tx,
                    org_id,
                    eff_project_id,
                    wp_id,
                    actor_id,
                    eff_assigned_to_id,
                    &eff_subject,
                    comment_jwc.journal.id,
                    true,
                )
                .await?,
            );
        } else if !changes.is_empty() || trimmed_comment.is_some() {
            let jwc = JournalRepo::append_wp_journal_tx(
                tx,
                org_id,
                wp_id,
                actor_id,
                trimmed_comment,
                effective_is_internal,
                serde_json::json!({ "type": "updated" }),
                &changes,
            )
            .await?;
            notifications.extend(
                notify_wp_journal_recipients_tx(
                    tx,
                    org_id,
                    eff_project_id,
                    wp_id,
                    actor_id,
                    eff_assigned_to_id,
                    &eff_subject,
                    jwc.journal.id,
                    effective_is_internal,
                )
                .await?,
            );
        }

        let scheduling_touched = eff_start_date != existing.start_date
            || eff_due_date != existing.due_date
            || eff_duration != existing.duration
            || eff_schedule_manually != existing.schedule_manually
            || eff_ignore_nwd != existing.ignore_non_working_days
            || eff_parent_id != existing.parent_id
            || eff_type_id != existing.type_id;

        let mut cascaded_work_packages = Vec::new();
        if scheduling_touched {
            let mut seeds = vec![wp_id];
            if eff_parent_id != existing.parent_id {
                if let Some(old_pid) = existing.parent_id {
                    seeds.push(old_pid);
                }
            }
            let updated_ids = RescheduleEngine::recompute_from_seeds_tx(
                tx,
                org_id,
                actor_id,
                &seeds,
                serde_json::json!({ "type": "auto_schedule", "trigger_wp_id": wp_id }),
            )
            .await?;
            let other_ids: Vec<i64> = updated_ids.into_iter().filter(|&id| id != wp_id).collect();
            if !other_ids.is_empty() {
                cascaded_work_packages =
                    Self::list_hydrated_by_ids(&mut **tx, org_id, &other_ids).await?;
            }
        }

        let hydrated = Self::get_hydrated_by_id(&mut **tx, org_id, wp_id)
            .await?
            .ok_or(DbError::NotFound("WorkPackage"))?;

        if pending_approval.is_none() {
            pending_approval =
                ApprovalEngineRepo::get_pending_for_wp_in_tx(tx, org_id, wp_id).await?;
        }

        Ok(UpdateWorkPackageOutcome {
            wp: hydrated,
            pending_approval,
            approval_locked_initiated,
            notifications,
            cascaded_work_packages,
        })
    }

    pub async fn delete(pool: &PgPool, org_id: i64, wp_id: i64) -> Result<(), DbError> {
        Self::delete_with_actor(pool, org_id, None, wp_id).await?;
        Ok(())
    }

    pub async fn delete_with_actor(
        pool: &PgPool,
        org_id: i64,
        actor_id: Option<i64>,
        wp_id: i64,
    ) -> Result<Vec<WorkPackageHydratedRow>, DbError> {
        let mut tx = pool.begin().await?;
        let cascaded = Self::delete_with_actor_tx(&mut tx, org_id, actor_id, wp_id).await?;
        tx.commit().await?;
        Ok(cascaded)
    }

    pub async fn delete_with_actor_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        actor_id: Option<i64>,
        wp_id: i64,
    ) -> Result<Vec<WorkPackageHydratedRow>, DbError> {
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_WORK_PACKAGES)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut **tx)
            .await?;

        let existing = sqlx::query_as::<_, WorkPackageRow>(
            "SELECT id, org_id, project_id, type_id, status_id, priority_id, category_id,
                    version_id, author_id, assigned_to_id, responsible_id, parent_id,
                    hierarchy_path::text AS hierarchy_path,
                    (nlevel(hierarchy_path) - 1)::int4 AS depth,
                    subject, description, start_date, due_date, duration, done_ratio,
                    derived_done_ratio, estimated_hours, derived_estimated_hours,
                    remaining_hours, schedule_manually, ignore_non_working_days,
                    story_points, sprint_id, backlog_bucket_id, position, lock_version, custom_data,
                    created_at, updated_at
             FROM work_packages
             WHERE org_id = $1 AND id = $2
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        let succ_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT CASE
                WHEN relation_type = 'precedes' THEN to_id
                ELSE from_id
             END
             FROM work_package_relations
             WHERE org_id = $1
               AND (
                   (relation_type = 'precedes' AND from_id = $2)
                   OR (relation_type = 'follows' AND to_id = $2)
               )",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_all(&mut **tx)
        .await?;

        let parent_path: Option<String> = if let Some(pid) = existing.parent_id {
            sqlx::query_scalar(
                "SELECT hierarchy_path::text FROM work_packages WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(pid)
            .fetch_optional(&mut **tx)
            .await?
        } else {
            None
        };

        // Promote direct children and strip deleted node from descendant hierarchy_paths
        sqlx::query(
            "UPDATE work_packages SET parent_id = $3, updated_at = NOW()
             WHERE org_id = $1 AND parent_id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(existing.parent_id)
        .execute(&mut **tx)
        .await?;

        if let Some(pp) = parent_path {
            sqlx::query(
                "UPDATE work_packages
                 SET hierarchy_path = $3::text::ltree || subpath(hierarchy_path, nlevel($2::text::ltree)),
                     updated_at = NOW()
                 WHERE org_id = $1 AND hierarchy_path <@ $2::text::ltree AND id <> $4",
            )
            .bind(org_id)
            .bind(&existing.hierarchy_path)
            .bind(&pp)
            .bind(wp_id)
            .execute(&mut **tx)
            .await?;
        } else {
            sqlx::query(
                "UPDATE work_packages
                 SET hierarchy_path = subpath(hierarchy_path, nlevel($2::text::ltree)),
                     updated_at = NOW()
                 WHERE org_id = $1 AND hierarchy_path <@ $2::text::ltree AND id <> $3",
            )
            .bind(org_id)
            .bind(&existing.hierarchy_path)
            .bind(wp_id)
            .execute(&mut **tx)
            .await?;
        }

        // Clean up journals/attachments/watchers for deleted WP
        sqlx::query(
            "DELETE FROM journals WHERE org_id = $1 AND journable_type = 'WorkPackage' AND journable_id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "DELETE FROM attachments WHERE org_id = $1 AND container_type = 'WorkPackage' AND container_id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "DELETE FROM watchers WHERE org_id = $1 AND watchable_type = 'WorkPackage' AND watchable_id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .execute(&mut **tx)
        .await?;

        sqlx::query("DELETE FROM work_packages WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(wp_id)
            .execute(&mut **tx)
            .await?;

        let mut seeds = succ_ids;
        if let Some(pid) = existing.parent_id {
            seeds.push(pid);
        }
        let cascaded = if !seeds.is_empty() {
            let eff_actor = actor_id.unwrap_or(existing.author_id);
            let updated_ids = RescheduleEngine::recompute_from_seeds_tx(
                tx,
                org_id,
                eff_actor,
                &seeds,
                serde_json::json!({ "type": "wp_deleted_reschedule", "deleted_wp_id": wp_id }),
            )
            .await?;
            Self::list_hydrated_by_ids(&mut **tx, org_id, &updated_ids).await?
        } else {
            Vec::new()
        };

        Ok(cascaded)
    }

    pub async fn bulk_execute(
        pool: &PgPool,
        org_id: i64,
        actor_id: i64,
        is_admin: bool,
        input: BulkExecuteInput,
    ) -> Result<BulkExecuteOutcome, DbError> {
        let mut seen = HashSet::new();
        let mut dedup_ids = Vec::with_capacity(input.work_package_ids.len());
        for id in input.work_package_ids {
            if seen.insert(id) {
                dedup_ids.push(id);
            }
        }
        if dedup_ids.is_empty() {
            return Err(DbError::Validation(
                "work_package_ids cannot be empty".into(),
            ));
        }
        let effective_target_pid = input.target_project_id.or(input.updates.project_id);
        if input.action == BulkWorkPackageAction::Move && effective_target_pid.is_none() {
            return Err(DbError::Validation(
                "target_project_id is required for bulk move".into(),
            ));
        }

        let mut tx = pool.begin().await?;

        if input.action != BulkWorkPackageAction::Delete {
            if let Some(target_pid) = effective_target_pid {
                let target_proj: Option<(bool, Vec<String>)> = sqlx::query_as(
                    "SELECT public, enabled_modules FROM projects WHERE org_id = $1 AND id = $2",
                )
                .bind(org_id)
                .bind(target_pid)
                .fetch_optional(&mut *tx)
                .await?;
                let Some((target_public, target_mods)) = target_proj else {
                    return Err(DbError::NotFound("Project"));
                };
                if !target_mods
                    .iter()
                    .any(|m| m == EnabledModule::WorkPackageTracking.as_str())
                {
                    return Err(DbError::Core(CoreError::Forbidden(
                        "Module 'work_package_tracking' is disabled for target project".into(),
                    )));
                }
                if !is_admin {
                    let target_perms = crate::ProjectRbacRepo::effective_permissions_conn(
                        &mut tx,
                        org_id,
                        target_pid,
                        target_public,
                        actor_id,
                    )
                    .await?;
                    if !target_perms.contains(Permission::AddWorkPackages) {
                        return Err(DbError::Core(CoreError::Forbidden(
                            "Missing required permission: add_work_packages on target project"
                                .into(),
                        )));
                    }
                }
            }
        }

        let existing_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM work_packages WHERE org_id = $1 AND id = ANY($2)",
        )
        .bind(org_id)
        .bind(&dedup_ids)
        .fetch_one(&mut *tx)
        .await?;
        if existing_count != dedup_ids.len() as i64 {
            return Err(DbError::NotFound("WorkPackage"));
        }

        let mut updated_wps = Vec::new();
        let mut notifications = Vec::new();
        let mut deleted_count = 0usize;

        for wp_id in &dedup_ids {
            let wp_info: Option<(i64, Option<i64>)> = sqlx::query_as(
                "SELECT project_id, assigned_to_id FROM work_packages WHERE org_id = $1 AND id = $2 FOR UPDATE",
            )
            .bind(org_id)
            .bind(*wp_id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((proj_id, current_assignee)) = wp_info else {
                return Err(DbError::NotFound("WorkPackage"));
            };

            let proj_info: Option<(bool, Vec<String>)> = sqlx::query_as(
                "SELECT public, enabled_modules FROM projects WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(proj_id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((proj_public, proj_mods)) = proj_info else {
                return Err(DbError::NotFound("Project"));
            };
            if !proj_mods
                .iter()
                .any(|m| m == EnabledModule::WorkPackageTracking.as_str())
            {
                return Err(DbError::Core(CoreError::Forbidden(
                    "Module 'work_package_tracking' is disabled for project".into(),
                )));
            }

            if !is_admin {
                let perms = crate::ProjectRbacRepo::effective_permissions_conn(
                    &mut tx,
                    org_id,
                    proj_id,
                    proj_public,
                    actor_id,
                )
                .await?;
                match input.action {
                    BulkWorkPackageAction::Edit | BulkWorkPackageAction::Move => {
                        if !perms.contains(Permission::EditWorkPackages) {
                            return Err(DbError::Core(CoreError::Forbidden(
                                "Missing required permission: edit_work_packages".into(),
                            )));
                        }
                        if let Some(new_assignee) = input.updates.assigned_to_id {
                            if new_assignee != current_assignee
                                && !perms.contains(Permission::AssignWorkPackages)
                            {
                                return Err(DbError::Core(CoreError::Forbidden(
                                    "Missing required permission: assign_work_packages".into(),
                                )));
                            }
                        }
                        if input
                            .updates
                            .comment
                            .as_deref()
                            .is_some_and(|c| !c.trim().is_empty())
                        {
                            let need_perm = if input.updates.comment_is_internal {
                                Permission::AddInternalComments
                            } else {
                                Permission::AddWorkPackageNotes
                            };
                            if !perms.contains(need_perm) {
                                return Err(DbError::Core(CoreError::Forbidden(format!(
                                    "Missing required permission: {}",
                                    need_perm.as_str()
                                ))));
                            }
                        }
                    }
                    BulkWorkPackageAction::Delete => {
                        if !perms.contains(Permission::DeleteWorkPackages) {
                            return Err(DbError::Core(CoreError::Forbidden(
                                "Missing required permission: delete_work_packages".into(),
                            )));
                        }
                    }
                }
            }

            match input.action {
                BulkWorkPackageAction::Edit | BulkWorkPackageAction::Move => {
                    let role_ids = crate::ProjectRbacRepo::effective_role_ids_with_public_fallback_conn(
                        &mut tx,
                        org_id,
                        proj_id,
                        proj_public,
                        actor_id,
                    )
                    .await?;
                    let mut wp_update = input.updates.clone();
                    wp_update.project_id = effective_target_pid;
                    if wp_update.initiate_approval.is_none() {
                        wp_update.initiate_approval = Some(false);
                    }
                    let outcome = Self::update_tx(
                        &mut tx,
                        org_id,
                        *wp_id,
                        actor_id,
                        is_admin,
                        &role_ids,
                        wp_update,
                    )
                    .await?;
                    updated_wps.push(outcome.wp);
                    notifications.extend(outcome.notifications);
                }
                BulkWorkPackageAction::Delete => {
                    Self::delete_with_actor_tx(&mut tx, org_id, Some(actor_id), *wp_id).await?;
                    deleted_count += 1;
                }
            }
        }

        tx.commit().await?;

        Ok(BulkExecuteOutcome {
            action: input.action,
            updated_count: updated_wps.len(),
            deleted_count,
            work_package_ids: dedup_ids,
            work_packages: updated_wps,
            notifications,
        })
    }
}

pub fn normalize_custom_data_keys(
    applicable_cfs: &[CustomFieldWithOptions],
    incoming: Option<&Value>,
) -> Option<Value> {
    let incoming_val = incoming?;
    let Some(obj) = incoming_val.as_object() else {
        return Some(incoming_val.clone());
    };
    let literal_keys: HashSet<&str> = applicable_cfs
        .iter()
        .map(|cf| cf.field.field_key.as_str())
        .collect();
    let mut id_to_key: HashMap<String, &str> = HashMap::with_capacity(applicable_cfs.len() * 2);
    for cf in applicable_cfs {
        id_to_key.insert(format!("cf_{}", cf.field.id), cf.field.field_key.as_str());
        id_to_key.insert(
            format!("custom_field_{}", cf.field.id),
            cf.field.field_key.as_str(),
        );
    }

    let mut out = serde_json::Map::with_capacity(obj.len());
    for (k, v) in obj {
        if literal_keys.contains(k.as_str()) {
            out.insert(k.clone(), v.clone());
        } else if let Some(mapped) = id_to_key.get(k.as_str()) {
            out.insert((*mapped).to_string(), v.clone());
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    Some(Value::Object(out))
}

#[allow(clippy::too_many_arguments)]
fn compute_wp_changes(
    existing: &WorkPackageRow,
    project_id: i64,
    type_id: i64,
    status_id: i64,
    priority_id: Option<i64>,
    category_id: Option<i64>,
    version_id: Option<i64>,
    assigned_to_id: Option<i64>,
    responsible_id: Option<i64>,
    parent_id: Option<i64>,
    subject: &str,
    description: &Option<String>,
    start_date: Option<NaiveDate>,
    due_date: Option<NaiveDate>,
    duration: Option<i32>,
    done_ratio: i32,
    estimated_hours: Option<f64>,
    remaining_hours: Option<f64>,
    schedule_manually: bool,
    ignore_non_working_days: bool,
    story_points: Option<i32>,
    sprint_id: Option<i64>,
    backlog_bucket_id: Option<i64>,
    custom_data: &Value,
) -> Vec<JournalChangeInput> {
    let mut changes = Vec::new();
    macro_rules! cmp_field {
        ($name:expr, $old:expr, $new:expr) => {
            if $old != $new {
                changes.push(JournalChangeInput {
                    field_name: $name.to_string(),
                    old_value: Some(serde_json::json!($old)),
                    new_value: Some(serde_json::json!($new)),
                });
            }
        };
    }

    cmp_field!("project_id", existing.project_id, project_id);
    cmp_field!("type_id", existing.type_id, type_id);
    cmp_field!("status_id", existing.status_id, status_id);
    cmp_field!("priority_id", existing.priority_id, priority_id);
    cmp_field!("category_id", existing.category_id, category_id);
    cmp_field!("version_id", existing.version_id, version_id);
    cmp_field!("assigned_to_id", existing.assigned_to_id, assigned_to_id);
    cmp_field!("responsible_id", existing.responsible_id, responsible_id);
    cmp_field!("parent_id", existing.parent_id, parent_id);
    cmp_field!("subject", existing.subject, subject);
    cmp_field!("description", existing.description.as_deref(), description.as_deref());
    cmp_field!("start_date", existing.start_date, start_date);
    cmp_field!("due_date", existing.due_date, due_date);
    cmp_field!("duration", existing.duration, duration);
    cmp_field!("done_ratio", existing.done_ratio, done_ratio);
    cmp_field!("estimated_hours", existing.estimated_hours, estimated_hours);
    cmp_field!("remaining_hours", existing.remaining_hours, remaining_hours);
    cmp_field!("schedule_manually", existing.schedule_manually, schedule_manually);
    cmp_field!(
        "ignore_non_working_days",
        existing.ignore_non_working_days,
        ignore_non_working_days
    );
    cmp_field!("story_points", existing.story_points, story_points);
    cmp_field!("sprint_id", existing.sprint_id, sprint_id);
    cmp_field!("backlog_bucket_id", existing.backlog_bucket_id, backlog_bucket_id);

    let old_obj: HashMap<&str, &Value> = existing
        .custom_data
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.as_str(), v)).collect())
        .unwrap_or_default();
    let new_obj: HashMap<&str, &Value> = custom_data
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.as_str(), v)).collect())
        .unwrap_or_default();

    let mut all_keys: Vec<&str> = old_obj
        .keys()
        .chain(new_obj.keys())
        .copied()
        .collect();
    all_keys.sort_unstable();
    all_keys.dedup();
    for k in all_keys {
        let ov = old_obj.get(k).copied().cloned();
        let nv = new_obj.get(k).copied().cloned();
        if ov != nv {
            changes.push(JournalChangeInput {
                field_name: format!("custom_field:{k}"),
                old_value: ov,
                new_value: nv,
            });
        }
    }
    changes
}

async fn validate_version_for_project_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: i64,
    eff_project_id: i64,
    version_id: i64,
) -> Result<(), DbError> {
    let ver: Option<(i64, String, String)> = sqlx::query_as(
        "SELECT project_id, status, sharing FROM versions WHERE org_id = $1 AND id = $2",
    )
    .bind(org_id)
    .bind(version_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((ver_project_id, status, sharing)) = ver else {
        return Err(DbError::Validation("Invalid version_id".into()));
    };
    if status == "closed" {
        return Err(DbError::Validation(
            "Cannot assign work package to a closed version".into(),
        ));
    }
    let compatible: bool = match sharing.as_str() {
        "none" => ver_project_id == eff_project_id,
        "system" => true,
        "descendants" => sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM projects wp
                INNER JOIN projects vp ON vp.org_id = wp.org_id
                WHERE wp.org_id = $1 AND wp.id = $2 AND vp.id = $3
                  AND wp.path <@ vp.path
            )",
        )
        .bind(org_id)
        .bind(eff_project_id)
        .bind(ver_project_id)
        .fetch_one(&mut **tx)
        .await?,
        "hierarchy" => sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM projects wp
                INNER JOIN projects vp ON vp.org_id = wp.org_id
                WHERE wp.org_id = $1 AND wp.id = $2 AND vp.id = $3
                  AND (wp.path <@ vp.path OR vp.path <@ wp.path)
            )",
        )
        .bind(org_id)
        .bind(eff_project_id)
        .bind(ver_project_id)
        .fetch_one(&mut **tx)
        .await?,
        "tree" => sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM projects wp
                INNER JOIN projects vp ON vp.org_id = wp.org_id
                WHERE wp.org_id = $1 AND wp.id = $2 AND vp.id = $3
                  AND subpath(wp.path, 0, 1) = subpath(vp.path, 0, 1)
            )",
        )
        .bind(org_id)
        .bind(eff_project_id)
        .bind(ver_project_id)
        .fetch_one(&mut **tx)
        .await?,
        _ => false,
    };
    if !compatible {
        return Err(DbError::Validation(
            "Version is not shared with this project".into(),
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn notify_wp_journal_recipients_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: i64,
    project_id: i64,
    wp_id: i64,
    actor_id: i64,
    assigned_to_id: Option<i64>,
    subject: &str,
    journal_id: i64,
    is_internal: bool,
) -> Result<Vec<NotificationRow>, DbError> {
    let watcher_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT user_id FROM watchers
         WHERE org_id = $1 AND watchable_type = 'WorkPackage' AND watchable_id = $2",
    )
    .bind(org_id)
    .bind(wp_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut recipients: HashSet<i64> = watcher_ids.into_iter().collect();
    if let Some(aid) = assigned_to_id {
        recipients.insert(aid);
    }
    recipients.remove(&actor_id);

    if recipients.is_empty() {
        return Ok(Vec::new());
    }

    let project_public: bool = if is_internal {
        sqlx::query_scalar("SELECT public FROM projects WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(project_id)
            .fetch_optional(&mut **tx)
            .await?
            .unwrap_or(false)
    } else {
        false
    };

    let reason = if is_internal {
        "internal_comment".to_string()
    } else {
        "updated".to_string()
    };

    let mut pending_notifs = Vec::new();
    for rid in recipients {
        if is_internal {
            let is_rec_admin: bool = sqlx::query_scalar(
                "SELECT admin FROM users WHERE org_id = $1 AND id = $2",
            )
            .bind(org_id)
            .bind(rid)
            .fetch_optional(&mut **tx)
            .await?
            .unwrap_or(false);
            if !is_rec_admin {
                let perms = crate::ProjectRbacRepo::effective_permissions_conn(
                    tx,
                    org_id,
                    project_id,
                    project_public,
                    rid,
                )
                .await?;
                if !perms.contains(Permission::ViewInternalComments) {
                    continue;
                }
            }
        }

        pending_notifs.push(CreateNotification {
            recipient_id: rid,
            actor_id: Some(actor_id),
            resource_type: "WorkPackage".to_string(),
            resource_id: wp_id,
            journal_id: Some(journal_id),
            reason: reason.clone(),
            payload: serde_json::json!({
                "work_package_id": wp_id,
                "subject": subject,
                "project_id": project_id,
                "is_internal": is_internal,
            }),
        });
    }

    if pending_notifs.is_empty() {
        return Ok(Vec::new());
    }

    NotificationRepo::create_many_tx(tx, org_id, &pending_notifs).await
}
