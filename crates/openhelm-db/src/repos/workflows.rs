use crate::DbError;
use chrono::{DateTime, Utc};
use openhelm_core::ApproverType;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::HashMap;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkflowRow {
    pub id: i64,
    pub org_id: i64,
    pub type_id: i64,
    pub role_id: i64,
    pub old_status_id: i64,
    pub new_status_id: i64,
    pub assignee: bool,
    pub author: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct WorkflowFilter {
    pub type_id: Option<i64>,
    pub role_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct CreateWorkflowRule {
    pub type_id: i64,
    pub role_id: i64,
    pub old_status_id: i64,
    pub new_status_id: i64,
    pub assignee: bool,
    pub author: bool,
}

#[derive(Debug, Clone)]
pub struct WorkflowTransitionSpec {
    pub old_status_id: i64,
    pub new_status_id: i64,
    pub assignee: bool,
    pub author: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateWorkflowRule {
    pub assignee: Option<bool>,
    pub author: Option<bool>,
}

pub struct WorkflowRepo;

impl WorkflowRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        filter: WorkflowFilter,
    ) -> Result<Vec<WorkflowRow>, DbError> {
        let rows = sqlx::query_as::<_, WorkflowRow>(
            "SELECT id, org_id, type_id, role_id, old_status_id, new_status_id, assignee, author, created_at
             FROM workflows
             WHERE org_id = $1
               AND ($2::bigint IS NULL OR type_id = $2)
               AND ($3::bigint IS NULL OR role_id = $3)
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(filter.type_id)
        .bind(filter.role_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        workflow_id: i64,
    ) -> Result<Option<WorkflowRow>, DbError> {
        let row = sqlx::query_as::<_, WorkflowRow>(
            "SELECT id, org_id, type_id, role_id, old_status_id, new_status_id, assignee, author, created_at
             FROM workflows WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(workflow_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateWorkflowRule,
    ) -> Result<WorkflowRow, DbError> {
        let row = sqlx::query_as::<_, WorkflowRow>(
            "INSERT INTO workflows (org_id, type_id, role_id, old_status_id, new_status_id, assignee, author)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING id, org_id, type_id, role_id, old_status_id, new_status_id, assignee, author, created_at",
        )
        .bind(org_id)
        .bind(input.type_id)
        .bind(input.role_id)
        .bind(input.old_status_id)
        .bind(input.new_status_id)
        .bind(input.assignee)
        .bind(input.author)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn replace_matrix_for_type_role(
        pool: &PgPool,
        org_id: i64,
        type_id: i64,
        role_id: i64,
        transitions: &[WorkflowTransitionSpec],
    ) -> Result<Vec<WorkflowRow>, DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("DELETE FROM workflows WHERE org_id = $1 AND type_id = $2 AND role_id = $3")
            .bind(org_id)
            .bind(type_id)
            .bind(role_id)
            .execute(&mut *tx)
            .await?;

        let mut created = Vec::with_capacity(transitions.len());
        for t in transitions {
            let row = sqlx::query_as::<_, WorkflowRow>(
                "INSERT INTO workflows (org_id, type_id, role_id, old_status_id, new_status_id, assignee, author)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)
                 RETURNING id, org_id, type_id, role_id, old_status_id, new_status_id, assignee, author, created_at",
            )
            .bind(org_id)
            .bind(type_id)
            .bind(role_id)
            .bind(t.old_status_id)
            .bind(t.new_status_id)
            .bind(t.assignee)
            .bind(t.author)
            .fetch_one(&mut *tx)
            .await?;
            created.push(row);
        }
        tx.commit().await?;
        Ok(created)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        workflow_id: i64,
        input: UpdateWorkflowRule,
    ) -> Result<WorkflowRow, DbError> {
        let row = sqlx::query_as::<_, WorkflowRow>(
            "UPDATE workflows
             SET assignee = COALESCE($3, assignee),
                 author = COALESCE($4, author)
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, type_id, role_id, old_status_id, new_status_id, assignee, author, created_at",
        )
        .bind(org_id)
        .bind(workflow_id)
        .bind(input.assignee)
        .bind(input.author)
        .fetch_optional(pool)
        .await?
        .ok_or(DbError::NotFound("Workflow"))?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, workflow_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM workflows WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(workflow_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("Workflow"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkflowApprovalGateRow {
    pub id: i64,
    pub org_id: i64,
    pub type_id: i64,
    pub from_status_id: i64,
    pub to_status_id: i64,
    pub reject_to_status_id: i64,
    pub name: String,
    pub enabled: bool,
    pub require_comment_on_approve: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WorkflowApprovalStepRow {
    pub id: i64,
    pub org_id: i64,
    pub gate_id: i64,
    pub step_order: i32,
    pub approver_type: String,
    pub role_id: Option<i64>,
    pub specific_user_id: Option<i64>,
    pub name: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalGateWithSteps {
    pub gate: WorkflowApprovalGateRow,
    pub steps: Vec<WorkflowApprovalStepRow>,
}

#[derive(Debug, Clone)]
pub struct CreateApprovalGate {
    pub type_id: i64,
    pub from_status_id: i64,
    pub to_status_id: i64,
    pub reject_to_status_id: i64,
    pub name: String,
    pub enabled: bool,
    pub require_comment_on_approve: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateApprovalGate {
    pub reject_to_status_id: Option<i64>,
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub require_comment_on_approve: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CreateApprovalStep {
    pub step_order: i32,
    pub approver_type: String,
    pub role_id: Option<i64>,
    pub specific_user_id: Option<i64>,
    pub name: Option<String>,
}

fn validate_steps(steps: &[CreateApprovalStep]) -> Result<(), DbError> {
    if steps.is_empty() {
        return Err(DbError::Validation(
            "Approval gate requires at least one approval step".into(),
        ));
    }
    let mut orders: Vec<i32> = steps.iter().map(|s| s.step_order).collect();
    orders.sort_unstable();
    for (idx, ord) in orders.iter().enumerate() {
        if *ord != (idx as i32) + 1 {
            return Err(DbError::Validation(
                "Approval steps must have sequential step_order starting at 1".into(),
            ));
        }
    }
    for s in steps {
        let kind = ApproverType::try_from(s.approver_type.as_str())
            .map_err(|e| DbError::Validation(e.to_string()))?;
        if kind == ApproverType::ProjectRole && s.role_id.is_none() {
            return Err(DbError::Validation(
                "role_id is required when approver_type is project_role".into(),
            ));
        }
        if kind == ApproverType::SpecificUser && s.specific_user_id.is_none() {
            return Err(DbError::Validation(
                "specific_user_id is required when approver_type is specific_user".into(),
            ));
        }
    }
    Ok(())
}

pub struct WorkflowApprovalGateRepo;

impl WorkflowApprovalGateRepo {
    pub async fn list(
        pool: &PgPool,
        org_id: i64,
        type_id: Option<i64>,
    ) -> Result<Vec<ApprovalGateWithSteps>, DbError> {
        let gates = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "SELECT id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                    name, enabled, require_comment_on_approve, created_at, updated_at
             FROM workflow_approval_gates
             WHERE org_id = $1 AND ($2::bigint IS NULL OR type_id = $2)
             ORDER BY id ASC",
        )
        .bind(org_id)
        .bind(type_id)
        .fetch_all(pool)
        .await?;

        let steps = sqlx::query_as::<_, WorkflowApprovalStepRow>(
            "SELECT id, org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name, created_at
             FROM workflow_approval_steps
             WHERE org_id = $1
             ORDER BY gate_id ASC, step_order ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;

        let mut step_map: HashMap<i64, Vec<WorkflowApprovalStepRow>> = HashMap::new();
        for s in steps {
            step_map.entry(s.gate_id).or_default().push(s);
        }

        Ok(gates
            .into_iter()
            .map(|gate| {
                let steps = step_map.remove(&gate.id).unwrap_or_default();
                ApprovalGateWithSteps { gate, steps }
            })
            .collect())
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        gate_id: i64,
    ) -> Result<Option<ApprovalGateWithSteps>, DbError> {
        let gate = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "SELECT id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                    name, enabled, require_comment_on_approve, created_at, updated_at
             FROM workflow_approval_gates WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(gate_id)
        .fetch_optional(pool)
        .await?;
        let Some(gate) = gate else {
            return Ok(None);
        };
        let steps = WorkflowApprovalStepRepo::list_for_gate(pool, org_id, gate_id).await?;
        Ok(Some(ApprovalGateWithSteps { gate, steps }))
    }

    pub async fn find_matching_gate_row<'e, E: sqlx::PgExecutor<'e>>(
        exec: E,
        org_id: i64,
        type_id: i64,
        from_status_id: i64,
        to_status_id: i64,
    ) -> Result<Option<WorkflowApprovalGateRow>, DbError> {
        let gate = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "SELECT id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                    name, enabled, require_comment_on_approve, created_at, updated_at
             FROM workflow_approval_gates
             WHERE org_id = $1 AND type_id = $2 AND from_status_id = $3 AND to_status_id = $4 AND enabled = TRUE",
        )
        .bind(org_id)
        .bind(type_id)
        .bind(from_status_id)
        .bind(to_status_id)
        .fetch_optional(exec)
        .await?;
        Ok(gate)
    }

    pub async fn find_matching_gate(
        pool: &PgPool,
        org_id: i64,
        type_id: i64,
        from_status_id: i64,
        to_status_id: i64,
    ) -> Result<Option<ApprovalGateWithSteps>, DbError> {
        let gate = Self::find_matching_gate_row(
            pool,
            org_id,
            type_id,
            from_status_id,
            to_status_id,
        )
        .await?;
        let Some(gate) = gate else {
            return Ok(None);
        };
        let steps = WorkflowApprovalStepRepo::list_for_gate(pool, org_id, gate.id).await?;
        Ok(Some(ApprovalGateWithSteps { gate, steps }))
    }

    pub async fn create_with_steps(
        pool: &PgPool,
        org_id: i64,
        input: CreateApprovalGate,
        steps: &[CreateApprovalStep],
    ) -> Result<ApprovalGateWithSteps, DbError> {
        if input.from_status_id == input.to_status_id {
            return Err(DbError::Validation(
                "from_status_id and to_status_id must be different".into(),
            ));
        }
        if input.reject_to_status_id == input.to_status_id {
            return Err(DbError::Validation(
                "reject_to_status_id cannot equal to_status_id".into(),
            ));
        }
        validate_steps(steps)?;

        let mut tx = pool.begin().await?;
        let gate = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "INSERT INTO workflow_approval_gates
                (org_id, type_id, from_status_id, to_status_id, reject_to_status_id, name, enabled, require_comment_on_approve)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             RETURNING id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                       name, enabled, require_comment_on_approve, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.type_id)
        .bind(input.from_status_id)
        .bind(input.to_status_id)
        .bind(input.reject_to_status_id)
        .bind(input.name.trim())
        .bind(input.enabled)
        .bind(input.require_comment_on_approve)
        .fetch_one(&mut *tx)
        .await?;

        let saved_steps =
            WorkflowApprovalStepRepo::replace_for_gate(&mut tx, org_id, gate.id, steps).await?;
        tx.commit().await?;

        Ok(ApprovalGateWithSteps {
            gate,
            steps: saved_steps,
        })
    }

    pub async fn update_with_steps(
        pool: &PgPool,
        org_id: i64,
        gate_id: i64,
        input: UpdateApprovalGate,
        steps: Option<&[CreateApprovalStep]>,
    ) -> Result<ApprovalGateWithSteps, DbError> {
        let existing = Self::get_by_id(pool, org_id, gate_id)
            .await?
            .ok_or(DbError::NotFound("WorkflowApprovalGate"))?;
        if let Some(s) = steps {
            validate_steps(s)?;
        }
        let reject_to = input
            .reject_to_status_id
            .unwrap_or(existing.gate.reject_to_status_id);
        if reject_to == existing.gate.to_status_id {
            return Err(DbError::Validation(
                "reject_to_status_id cannot equal to_status_id".into(),
            ));
        }

        let mut tx = pool.begin().await?;
        let gate = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "UPDATE workflow_approval_gates
             SET reject_to_status_id = $3,
                 name = $4,
                 enabled = $5,
                 require_comment_on_approve = $6,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                       name, enabled, require_comment_on_approve, created_at, updated_at",
        )
        .bind(org_id)
        .bind(gate_id)
        .bind(reject_to)
        .bind(input.name.unwrap_or(existing.gate.name).trim().to_string())
        .bind(input.enabled.unwrap_or(existing.gate.enabled))
        .bind(
            input
                .require_comment_on_approve
                .unwrap_or(existing.gate.require_comment_on_approve),
        )
        .fetch_one(&mut *tx)
        .await?;

        let saved_steps = if let Some(s) = steps {
            WorkflowApprovalStepRepo::replace_for_gate(&mut tx, org_id, gate_id, s).await?
        } else {
            existing.steps
        };
        tx.commit().await?;

        Ok(ApprovalGateWithSteps {
            gate,
            steps: saved_steps,
        })
    }

    pub async fn delete(pool: &PgPool, org_id: i64, gate_id: i64) -> Result<(), DbError> {
        let res = sqlx::query(
            "DELETE FROM workflow_approval_gates WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(gate_id)
        .execute(pool)
        .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("WorkflowApprovalGate"));
        }
        Ok(())
    }
}

pub struct WorkflowApprovalStepRepo;

impl WorkflowApprovalStepRepo {
    pub async fn list_for_gate(
        pool: &PgPool,
        org_id: i64,
        gate_id: i64,
    ) -> Result<Vec<WorkflowApprovalStepRow>, DbError> {
        let rows = sqlx::query_as::<_, WorkflowApprovalStepRow>(
            "SELECT id, org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name, created_at
             FROM workflow_approval_steps
             WHERE org_id = $1 AND gate_id = $2
             ORDER BY step_order ASC",
        )
        .bind(org_id)
        .bind(gate_id)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    pub async fn replace_for_gate(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        gate_id: i64,
        steps: &[CreateApprovalStep],
    ) -> Result<Vec<WorkflowApprovalStepRow>, DbError> {
        sqlx::query("DELETE FROM workflow_approval_steps WHERE org_id = $1 AND gate_id = $2")
            .bind(org_id)
            .bind(gate_id)
            .execute(&mut **tx)
            .await?;

        let mut inserted = Vec::with_capacity(steps.len());
        for s in steps {
            let row = sqlx::query_as::<_, WorkflowApprovalStepRow>(
                "INSERT INTO workflow_approval_steps (org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)
                 RETURNING id, org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name, created_at",
            )
            .bind(org_id)
            .bind(gate_id)
            .bind(s.step_order)
            .bind(&s.approver_type)
            .bind(s.role_id)
            .bind(s.specific_user_id)
            .bind(&s.name)
            .fetch_one(&mut **tx)
            .await?;
            inserted.push(row);
        }
        Ok(inserted)
    }
}
