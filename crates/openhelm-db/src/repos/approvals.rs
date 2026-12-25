use crate::{
    ApprovalDelegationRepo, CreateNotification, DbError, JournalChangeInput, JournalRepo,
    NotificationRepo, NotificationRow, ProjectRbacRepo, ProjectSupervisorOverrideRepo,
    WorkflowApprovalGateRow, WorkflowApprovalStepRow, LOCK_NS_APPROVALS,
};
use chrono::{DateTime, Utc};
use openhelm_core::{
    apply_decision, is_authorized_approver, resolve_supervisor_id, ApprovalDecisionOutcome,
    ApprovalDecisionType, ApprovalDelegation, ApprovalGateId, ApprovalRequest, ApprovalRequestId,
    ApprovalRequestStatus, ApproverAuthorization, ApproverType, CoreError, DelegationId, OrgId,
    ProjectId, StatusId, TypeId, UserId, WorkPackageId, WorkflowApprovalGate,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ApprovalRequestRow {
    pub id: i64,
    pub org_id: i64,
    pub work_package_id: i64,
    pub gate_id: i64,
    pub from_status_id: i64,
    pub target_status_id: i64,
    pub reject_to_status_id: i64,
    pub requested_by_id: i64,
    pub current_step_order: i32,
    pub total_steps: i32,
    pub status: String,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ApprovalDecisionRow {
    pub id: i64,
    pub org_id: i64,
    pub request_id: i64,
    pub step_id: i64,
    pub step_order: i32,
    pub expected_approver_id: Option<i64>,
    pub actual_approver_id: Option<i64>,
    pub delegation_id: Option<i64>,
    pub delegation_note: Option<String>,
    pub decision: String,
    pub reason: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecisionDetail {
    pub decision: ApprovalDecisionRow,
    pub approver_type: String,
    pub step_name: Option<String>,
    pub role_id: Option<i64>,
    pub expected_approver_login: Option<String>,
    pub actual_approver_login: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequestDetail {
    pub request: ApprovalRequestRow,
    pub gate_name: String,
    pub require_comment_on_approve: bool,
    pub decisions: Vec<ApprovalDecisionDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApprovalItem {
    pub request: ApprovalRequestRow,
    pub work_package_subject: String,
    pub project_id: i64,
    pub project_identifier: String,
    pub project_name: String,
    pub gate_name: String,
    pub from_status_name: String,
    pub target_status_name: String,
    pub current_step_order: i32,
    pub approver_type: String,
    pub expected_approver_id: Option<i64>,
    pub delegated_for_user_id: Option<i64>,
    pub delegated_for_login: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ApprovalActionResult {
    pub request: ApprovalRequestDetail,
    pub new_wp_status_id: i64,
    pub journal_id: i64,
    pub notifications: Vec<NotificationRow>,
}

#[derive(Debug, Clone, FromRow)]
struct WpApprovalContextRow {
    id: i64,
    project_id: i64,
    type_id: i64,
    status_id: i64,
    author_id: i64,
    assigned_to_id: Option<i64>,
    responsible_id: Option<i64>,
    subject: String,
}

#[derive(Debug, Clone, FromRow)]
struct UserSummaryLookup {
    #[allow(dead_code)]
    id: i64,
    login: String,
    firstname: String,
    lastname: String,
    language: String,
    status: String,
}

impl UserSummaryLookup {
    fn display_name(&self) -> String {
        let full = format!("{} {}", self.firstname, self.lastname);
        let trimmed = full.trim();
        if trimmed.is_empty() {
            self.login.clone()
        } else {
            trimmed.to_string()
        }
    }
}

pub struct ApprovalEngineRepo;

impl ApprovalEngineRepo {
    pub async fn get_pending_request_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Option<ApprovalRequestRow>, DbError> {
        let row = sqlx::query_as::<_, ApprovalRequestRow>(
            "SELECT id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                    reject_to_status_id, requested_by_id, current_step_order, total_steps,
                    status, resolved_at, created_at, updated_at
             FROM work_package_approval_requests
             WHERE org_id = $1 AND work_package_id = $2 AND status = 'pending'
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut **tx)
        .await?;
        Ok(row)
    }

    pub async fn get_pending_for_wp_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        request_id: i64,
    ) -> Result<ApprovalRequestDetail, DbError> {
        let req = sqlx::query_as::<_, ApprovalRequestRow>(
            "SELECT id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                    reject_to_status_id, requested_by_id, current_step_order, total_steps,
                    status, resolved_at, created_at, updated_at
             FROM work_package_approval_requests
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(request_id)
        .fetch_one(&mut **tx)
        .await?;
        Self::hydrate_request_detail_conn(&mut *tx, org_id, req).await
    }

    pub async fn get_pending_for_wp_in_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Option<ApprovalRequestDetail>, DbError> {
        let req = sqlx::query_as::<_, ApprovalRequestRow>(
            "SELECT id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                    reject_to_status_id, requested_by_id, current_step_order, total_steps,
                    status, resolved_at, created_at, updated_at
             FROM work_package_approval_requests
             WHERE org_id = $1 AND work_package_id = $2 AND status = 'pending'",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut **tx)
        .await?;
        let Some(r) = req else {
            return Ok(None);
        };
        Ok(Some(
            Self::hydrate_request_detail_conn(&mut *tx, org_id, r).await?,
        ))
    }

    pub async fn get_pending_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Option<ApprovalRequestDetail>, DbError> {
        let req = sqlx::query_as::<_, ApprovalRequestRow>(
            "SELECT id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                    reject_to_status_id, requested_by_id, current_step_order, total_steps,
                    status, resolved_at, created_at, updated_at
             FROM work_package_approval_requests
             WHERE org_id = $1 AND work_package_id = $2 AND status = 'pending'",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(pool)
        .await?;

        let Some(r) = req else {
            return Ok(None);
        };
        let mut conn = pool.acquire().await?;
        Ok(Some(
            Self::hydrate_request_detail_conn(&mut conn, org_id, r).await?,
        ))
    }

    pub async fn list_for_wp(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
    ) -> Result<Vec<ApprovalRequestDetail>, DbError> {
        let reqs = sqlx::query_as::<_, ApprovalRequestRow>(
            "SELECT id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                    reject_to_status_id, requested_by_id, current_step_order, total_steps,
                    status, resolved_at, created_at, updated_at
             FROM work_package_approval_requests
             WHERE org_id = $1 AND work_package_id = $2
             ORDER BY id DESC",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_all(pool)
        .await?;

        let mut conn = pool.acquire().await?;
        let mut out = Vec::with_capacity(reqs.len());
        for r in reqs {
            out.push(Self::hydrate_request_detail_conn(&mut conn, org_id, r).await?);
        }
        Ok(out)
    }

    async fn hydrate_request_detail_conn(
        conn: &mut sqlx::PgConnection,
        org_id: i64,
        request: ApprovalRequestRow,
    ) -> Result<ApprovalRequestDetail, DbError> {
        let gate = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "SELECT id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                    name, enabled, require_comment_on_approve, created_at, updated_at
             FROM workflow_approval_gates WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(request.gate_id)
        .fetch_one(&mut *conn)
        .await?;

        let steps = sqlx::query_as::<_, WorkflowApprovalStepRow>(
            "SELECT id, org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name, created_at
             FROM workflow_approval_steps WHERE org_id = $1 AND gate_id = $2 ORDER BY step_order ASC",
        )
        .bind(org_id)
        .bind(request.gate_id)
        .fetch_all(&mut *conn)
        .await?;
        let step_map: HashMap<i64, WorkflowApprovalStepRow> =
            steps.into_iter().map(|s| (s.id, s)).collect();

        let decisions = sqlx::query_as::<_, ApprovalDecisionRow>(
            "SELECT id, org_id, request_id, step_id, step_order, expected_approver_id,
                    actual_approver_id, delegation_id, delegation_note, decision, reason,
                    decided_at, created_at
             FROM work_package_approval_decisions
             WHERE org_id = $1 AND request_id = $2
             ORDER BY step_order ASC",
        )
        .bind(org_id)
        .bind(request.id)
        .fetch_all(&mut *conn)
        .await?;

        let mut user_ids: Vec<i64> = Vec::new();
        for d in &decisions {
            if let Some(u) = d.expected_approver_id {
                user_ids.push(u);
            }
            if let Some(u) = d.actual_approver_id {
                user_ids.push(u);
            }
        }
        user_ids.sort_unstable();
        user_ids.dedup();
        let login_map: HashMap<i64, String> = if user_ids.is_empty() {
            HashMap::new()
        } else {
            let rows: Vec<(i64, String)> = sqlx::query_as(
                "SELECT id, login FROM users WHERE org_id = $1 AND id = ANY($2)",
            )
            .bind(org_id)
            .bind(&user_ids)
            .fetch_all(&mut *conn)
            .await?;
            rows.into_iter().collect()
        };

        let details = decisions
            .into_iter()
            .map(|d| {
                let st = step_map.get(&d.step_id);
                let expected_approver_login = d
                    .expected_approver_id
                    .and_then(|id| login_map.get(&id).cloned());
                let actual_approver_login = d
                    .actual_approver_id
                    .and_then(|id| login_map.get(&id).cloned());
                ApprovalDecisionDetail {
                    approver_type: st
                        .map(|s| s.approver_type.clone())
                        .unwrap_or_else(|| "specific_user".to_string()),
                    step_name: st.and_then(|s| s.name.clone()),
                    role_id: st.and_then(|s| s.role_id),
                    expected_approver_login,
                    actual_approver_login,
                    decision: d,
                }
            })
            .collect();

        Ok(ApprovalRequestDetail {
            request,
            gate_name: gate.name,
            require_comment_on_approve: gate.require_comment_on_approve,
            decisions: details,
        })
    }

    async fn resolve_step_approvers_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp: &WpApprovalContextRow,
        requested_by_id: i64,
        step: &WorkflowApprovalStepRow,
    ) -> Result<(Option<i64>, Vec<i64>), DbError> {
        let kind = ApproverType::try_from(step.approver_type.as_str())?;
        match kind {
            ApproverType::SubmitterSupervisor => {
                let proj_sup = ProjectSupervisorOverrideRepo::get_supervisor_for_user(
                    &mut **tx,
                    org_id,
                    wp.project_id,
                    requested_by_id,
                )
                .await?;
                let org_sup: Option<i64> = sqlx::query_scalar(
                    "SELECT supervisor_user_id FROM org_memberships WHERE org_id = $1 AND user_id = $2",
                )
                .bind(org_id)
                .bind(requested_by_id)
                .fetch_optional(&mut **tx)
                .await?
                .flatten();

                let resolved = resolve_supervisor_id(
                    proj_sup.map(UserId::new),
                    org_sup.map(UserId::new),
                )
                .map(|u| u.get())
                .ok_or(DbError::Core(CoreError::ApproverNotResolved {
                    step_order: step.step_order,
                }))?;
                Ok((Some(resolved), Vec::new()))
            }
            ApproverType::AssigneeSupervisor => {
                let assignee_id = wp.assigned_to_id.ok_or(DbError::Core(
                    CoreError::ApproverNotResolved {
                        step_order: step.step_order,
                    },
                ))?;
                let proj_sup = ProjectSupervisorOverrideRepo::get_supervisor_for_user(
                    &mut **tx,
                    org_id,
                    wp.project_id,
                    assignee_id,
                )
                .await?;
                let org_sup: Option<i64> = sqlx::query_scalar(
                    "SELECT supervisor_user_id FROM org_memberships WHERE org_id = $1 AND user_id = $2",
                )
                .bind(org_id)
                .bind(assignee_id)
                .fetch_optional(&mut **tx)
                .await?
                .flatten();

                let resolved = resolve_supervisor_id(
                    proj_sup.map(UserId::new),
                    org_sup.map(UserId::new),
                )
                .map(|u| u.get())
                .ok_or(DbError::Core(CoreError::ApproverNotResolved {
                    step_order: step.step_order,
                }))?;
                Ok((Some(resolved), Vec::new()))
            }
            ApproverType::ProjectSupervisor => {
                let req_override = ProjectSupervisorOverrideRepo::get_supervisor_for_user(
                    &mut **tx,
                    org_id,
                    wp.project_id,
                    requested_by_id,
                )
                .await?;
                let assignee_override = if let Some(aid) = wp.assigned_to_id {
                    ProjectSupervisorOverrideRepo::get_supervisor_for_user(
                        &mut **tx,
                        org_id,
                        wp.project_id,
                        aid,
                    )
                    .await?
                } else {
                    None
                };
                let org_sup: Option<i64> = sqlx::query_scalar(
                    "SELECT supervisor_user_id FROM org_memberships WHERE org_id = $1 AND user_id = $2",
                )
                .bind(org_id)
                .bind(requested_by_id)
                .fetch_optional(&mut **tx)
                .await?
                .flatten();

                let resolved = req_override
                    .or(assignee_override)
                    .or(wp.responsible_id)
                    .or(org_sup)
                    .ok_or(DbError::Core(CoreError::ApproverNotResolved {
                        step_order: step.step_order,
                    }))?;
                Ok((Some(resolved), Vec::new()))
            }
            ApproverType::ProjectRole => {
                let role_id = step.role_id.ok_or(DbError::Core(
                    CoreError::ApproverNotResolved {
                        step_order: step.step_order,
                    },
                ))?;
                let members = ProjectRbacRepo::list_role_member_user_ids(
                    &mut **tx,
                    org_id,
                    wp.project_id,
                    role_id,
                )
                .await?;
                if members.is_empty() {
                    return Err(DbError::Core(CoreError::ApproverNotResolved {
                        step_order: step.step_order,
                    }));
                }
                Ok((None, members))
            }
            ApproverType::SpecificUser => {
                let uid = step.specific_user_id.ok_or(DbError::Core(
                    CoreError::ApproverNotResolved {
                        step_order: step.step_order,
                    },
                ))?;
                let active: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM users WHERE org_id = $1 AND id = $2 AND status = 'active'",
                )
                .bind(org_id)
                .bind(uid)
                .fetch_optional(&mut **tx)
                .await?;
                if active.is_none() {
                    return Err(DbError::Core(CoreError::ApproverNotResolved {
                        step_order: step.step_order,
                    }));
                }
                Ok((Some(uid), Vec::new()))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn build_step_notifications(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp: &WpApprovalContextRow,
        actor_id: i64,
        journal_id: i64,
        request_id: i64,
        step_order: i32,
        expected_approver_id: Option<i64>,
        role_member_ids: &[i64],
    ) -> Result<Vec<CreateNotification>, DbError> {
        let now = Utc::now();
        let delegations =
            ApprovalDelegationRepo::find_active_for_project(&mut **tx, org_id, wp.project_id, now)
                .await?;

        let mut primary_set: HashSet<i64> = HashSet::new();
        if let Some(eid) = expected_approver_id {
            primary_set.insert(eid);
        }
        for &rm in role_member_ids {
            primary_set.insert(rm);
        }

        let mut recipients: HashSet<i64> = primary_set.clone();
        for d in &delegations {
            if primary_set.contains(&d.delegator_id) {
                recipients.insert(d.delegate_id);
            }
        }

        let payload = serde_json::json!({
            "work_package_id": wp.id,
            "subject": wp.subject,
            "project_id": wp.project_id,
            "approval_request_id": request_id,
            "step_order": step_order,
        });

        let mut notifs = Vec::with_capacity(recipients.len());
        for rid in recipients {
            notifs.push(CreateNotification {
                recipient_id: rid,
                actor_id: Some(actor_id),
                resource_type: "WorkPackage".to_string(),
                resource_id: wp.id,
                journal_id: Some(journal_id),
                reason: "approval_requested".to_string(),
                payload: payload.clone(),
            });
        }
        Ok(notifs)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn initiate_gate_in_tx(
        tx: &mut Transaction<'_, Postgres>,
        org_id: i64,
        wp_id: i64,
        actor_id: i64,
        gate: &WorkflowApprovalGateRow,
        extra_changes: &[JournalChangeInput],
    ) -> Result<(ApprovalRequestRow, i64, Vec<NotificationRow>), DbError> {
        let wp = sqlx::query_as::<_, WpApprovalContextRow>(
            "SELECT id, project_id, type_id, status_id, author_id, assigned_to_id, responsible_id, subject
             FROM work_packages WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        if let Some(pending) = Self::get_pending_request_tx(tx, org_id, wp_id).await? {
            return Err(DbError::Core(CoreError::ApprovalGateLocked {
                request_id: pending.id,
            }));
        }

        let steps = sqlx::query_as::<_, WorkflowApprovalStepRow>(
            "SELECT id, org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name, created_at
             FROM workflow_approval_steps WHERE org_id = $1 AND gate_id = $2 ORDER BY step_order ASC",
        )
        .bind(org_id)
        .bind(gate.id)
        .fetch_all(&mut **tx)
        .await?;
        if steps.is_empty() {
            return Err(DbError::Core(CoreError::ApproverNotResolved {
                step_order: 1,
            }));
        }

        let total_steps = steps.len() as i32;
        let req = sqlx::query_as::<_, ApprovalRequestRow>(
            "INSERT INTO work_package_approval_requests (
                org_id, work_package_id, gate_id, from_status_id, target_status_id,
                reject_to_status_id, requested_by_id, current_step_order, total_steps, status
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, 1, $8, 'pending')
             RETURNING id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                       reject_to_status_id, requested_by_id, current_step_order, total_steps,
                       status, resolved_at, created_at, updated_at",
        )
        .bind(org_id)
        .bind(wp_id)
        .bind(gate.id)
        .bind(gate.from_status_id)
        .bind(gate.to_status_id)
        .bind(gate.reject_to_status_id)
        .bind(actor_id)
        .bind(total_steps)
        .fetch_one(&mut **tx)
        .await?;

        let mut step1_expected: Option<i64> = None;
        let mut step1_role_members: Vec<i64> = Vec::new();

        for step in &steps {
            let (expected_id, role_members) = if step.step_order == 1 {
                let res = Self::resolve_step_approvers_tx(tx, org_id, &wp, actor_id, step).await?;
                step1_expected = res.0;
                step1_role_members = res.1.clone();
                res
            } else {
                // Best-effort pre-resolve for UI visibility; if dependent on runtime changes, fail only when step becomes active
                Self::resolve_step_approvers_tx(tx, org_id, &wp, actor_id, step)
                    .await
                    .unwrap_or((None, Vec::new()))
            };
            let _ = role_members;

            sqlx::query(
                "INSERT INTO work_package_approval_decisions (org_id, request_id, step_id, step_order, expected_approver_id, decision)
                 VALUES ($1, $2, $3, $4, $5, 'pending')",
            )
            .bind(org_id)
            .bind(req.id)
            .bind(step.id)
            .bind(step.step_order)
            .bind(expected_id)
            .execute(&mut **tx)
            .await?;
        }

        let note = format!(
            "Approval gate '{}' initiated for transition to status #{} ({} step(s)); status remains locked at #{}",
            gate.name, gate.to_status_id, total_steps, wp.status_id
        );
        let cause = serde_json::json!({
            "type": "approval_requested",
            "approval_request_id": req.id,
            "gate_id": gate.id,
            "target_status_id": gate.to_status_id,
        });
        let mut changes = extra_changes.to_vec();
        changes.push(JournalChangeInput {
            field_name: "approval_request_status".to_string(),
            old_value: None,
            new_value: Some(serde_json::json!("pending")),
        });

        let jwc = JournalRepo::append_wp_journal_tx(
            tx,
            org_id,
            wp_id,
            actor_id,
            Some(&note),
            false,
            cause,
            &changes,
        )
        .await?;

        let pending_notifs = Self::build_step_notifications(
            tx,
            org_id,
            &wp,
            actor_id,
            jwc.journal.id,
            req.id,
            1,
            step1_expected,
            &step1_role_members,
        )
        .await?;
        let saved_notifs = NotificationRepo::create_many_tx(tx, org_id, &pending_notifs).await?;

        Ok((req, jwc.journal.id, saved_notifs))
    }

    pub async fn request_approval(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        actor_id: i64,
        is_admin: bool,
        target_status_id: i64,
        user_role_ids: &[i64],
    ) -> Result<(ApprovalRequestDetail, i64, Vec<NotificationRow>), DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_APPROVALS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let wp = sqlx::query_as::<_, WpApprovalContextRow>(
            "SELECT id, project_id, type_id, status_id, author_id, assigned_to_id, responsible_id, subject
             FROM work_packages WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        if let Some(pending) = Self::get_pending_request_tx(&mut tx, org_id, wp_id).await? {
            return Err(DbError::Core(CoreError::ApprovalGateLocked {
                request_id: pending.id,
            }));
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
            .bind(wp.type_id)
            .bind(wp.status_id)
            .bind(target_status_id)
            .bind(user_role_ids)
            .bind(actor_id)
            .bind(wp.assigned_to_id)
            .bind(wp.author_id)
            .fetch_one(&mut *tx)
            .await?;
            if !allowed {
                return Err(DbError::Core(CoreError::InvalidWorkflowTransition {
                    from_status_id: wp.status_id,
                    to_status_id: target_status_id,
                }));
            }
        }

        let gate = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "SELECT id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                    name, enabled, require_comment_on_approve, created_at, updated_at
             FROM workflow_approval_gates
             WHERE org_id = $1 AND type_id = $2 AND from_status_id = $3 AND to_status_id = $4 AND enabled = TRUE",
        )
        .bind(org_id)
        .bind(wp.type_id)
        .bind(wp.status_id)
        .bind(target_status_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            DbError::Validation("No enabled approval gate matches this status transition".into())
        })?;

        let (req, journal_id, notifs) =
            Self::initiate_gate_in_tx(&mut tx, org_id, wp_id, actor_id, &gate, &[]).await?;
        let detail = Self::hydrate_request_detail_conn(&mut tx, org_id, req).await?;
        tx.commit().await?;
        Ok((detail, journal_id, notifs))
    }

    pub async fn decide(
        pool: &PgPool,
        org_id: i64,
        wp_id: i64,
        actor_id: i64,
        decision: ApprovalDecisionType,
        reason: Option<&str>,
        locale_override: Option<&str>,
    ) -> Result<ApprovalActionResult, DbError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1::int4, $2::int4)")
            .bind(LOCK_NS_APPROVALS)
            .bind((org_id & 0x7FFF_FFFF) as i32)
            .execute(&mut *tx)
            .await?;

        let wp = sqlx::query_as::<_, WpApprovalContextRow>(
            "SELECT id, project_id, type_id, status_id, author_id, assigned_to_id, responsible_id, subject
             FROM work_packages WHERE org_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound("WorkPackage"))?;

        let req_row = Self::get_pending_request_tx(&mut tx, org_id, wp_id)
            .await?
            .ok_or_else(|| {
                DbError::Conflict("Work package has no pending approval request".into())
            })?;

        let gate_row = sqlx::query_as::<_, WorkflowApprovalGateRow>(
            "SELECT id, org_id, type_id, from_status_id, to_status_id, reject_to_status_id,
                    name, enabled, require_comment_on_approve, created_at, updated_at
             FROM workflow_approval_gates WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(req_row.gate_id)
        .fetch_one(&mut *tx)
        .await?;

        let steps = sqlx::query_as::<_, WorkflowApprovalStepRow>(
            "SELECT id, org_id, gate_id, step_order, approver_type, role_id, specific_user_id, name, created_at
             FROM workflow_approval_steps WHERE org_id = $1 AND gate_id = $2 ORDER BY step_order ASC",
        )
        .bind(org_id)
        .bind(gate_row.id)
        .fetch_all(&mut *tx)
        .await?;

        let current_step = steps
            .iter()
            .find(|s| s.step_order == req_row.current_step_order)
            .ok_or_else(|| DbError::Internal("Missing current approval step".into()))?;

        let decision_row = sqlx::query_as::<_, ApprovalDecisionRow>(
            "SELECT id, org_id, request_id, step_id, step_order, expected_approver_id,
                    actual_approver_id, delegation_id, delegation_note, decision, reason,
                    decided_at, created_at
             FROM work_package_approval_decisions
             WHERE org_id = $1 AND request_id = $2 AND step_order = $3
             FOR UPDATE",
        )
        .bind(org_id)
        .bind(req_row.id)
        .bind(req_row.current_step_order)
        .fetch_one(&mut *tx)
        .await?;

        let (resolved_expected, role_members) = match ApproverType::try_from(current_step.approver_type.as_str())? {
            ApproverType::ProjectRole => {
                let role_id = current_step.role_id.unwrap_or_default();
                let members = ProjectRbacRepo::list_role_member_user_ids(
                    &mut *tx,
                    org_id,
                    wp.project_id,
                    role_id,
                )
                .await?;
                (None, members)
            }
            _ => (decision_row.expected_approver_id, Vec::new()),
        };

        let now = Utc::now();
        let active_delegation_rows =
            ApprovalDelegationRepo::find_active_for_project(&mut *tx, org_id, wp.project_id, now)
                .await?;
        let active_delegations: Vec<ApprovalDelegation> = active_delegation_rows
            .iter()
            .map(|d| ApprovalDelegation {
                id: DelegationId::new(d.id),
                org_id: OrgId::new(d.org_id),
                delegator_id: UserId::new(d.delegator_id),
                delegate_id: UserId::new(d.delegate_id),
                project_id: d.project_id.map(ProjectId::new),
                valid_from: d.valid_from,
                valid_until: d.valid_until,
                reason: d.reason.clone(),
                active: d.active,
            })
            .collect();

        let role_member_ids: Vec<UserId> = role_members.iter().copied().map(UserId::new).collect();
        let auth = is_authorized_approver(
            UserId::new(actor_id),
            resolved_expected.map(UserId::new),
            &role_member_ids,
            &active_delegations,
            now,
        )
        .ok_or_else(|| {
            DbError::Core(CoreError::Forbidden(
                "You are not an authorized approver or active delegate for this approval step"
                    .into(),
            ))
        })?;

        if req_row.current_step_order > 1 && decision == ApprovalDecisionType::Approve {
            let already_approved: bool = sqlx::query_scalar(
                "SELECT EXISTS(
                    SELECT 1 FROM work_package_approval_decisions
                    WHERE org_id = $1 AND request_id = $2
                      AND step_order < $3
                      AND actual_approver_id = $4
                      AND decision = 'approved'
                )",
            )
            .bind(org_id)
            .bind(req_row.id)
            .bind(req_row.current_step_order)
            .bind(actor_id)
            .fetch_one(&mut *tx)
            .await?;
            if already_approved {
                return Err(DbError::Core(CoreError::Forbidden(
                    "Same approver cannot approve multiple steps of the same approval request"
                        .into(),
                )));
            }
        }

        let actor_user = sqlx::query_as::<_, UserSummaryLookup>(
            "SELECT id, login, firstname, lastname, language, status
             FROM users WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;
        if actor_user.status != "active" {
            return Err(DbError::Core(CoreError::AccountNotActive {
                status: actor_user.status,
            }));
        }

        let locale = locale_override.unwrap_or(actor_user.language.as_str());
        let (delegation_id, delegator_display, delegation_note) = match &auth {
            ApproverAuthorization::Direct { .. } => (None, None, None),
            ApproverAuthorization::Delegated {
                delegator_id,
                delegation_id,
                ..
            } => {
                let del_user = sqlx::query_as::<_, UserSummaryLookup>(
                    "SELECT id, login, firstname, lastname, language, status
                     FROM users WHERE org_id = $1 AND id = $2",
                )
                .bind(org_id)
                .bind(delegator_id.get())
                .fetch_one(&mut *tx)
                .await?;
                let disp = del_user.display_name();
                let note = openhelm_core::format_delegation_decision_attribution(
                    &actor_user.display_name(),
                    &disp,
                    decision,
                    locale,
                );
                (Some(delegation_id.get()), Some(disp), Some(note))
            }
        };

        let core_req = ApprovalRequest {
            id: ApprovalRequestId::new(req_row.id),
            org_id: OrgId::new(req_row.org_id),
            work_package_id: WorkPackageId::new(req_row.work_package_id),
            gate_id: ApprovalGateId::new(req_row.gate_id),
            from_status_id: StatusId::new(req_row.from_status_id),
            target_status_id: StatusId::new(req_row.target_status_id),
            reject_to_status_id: StatusId::new(req_row.reject_to_status_id),
            requested_by_id: UserId::new(req_row.requested_by_id),
            current_step_order: req_row.current_step_order,
            total_steps: req_row.total_steps,
            status: ApprovalRequestStatus::Pending,
        };
        let core_gate = WorkflowApprovalGate {
            id: ApprovalGateId::new(gate_row.id),
            org_id: OrgId::new(gate_row.org_id),
            type_id: TypeId::new(gate_row.type_id),
            from_status_id: StatusId::new(gate_row.from_status_id),
            to_status_id: StatusId::new(gate_row.to_status_id),
            reject_to_status_id: StatusId::new(gate_row.reject_to_status_id),
            name: gate_row.name.clone(),
            enabled: gate_row.enabled,
            require_comment_on_approve: gate_row.require_comment_on_approve,
        };

        let outcome = apply_decision(
            &core_req,
            &core_gate,
            decision,
            reason,
            &auth,
            &actor_user.display_name(),
            delegator_display.as_deref(),
            locale,
        )?;

        let decision_str = match decision {
            ApprovalDecisionType::Approve => "approved",
            ApprovalDecisionType::Reject => "rejected",
        };
        let clean_reason = reason
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        sqlx::query(
            "UPDATE work_package_approval_decisions
             SET actual_approver_id = $3,
                 delegation_id = $4,
                 delegation_note = $5,
                 decision = $6,
                 reason = $7,
                 decided_at = NOW()
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(decision_row.id)
        .bind(actor_id)
        .bind(delegation_id)
        .bind(&delegation_note)
        .bind(decision_str)
        .bind(&clean_reason)
        .execute(&mut *tx)
        .await?;

        let (updated_req, new_wp_status_id, audit_note, changes, next_step_notif_targets) =
            match outcome {
                ApprovalDecisionOutcome::AdvanceToStep {
                    next_step_order,
                    audit_note,
                } => {
                    let next_step = steps
                        .iter()
                        .find(|s| s.step_order == next_step_order)
                        .ok_or_else(|| DbError::Internal("Missing next approval step".into()))?;
                    let (next_expected, next_role_members) = Self::resolve_step_approvers_tx(
                        &mut tx,
                        org_id,
                        &wp,
                        req_row.requested_by_id,
                        next_step,
                    )
                    .await?;

                    sqlx::query(
                        "UPDATE work_package_approval_decisions
                         SET expected_approver_id = $3
                         WHERE org_id = $1 AND request_id = $2 AND step_order = $4",
                    )
                    .bind(org_id)
                    .bind(req_row.id)
                    .bind(next_expected)
                    .bind(next_step_order)
                    .execute(&mut *tx)
                    .await?;

                    let updated_req = sqlx::query_as::<_, ApprovalRequestRow>(
                        "UPDATE work_package_approval_requests
                         SET current_step_order = $3, updated_at = NOW()
                         WHERE org_id = $1 AND id = $2
                         RETURNING id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                                   reject_to_status_id, requested_by_id, current_step_order, total_steps,
                                   status, resolved_at, created_at, updated_at",
                    )
                    .bind(org_id)
                    .bind(req_row.id)
                    .bind(next_step_order)
                    .fetch_one(&mut *tx)
                    .await?;

                    let ch = vec![JournalChangeInput {
                        field_name: "approval_step".to_string(),
                        old_value: Some(serde_json::json!(req_row.current_step_order)),
                        new_value: Some(serde_json::json!(next_step_order)),
                    }];
                    (
                        updated_req,
                        wp.status_id,
                        audit_note,
                        ch,
                        Some((next_step_order, next_expected, next_role_members)),
                    )
                }
                ApprovalDecisionOutcome::UnlockedTargetStatus {
                    target_status_id,
                    audit_note,
                } => {
                    if wp.type_id != gate_row.type_id {
                        return Err(DbError::Core(CoreError::ApprovalGateLocked {
                            request_id: req_row.id,
                        }));
                    }
                    let updated_req = sqlx::query_as::<_, ApprovalRequestRow>(
                        "UPDATE work_package_approval_requests
                         SET status = 'approved', resolved_at = NOW(), updated_at = NOW()
                         WHERE org_id = $1 AND id = $2
                         RETURNING id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                                   reject_to_status_id, requested_by_id, current_step_order, total_steps,
                                   status, resolved_at, created_at, updated_at",
                    )
                    .bind(org_id)
                    .bind(req_row.id)
                    .fetch_one(&mut *tx)
                    .await?;

                    sqlx::query(
                        "UPDATE work_packages
                         SET status_id = $3, lock_version = lock_version + 1, updated_at = NOW()
                         WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_id)
                    .bind(wp_id)
                    .bind(target_status_id.get())
                    .execute(&mut *tx)
                    .await?;

                    let ch = vec![
                        JournalChangeInput {
                            field_name: "status_id".to_string(),
                            old_value: Some(serde_json::json!(wp.status_id)),
                            new_value: Some(serde_json::json!(target_status_id.get())),
                        },
                        JournalChangeInput {
                            field_name: "approval_request_status".to_string(),
                            old_value: Some(serde_json::json!("pending")),
                            new_value: Some(serde_json::json!("approved")),
                        },
                    ];
                    (updated_req, target_status_id.get(), audit_note, ch, None)
                }
                ApprovalDecisionOutcome::RejectedToStatus {
                    reject_to_status_id,
                    audit_note,
                } => {
                    // Mark remaining pending steps as skipped
                    sqlx::query(
                        "UPDATE work_package_approval_decisions
                         SET decision = 'skipped'
                         WHERE org_id = $1 AND request_id = $2 AND step_order > $3 AND decision = 'pending'",
                    )
                    .bind(org_id)
                    .bind(req_row.id)
                    .bind(req_row.current_step_order)
                    .execute(&mut *tx)
                    .await?;

                    let updated_req = sqlx::query_as::<_, ApprovalRequestRow>(
                        "UPDATE work_package_approval_requests
                         SET status = 'rejected', resolved_at = NOW(), updated_at = NOW()
                         WHERE org_id = $1 AND id = $2
                         RETURNING id, org_id, work_package_id, gate_id, from_status_id, target_status_id,
                                   reject_to_status_id, requested_by_id, current_step_order, total_steps,
                                   status, resolved_at, created_at, updated_at",
                    )
                    .bind(org_id)
                    .bind(req_row.id)
                    .fetch_one(&mut *tx)
                    .await?;

                    sqlx::query(
                        "UPDATE work_packages
                         SET status_id = $3, lock_version = lock_version + 1, updated_at = NOW()
                         WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_id)
                    .bind(wp_id)
                    .bind(reject_to_status_id.get())
                    .execute(&mut *tx)
                    .await?;

                    let ch = vec![
                        JournalChangeInput {
                            field_name: "status_id".to_string(),
                            old_value: Some(serde_json::json!(wp.status_id)),
                            new_value: Some(serde_json::json!(reject_to_status_id.get())),
                        },
                        JournalChangeInput {
                            field_name: "approval_request_status".to_string(),
                            old_value: Some(serde_json::json!("pending")),
                            new_value: Some(serde_json::json!("rejected")),
                        },
                    ];
                    (updated_req, reject_to_status_id.get(), audit_note, ch, None)
                }
            };

        let mut cause = serde_json::json!({
            "type": match decision {
                ApprovalDecisionType::Approve => "approval_approved",
                ApprovalDecisionType::Reject => "approval_rejected",
            },
            "approval_request_id": updated_req.id,
            "step_order": req_row.current_step_order,
            "delegation_note": delegation_note,
        });
        if let Some(delegator_name) = delegator_display.as_deref() {
            if let Some(obj) = cause.as_object_mut() {
                obj.insert("delegated".to_string(), serde_json::json!(true));
                obj.insert("decision".to_string(), serde_json::json!(decision_str));
                obj.insert(
                    "actual_approver_name".to_string(),
                    serde_json::json!(actor_user.display_name()),
                );
                obj.insert("delegator_name".to_string(), serde_json::json!(delegator_name));
            }
        }

        let jwc = JournalRepo::append_wp_journal_tx(
            &mut tx,
            org_id,
            wp_id,
            actor_id,
            Some(&audit_note),
            false,
            cause,
            &changes,
        )
        .await?;

        let mut pending_notifs: Vec<CreateNotification> = Vec::new();
        if let Some((next_ord, next_exp, next_role_members)) = next_step_notif_targets {
            let step_notifs = Self::build_step_notifications(
                &mut tx,
                org_id,
                &wp,
                actor_id,
                jwc.journal.id,
                updated_req.id,
                next_ord,
                next_exp,
                &next_role_members,
            )
            .await?;
            pending_notifs.extend(step_notifs);
        }

        // Notify requester + author + assignee + watchers of the decision outcome
        let watcher_ids: Vec<i64> = sqlx::query_scalar(
            "SELECT user_id FROM watchers
             WHERE org_id = $1 AND watchable_type = 'WorkPackage' AND watchable_id = $2",
        )
        .bind(org_id)
        .bind(wp_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut outcome_recipients: HashSet<i64> = HashSet::new();
        outcome_recipients.insert(req_row.requested_by_id);
        outcome_recipients.insert(wp.author_id);
        if let Some(aid) = wp.assigned_to_id {
            outcome_recipients.insert(aid);
        }
        for wid in watcher_ids {
            outcome_recipients.insert(wid);
        }
        outcome_recipients.remove(&actor_id);

        let reason_tag = match updated_req.status.as_str() {
            "approved" => "approval_approved",
            "rejected" => "approval_rejected",
            _ => "approval_step_approved",
        };
        let payload = serde_json::json!({
            "work_package_id": wp.id,
            "subject": wp.subject,
            "project_id": wp.project_id,
            "approval_request_id": updated_req.id,
            "status": updated_req.status,
            "new_status_id": new_wp_status_id,
            "delegation_note": delegation_note,
            "reason": clean_reason,
        });
        for rid in outcome_recipients {
            pending_notifs.push(CreateNotification {
                recipient_id: rid,
                actor_id: Some(actor_id),
                resource_type: "WorkPackage".to_string(),
                resource_id: wp.id,
                journal_id: Some(jwc.journal.id),
                reason: reason_tag.to_string(),
                payload: payload.clone(),
            });
        }

        let saved_notifs = NotificationRepo::create_many_tx(&mut tx, org_id, &pending_notifs).await?;
        let detail = Self::hydrate_request_detail_conn(&mut tx, org_id, updated_req).await?;
        tx.commit().await?;

        Ok(ApprovalActionResult {
            request: detail,
            new_wp_status_id,
            journal_id: jwc.journal.id,
            notifications: saved_notifs,
        })
    }

    pub async fn list_pending_for_user(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
    ) -> Result<Vec<PendingApprovalItem>, DbError> {
        #[derive(Debug, FromRow)]
        struct RawPendingRow {
            id: i64,
            org_id: i64,
            work_package_id: i64,
            gate_id: i64,
            from_status_id: i64,
            target_status_id: i64,
            reject_to_status_id: i64,
            requested_by_id: i64,
            current_step_order: i32,
            total_steps: i32,
            status: String,
            resolved_at: Option<DateTime<Utc>>,
            created_at: DateTime<Utc>,
            updated_at: DateTime<Utc>,
            work_package_subject: String,
            project_id: i64,
            project_identifier: String,
            project_name: String,
            gate_name: String,
            from_status_name: String,
            target_status_name: String,
            approver_type: String,
            step_role_id: Option<i64>,
            expected_approver_id: Option<i64>,
        }

        let rows = sqlx::query_as::<_, RawPendingRow>(
            "SELECT r.id, r.org_id, r.work_package_id, r.gate_id, r.from_status_id, r.target_status_id,
                    r.reject_to_status_id, r.requested_by_id, r.current_step_order, r.total_steps,
                    r.status, r.resolved_at, r.created_at, r.updated_at,
                    wp.subject AS work_package_subject,
                    p.id AS project_id, p.identifier AS project_identifier, p.name AS project_name,
                    g.name AS gate_name,
                    s_from.name AS from_status_name,
                    s_to.name AS target_status_name,
                    st.approver_type, st.role_id AS step_role_id,
                    d.expected_approver_id
             FROM work_package_approval_requests r
             INNER JOIN work_packages wp ON wp.org_id = r.org_id AND wp.id = r.work_package_id
             INNER JOIN projects p ON p.org_id = wp.org_id AND p.id = wp.project_id
             INNER JOIN workflow_approval_gates g ON g.org_id = r.org_id AND g.id = r.gate_id
             INNER JOIN wp_statuses s_from ON s_from.org_id = r.org_id AND s_from.id = r.from_status_id
             INNER JOIN wp_statuses s_to ON s_to.org_id = r.org_id AND s_to.id = r.target_status_id
             INNER JOIN work_package_approval_decisions d
                 ON d.org_id = r.org_id AND d.request_id = r.id AND d.step_order = r.current_step_order AND d.decision = 'pending'
             INNER JOIN workflow_approval_steps st ON st.org_id = d.org_id AND st.id = d.step_id
             WHERE r.org_id = $1 AND r.status = 'pending'
             ORDER BY r.created_at ASC, r.id ASC",
        )
        .bind(org_id)
        .fetch_all(pool)
        .await?;

        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let now = Utc::now();
        let active_delegations = sqlx::query_as::<_, crate::ApprovalDelegationRow>(
            "SELECT id, org_id, delegator_id, delegate_id, project_id,
                    valid_from, valid_until, reason, active, created_by, created_at, updated_at
             FROM approval_delegations
             WHERE org_id = $1 AND delegate_id = $2 AND active = TRUE AND valid_from <= $3 AND valid_until >= $3",
        )
        .bind(org_id)
        .bind(user_id)
        .bind(now)
        .fetch_all(pool)
        .await?;

        let delegator_ids: Vec<i64> = active_delegations.iter().map(|d| d.delegator_id).collect();
        let delegator_logins: HashMap<i64, String> = if delegator_ids.is_empty() {
            HashMap::new()
        } else {
            let ls: Vec<(i64, String)> = sqlx::query_as(
                "SELECT id, login FROM users WHERE org_id = $1 AND id = ANY($2)",
            )
            .bind(org_id)
            .bind(&delegator_ids)
            .fetch_all(pool)
            .await?;
            ls.into_iter().collect()
        };

        let mut items = Vec::new();
        for row in rows {
            let role_members = if row.approver_type == "project_role" {
                if let Some(rid) = row.step_role_id {
                    ProjectRbacRepo::list_role_member_user_ids(pool, org_id, row.project_id, rid)
                        .await?
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };

            let direct = row.expected_approver_id == Some(user_id) || role_members.contains(&user_id);
            let mut delegated_for: Option<(i64, Option<String>)> = None;
            if !direct {
                for del in &active_delegations {
                    if del.project_id.is_some() && del.project_id != Some(row.project_id) {
                        continue;
                    }
                    if row.expected_approver_id == Some(del.delegator_id)
                        || role_members.contains(&del.delegator_id)
                    {
                        delegated_for = Some((
                            del.delegator_id,
                            delegator_logins.get(&del.delegator_id).cloned(),
                        ));
                        break;
                    }
                }
            }

            if direct || delegated_for.is_some() {
                items.push(PendingApprovalItem {
                    request: ApprovalRequestRow {
                        id: row.id,
                        org_id: row.org_id,
                        work_package_id: row.work_package_id,
                        gate_id: row.gate_id,
                        from_status_id: row.from_status_id,
                        target_status_id: row.target_status_id,
                        reject_to_status_id: row.reject_to_status_id,
                        requested_by_id: row.requested_by_id,
                        current_step_order: row.current_step_order,
                        total_steps: row.total_steps,
                        status: row.status,
                        resolved_at: row.resolved_at,
                        created_at: row.created_at,
                        updated_at: row.updated_at,
                    },
                    work_package_subject: row.work_package_subject,
                    project_id: row.project_id,
                    project_identifier: row.project_identifier,
                    project_name: row.project_name,
                    gate_name: row.gate_name,
                    from_status_name: row.from_status_name,
                    target_status_name: row.target_status_name,
                    current_step_order: row.current_step_order,
                    approver_type: row.approver_type,
                    expected_approver_id: row.expected_approver_id,
                    delegated_for_user_id: delegated_for.as_ref().map(|x| x.0),
                    delegated_for_login: delegated_for.and_then(|x| x.1),
                });
            }
        }

        Ok(items)
    }
}
