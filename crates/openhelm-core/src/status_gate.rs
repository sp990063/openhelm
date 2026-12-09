use crate::{
    ApprovalGateId, ApprovalRequestId, ApprovalStepId, CoreError, DelegationId, OrgId, RoleId,
    StatusId, TypeId, UserId, WorkPackageId,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApproverType {
    SubmitterSupervisor,
    AssigneeSupervisor,
    ProjectSupervisor,
    ProjectRole,
    SpecificUser,
}

impl ApproverType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SubmitterSupervisor => "submitter_supervisor",
            Self::AssigneeSupervisor => "assignee_supervisor",
            Self::ProjectSupervisor => "project_supervisor",
            Self::ProjectRole => "project_role",
            Self::SpecificUser => "specific_user",
        }
    }
}

impl TryFrom<&str> for ApproverType {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "submitter_supervisor" => Ok(Self::SubmitterSupervisor),
            "assignee_supervisor" => Ok(Self::AssigneeSupervisor),
            "project_supervisor" => Ok(Self::ProjectSupervisor),
            "project_role" => Ok(Self::ProjectRole),
            "specific_user" => Ok(Self::SpecificUser),
            _ => Err(CoreError::validation(format!(
                "Invalid approver_type: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecisionType {
    Approve,
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRequestStatus {
    Pending,
    Approved,
    Rejected,
    Cancelled,
}

impl ApprovalRequestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkflowApprovalGate {
    pub id: ApprovalGateId,
    pub org_id: OrgId,
    pub type_id: TypeId,
    pub from_status_id: StatusId,
    pub to_status_id: StatusId,
    pub reject_to_status_id: StatusId,
    pub name: String,
    pub enabled: bool,
    pub require_comment_on_approve: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkflowApprovalStep {
    pub id: ApprovalStepId,
    pub org_id: OrgId,
    pub gate_id: ApprovalGateId,
    pub step_order: i32,
    pub approver_type: ApproverType,
    pub role_id: Option<RoleId>,
    pub specific_user_id: Option<UserId>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApprovalDelegation {
    pub id: DelegationId,
    pub org_id: OrgId,
    pub delegator_id: UserId,
    pub delegate_id: UserId,
    pub project_id: Option<crate::ProjectId>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub reason: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApprovalRequest {
    pub id: ApprovalRequestId,
    pub org_id: OrgId,
    pub work_package_id: WorkPackageId,
    pub gate_id: ApprovalGateId,
    pub from_status_id: StatusId,
    pub target_status_id: StatusId,
    pub reject_to_status_id: StatusId,
    pub requested_by_id: UserId,
    pub current_step_order: i32,
    pub total_steps: i32,
    pub status: ApprovalRequestStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionAction {
    ProceedDirectly,
    LockAndCreateRequest {
        gate_id: ApprovalGateId,
        target_status_id: StatusId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApproverAuthorization {
    Direct {
        approver_id: UserId,
    },
    Delegated {
        delegate_id: UserId,
        delegator_id: UserId,
        delegation_id: DelegationId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalDecisionOutcome {
    AdvanceToStep {
        next_step_order: i32,
        audit_note: String,
    },
    UnlockedTargetStatus {
        target_status_id: StatusId,
        audit_note: String,
    },
    RejectedToStatus {
        reject_to_status_id: StatusId,
        audit_note: String,
    },
}

pub fn validate_direct_status_transition(
    active_request: Option<&ApprovalRequest>,
    matching_gate: Option<&WorkflowApprovalGate>,
    requested_to_status: StatusId,
) -> Result<TransitionAction, CoreError> {
    if let Some(req) = active_request {
        if req.status == ApprovalRequestStatus::Pending {
            return Err(CoreError::ApprovalGateLocked {
                request_id: req.id.get(),
            });
        }
    }

    if let Some(gate) = matching_gate {
        if gate.enabled && gate.to_status_id == requested_to_status {
            return Ok(TransitionAction::LockAndCreateRequest {
                gate_id: gate.id,
                target_status_id: requested_to_status,
            });
        }
    }

    Ok(TransitionAction::ProceedDirectly)
}

pub fn resolve_supervisor_id(
    project_override: Option<UserId>,
    org_supervisor: Option<UserId>,
) -> Option<UserId> {
    project_override.or(org_supervisor)
}

pub fn is_authorized_approver(
    actor_id: UserId,
    primary_approver_id: Option<UserId>,
    role_member_ids: &[UserId],
    active_delegations: &[ApprovalDelegation],
    now: DateTime<Utc>,
) -> Option<ApproverAuthorization> {
    if primary_approver_id == Some(actor_id) || role_member_ids.contains(&actor_id) {
        return Some(ApproverAuthorization::Direct {
            approver_id: actor_id,
        });
    }

    for delegation in active_delegations {
        if !delegation.active
            || delegation.delegate_id != actor_id
            || now < delegation.valid_from
            || now > delegation.valid_until
        {
            continue;
        }
        let delegator_matches = primary_approver_id == Some(delegation.delegator_id)
            || role_member_ids.contains(&delegation.delegator_id);
        if delegator_matches {
            return Some(ApproverAuthorization::Delegated {
                delegate_id: actor_id,
                delegator_id: delegation.delegator_id,
                delegation_id: delegation.id,
            });
        }
    }

    None
}

pub fn format_delegation_decision_attribution(
    delegate_name: &str,
    delegator_name: &str,
    decision: ApprovalDecisionType,
    locale: &str,
) -> String {
    let is_zh = locale.trim().to_ascii_lowercase().starts_with("zh");
    match (decision, is_zh) {
        (ApprovalDecisionType::Approve, true) => {
            format!("由 {delegate_name} 代 {delegator_name} 批核")
        }
        (ApprovalDecisionType::Approve, false) => {
            format!("Approved by {delegate_name} on behalf of {delegator_name}")
        }
        (ApprovalDecisionType::Reject, true) => {
            format!("由 {delegate_name} 代 {delegator_name} 退回")
        }
        (ApprovalDecisionType::Reject, false) => {
            format!("Rejected by {delegate_name} on behalf of {delegator_name}")
        }
    }
}

pub fn format_delegation_attribution(
    delegate_name: &str,
    delegator_name: &str,
    locale: &str,
) -> String {
    format_delegation_decision_attribution(
        delegate_name,
        delegator_name,
        ApprovalDecisionType::Approve,
        locale,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn apply_decision(
    request: &ApprovalRequest,
    gate: &WorkflowApprovalGate,
    decision: ApprovalDecisionType,
    reason: Option<&str>,
    authorization: &ApproverAuthorization,
    actor_display: &str,
    delegator_display: Option<&str>,
    locale: &str,
) -> Result<ApprovalDecisionOutcome, CoreError> {
    if request.status != ApprovalRequestStatus::Pending {
        return Err(CoreError::Conflict(
            "Approval request is already finalized".to_string(),
        ));
    }

    match decision {
        ApprovalDecisionType::Reject => {
            let trimmed = reason.map(str::trim).unwrap_or("");
            if trimmed.is_empty() {
                return Err(CoreError::ApprovalReasonRequired);
            }
            let reject_attribution = match authorization {
                ApproverAuthorization::Direct { .. } => actor_display.to_string(),
                ApproverAuthorization::Delegated { .. } => format_delegation_decision_attribution(
                    actor_display,
                    delegator_display.unwrap_or("Supervisor"),
                    ApprovalDecisionType::Reject,
                    locale,
                ),
            };
            let audit_note = format!(
                "Gate '{}' step {}/{} rejected ({reject_attribution}): {trimmed}",
                gate.name, request.current_step_order, request.total_steps
            );
            Ok(ApprovalDecisionOutcome::RejectedToStatus {
                reject_to_status_id: gate.reject_to_status_id,
                audit_note,
            })
        }
        ApprovalDecisionType::Approve => {
            let attribution = match authorization {
                ApproverAuthorization::Direct { .. } => actor_display.to_string(),
                ApproverAuthorization::Delegated { .. } => format_delegation_decision_attribution(
                    actor_display,
                    delegator_display.unwrap_or("Supervisor"),
                    ApprovalDecisionType::Approve,
                    locale,
                ),
            };
            let trimmed_reason = reason.map(str::trim).filter(|s| !s.is_empty());
            if gate.require_comment_on_approve && trimmed_reason.is_none() {
                return Err(CoreError::validation(
                    "Approval comment is required for this approval gate",
                ));
            }
            let reason_suffix = trimmed_reason
                .map(|s| format!(": {s}"))
                .unwrap_or_default();
            if request.current_step_order < request.total_steps {
                let next_step_order = request.current_step_order + 1;
                let audit_note = format!(
                    "Gate '{}' step {}/{} approved ({attribution}){reason_suffix}",
                    gate.name, request.current_step_order, request.total_steps
                );
                Ok(ApprovalDecisionOutcome::AdvanceToStep {
                    next_step_order,
                    audit_note,
                })
            } else {
                let audit_note = format!(
                    "Gate '{}' final step {}/{} approved ({attribution}); unlocked target status {}{reason_suffix}",
                    gate.name,
                    request.current_step_order,
                    request.total_steps,
                    gate.to_status_id
                );
                Ok(ApprovalDecisionOutcome::UnlockedTargetStatus {
                    target_status_id: gate.to_status_id,
                    audit_note,
                })
            }
        }
    }
}
