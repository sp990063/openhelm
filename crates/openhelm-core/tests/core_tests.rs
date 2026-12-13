#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use openhelm_core::error::CoreError;
    use openhelm_core::ids::*;
    use openhelm_core::models::{
        validate_and_normalize_custom_data, validate_enabled_modules, validate_wp_dates_and_metrics,
        CustomFieldFormat, CustomFieldValidationSpec, EnabledModule, RelationDagGroup,
        RelationType,
    };
    use openhelm_core::rbac::{Permission, PermissionSet, RbacEvaluator};
    use openhelm_core::status_gate::*;
    use serde_json::json;

    #[test]
    fn core_error_http_status_mapping() {
        assert_eq!(CoreError::BadRequest("x".into()).http_status_code(), 400);
        assert_eq!(CoreError::InvalidCredentials.http_status_code(), 401);
        assert_eq!(CoreError::TotpRequired.http_status_code(), 401);
        assert_eq!(CoreError::TotpRequired.error_code(), "TOTP_REQUIRED");
        assert_eq!(CoreError::TotpRequired.to_error_response().totp_required, Some(true));
        assert_eq!(CoreError::Forbidden("x".into()).http_status_code(), 403);
        assert_eq!(
            CoreError::ApprovalGateLocked { request_id: 7 }.http_status_code(),
            403
        );
        assert_eq!(CoreError::NotFound { entity: "User" }.http_status_code(), 404);
        assert_eq!(CoreError::Conflict("dup".into()).http_status_code(), 409);
        assert_eq!(CoreError::ApprovalReasonRequired.http_status_code(), 422);
        assert_eq!(CoreError::ExternalProvider("down".into()).http_status_code(), 502);
        assert_eq!(CoreError::Internal("secret".into()).http_status_code(), 500);
        assert_eq!(
            CoreError::Internal("db password leaked".into())
                .to_error_response()
                .message,
            "Internal server error"
        );
    }

    #[test]
    fn rbac_evaluator_checks() {
        let non_admin = TenantActor {
            org_id: OrgId(1),
            user_id: UserId(2),
            is_admin: false,
        };
        let admin = TenantActor {
            org_id: OrgId(1),
            user_id: UserId(1),
            is_admin: true,
        };
        assert!(RbacEvaluator::require_admin(&non_admin).is_err());
        assert!(RbacEvaluator::require_admin(&admin).is_ok());

        let perms = PermissionSet::from_iter([Permission::ViewWorkPackages]);
        assert!(RbacEvaluator::require_project_permission(
            &non_admin,
            &perms,
            Permission::ViewWorkPackages
        )
        .is_ok());
        assert!(RbacEvaluator::require_project_permission(
            &non_admin,
            &perms,
            Permission::EditWorkPackages
        )
        .is_err());
        assert!(RbacEvaluator::require_project_permission(
            &admin,
            &perms,
            Permission::EditWorkPackages
        )
        .is_ok());
    }

    #[test]
    fn status_gate_state_machine_and_delegations() {
        let gate = WorkflowApprovalGate {
            id: ApprovalGateId(10),
            org_id: OrgId(1),
            type_id: TypeId(1),
            from_status_id: StatusId(2),
            to_status_id: StatusId(4),
            reject_to_status_id: StatusId(1),
            name: "Supervisor Sign-off".into(),
            enabled: true,
            require_comment_on_approve: false,
        };

        assert_eq!(
            validate_direct_status_transition(None, Some(&gate), StatusId(4)).unwrap(),
            TransitionAction::LockAndCreateRequest {
                gate_id: ApprovalGateId(10),
                target_status_id: StatusId(4),
            }
        );

        let mut req = ApprovalRequest {
            id: ApprovalRequestId(99),
            org_id: OrgId(1),
            work_package_id: WorkPackageId(1234),
            gate_id: ApprovalGateId(10),
            from_status_id: StatusId(2),
            target_status_id: StatusId(4),
            reject_to_status_id: StatusId(1),
            requested_by_id: UserId(5),
            current_step_order: 1,
            total_steps: 2,
            status: ApprovalRequestStatus::Pending,
        };

        assert!(matches!(
            validate_direct_status_transition(Some(&req), Some(&gate), StatusId(4)),
            Err(CoreError::ApprovalGateLocked { request_id: 99 })
        ));

        assert_eq!(
            resolve_supervisor_id(Some(UserId(20)), Some(UserId(10))),
            Some(UserId(20))
        );
        assert_eq!(resolve_supervisor_id(None, Some(UserId(10))), Some(UserId(10)));

        let now = Utc::now();
        let delegations = vec![
            ApprovalDelegation {
                id: DelegationId(1),
                org_id: OrgId(1),
                delegator_id: UserId(10),
                delegate_id: UserId(11),
                project_id: None,
                valid_from: now - Duration::hours(1),
                valid_until: now + Duration::hours(1),
                reason: Some("PTO".into()),
                active: true,
            },
            ApprovalDelegation {
                id: DelegationId(2),
                org_id: OrgId(1),
                delegator_id: UserId(10),
                delegate_id: UserId(12),
                project_id: None,
                valid_from: now - Duration::days(5),
                valid_until: now - Duration::days(1),
                reason: Some("Expired".into()),
                active: true,
            },
        ];

        assert!(is_authorized_approver(UserId(12), Some(UserId(10)), &[], &delegations, now).is_none());
        let auth = is_authorized_approver(UserId(11), Some(UserId(10)), &[], &delegations, now)
            .expect("active delegation should authorize delegate");

        // Reject without reason fails
        assert!(matches!(
            apply_decision(&req, &gate, ApprovalDecisionType::Reject, Some("   "), &auth, "Bob", Some("Alice"), "zh-HK"),
            Err(CoreError::ApprovalReasonRequired)
        ));

        // Delegated reject uses rejection wording (not "Approved by" / "批核")
        let rej_zh = apply_decision(&req, &gate, ApprovalDecisionType::Reject, Some("資料不足"), &auth, "Bob", Some("Alice"), "zh-HK").unwrap();
        assert!(matches!(
            rej_zh,
            ApprovalDecisionOutcome::RejectedToStatus { ref audit_note, .. }
                if audit_note.contains("由 Bob 代 Alice 退回") && !audit_note.contains("批核")
        ));
        let rej_en = apply_decision(&req, &gate, ApprovalDecisionType::Reject, Some("Needs rework"), &auth, "Bob", Some("Alice"), "en").unwrap();
        assert!(matches!(
            rej_en,
            ApprovalDecisionOutcome::RejectedToStatus { ref audit_note, .. }
                if audit_note.contains("Rejected by Bob on behalf of Alice") && !audit_note.contains("Approved by")
        ));

        // Step 1 approve advances to step 2 with zh-HK delegation note
        let step1 = apply_decision(&req, &gate, ApprovalDecisionType::Approve, None, &auth, "Bob", Some("Alice"), "zh-HK").unwrap();
        assert!(matches!(
            step1,
            ApprovalDecisionOutcome::AdvanceToStep { next_step_order: 2, ref audit_note } if audit_note.contains("由 Bob 代 Alice 批核")
        ));

        // Step 2 approve unlocks target status
        req.current_step_order = 2;
        let direct = ApproverAuthorization::Direct { approver_id: UserId(30) };
        let step2 = apply_decision(&req, &gate, ApprovalDecisionType::Approve, Some("LGTM"), &direct, "Carol", None, "en").unwrap();
        assert!(matches!(
            step2,
            ApprovalDecisionOutcome::UnlockedTargetStatus { target_status_id: StatusId(4), .. }
        ));

        // require_comment_on_approve = true rejects empty comment
        let mut strict_gate = gate.clone();
        strict_gate.require_comment_on_approve = true;
        assert!(matches!(
            apply_decision(&req, &strict_gate, ApprovalDecisionType::Approve, Some("   "), &direct, "Carol", None, "en"),
            Err(CoreError::Validation { .. })
        ));
        assert!(apply_decision(&req, &strict_gate, ApprovalDecisionType::Approve, Some("Approved"), &direct, "Carol", None, "en").is_ok());
    }

    #[test]
    fn delegation_decision_attribution_wording() {
        assert_eq!(
            format_delegation_decision_attribution("Bob", "Alice", ApprovalDecisionType::Approve, "en"),
            "Approved by Bob on behalf of Alice"
        );
        assert_eq!(
            format_delegation_decision_attribution("Bob", "Alice", ApprovalDecisionType::Approve, "zh-HK"),
            "由 Bob 代 Alice 批核"
        );
        assert_eq!(
            format_delegation_attribution("Bob", "Alice", "en"),
            "Approved by Bob on behalf of Alice"
        );
        assert_eq!(
            format_delegation_attribution("Bob", "Alice", "zh-HK"),
            "由 Bob 代 Alice 批核"
        );

        let rej_en = format_delegation_decision_attribution(
            "Bob",
            "Alice",
            ApprovalDecisionType::Reject,
            "en",
        );
        assert_eq!(rej_en, "Rejected by Bob on behalf of Alice");
        assert!(!rej_en.contains("Approved by"));

        for zh_locale in ["zh-HK", "zh", "ZH-HK"] {
            let rej_zh = format_delegation_decision_attribution(
                "Bob",
                "Alice",
                ApprovalDecisionType::Reject,
                zh_locale,
            );
            assert_eq!(rej_zh, "由 Bob 代 Alice 退回");
            assert!(!rej_zh.contains("批核"));
        }
    }

    #[test]
    fn enabled_modules_allowlist_and_oos_rejection() {
        let valid = vec![
            "work_package_tracking".to_string(),
            "gantt".to_string(),
            "boards".to_string(),
            "backlogs".to_string(),
            "calendar".to_string(),
            "team_planner".to_string(),
            "wiki".to_string(),
            "time_and_costs".to_string(),
            "gantt".to_string(),
        ];
        let normalized = validate_enabled_modules(&valid).unwrap();
        assert_eq!(normalized.len(), 8);
        assert_eq!(EnabledModule::try_from("wiki").unwrap(), EnabledModule::Wiki);

        for forbidden in [
            "meetings",
            "news",
            "forums",
            "documents",
            "budgets",
            "storages",
            "github",
            "gitlab",
            "bim",
            "repositories",
            "svn",
            "git",
        ] {
            assert!(
                matches!(
                    validate_enabled_modules(&[forbidden.to_string()]),
                    Err(CoreError::Validation { .. })
                ),
                "Expected module '{forbidden}' to be rejected"
            );
        }
    }

    #[test]
    fn relation_types_lag_and_custom_data_validation() {
        for r in [
            "blocks",
            "precedes",
            "follows",
            "relates",
            "duplicates",
            "includes",
            "requires",
            "partof",
        ] {
            let parsed = RelationType::try_from(r).unwrap();
            assert_eq!(parsed.as_str(), r);
            assert!(parsed.validate_lag(Some(2000)).is_ok());
            assert!(parsed.validate_lag(Some(-2000)).is_ok());
            assert!(parsed.validate_lag(Some(2001)).is_err());
            assert!(parsed.validate_lag(Some(-2001)).is_err());
        }
        assert_eq!(RelationType::Precedes.dag_group(), RelationDagGroup::Dependency);
        assert_eq!(RelationType::Partof.dag_group(), RelationDagGroup::Containment);
        assert_eq!(RelationType::Requires.dag_group(), RelationDagGroup::Requirement);
        assert_eq!(RelationType::Relates.dag_group(), RelationDagGroup::None);

        assert!(validate_wp_dates_and_metrics(
            Some(chrono::NaiveDate::from_ymd_opt(2026, 5, 10).unwrap()),
            Some(chrono::NaiveDate::from_ymd_opt(2026, 5, 1).unwrap()),
            None,
            0
        )
        .is_err());

        // PG17 DATE lower-bound enforcement (-4713-11-24 accepted, -4713-11-23 / -5000-01-01 rejected)
        assert!(validate_wp_dates_and_metrics(
            Some(chrono::NaiveDate::from_ymd_opt(-4713, 11, 24).unwrap()),
            None,
            None,
            0
        )
        .is_ok());
        assert!(matches!(
            validate_wp_dates_and_metrics(
                Some(chrono::NaiveDate::from_ymd_opt(-5000, 1, 1).unwrap()),
                None,
                None,
                0
            ),
            Err(CoreError::Validation { .. })
        ));
        assert!(matches!(
            validate_wp_dates_and_metrics(
                None,
                Some(chrono::NaiveDate::from_ymd_opt(-4713, 11, 23).unwrap()),
                None,
                0
            ),
            Err(CoreError::Validation { .. })
        ));

        let specs = vec![
            CustomFieldValidationSpec {
                field_key: "ticket_code".into(),
                name: "Ticket Code".into(),
                field_format: CustomFieldFormat::String,
                is_required: true,
                editable: true,
                multi_value: false,
                admin_only: false,
                default_value: None,
                settings: json!({ "min_length": 3, "max_length": 10, "regexp": "^[A-Z]+-[0-9]+$" }),
                options: vec![],
            },
            CustomFieldValidationSpec {
                field_key: "env".into(),
                name: "Environment".into(),
                field_format: CustomFieldFormat::List,
                is_required: false,
                editable: true,
                multi_value: false,
                admin_only: false,
                default_value: Some("staging".into()),
                settings: json!({}),
                options: vec!["dev".into(), "staging".into(), "prod".into()],
            },
            CustomFieldValidationSpec {
                field_key: "internal_flag".into(),
                name: "Internal Flag".into(),
                field_format: CustomFieldFormat::Bool,
                is_required: false,
                editable: true,
                multi_value: false,
                admin_only: true,
                default_value: None,
                settings: json!({}),
                options: vec![],
            },
        ];

        // Missing required field fails
        assert!(validate_and_normalize_custom_data(&specs, None, Some(&json!({})), true, false).is_err());
        // Invalid regexp fails
        assert!(validate_and_normalize_custom_data(
            &specs,
            None,
            Some(&json!({ "ticket_code": "bad" })),
            true,
            false
        )
        .is_err());
        // Non-admin setting admin_only fails
        assert!(validate_and_normalize_custom_data(
            &specs,
            None,
            Some(&json!({ "ticket_code": "OPS-42", "internal_flag": true })),
            true,
            false
        )
        .is_err());
        // Valid create populates default_value for env
        let ok = validate_and_normalize_custom_data(
            &specs,
            None,
            Some(&json!({ "ticket_code": "OPS-42" })),
            true,
            false,
        )
        .unwrap();
        assert_eq!(ok["ticket_code"], "OPS-42");
        assert_eq!(ok["env"], "staging");
    }
}
