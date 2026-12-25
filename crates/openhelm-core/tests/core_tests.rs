#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use openhelm_core::burndown::{
        build_chart_window, compute_burndown_series, BurndownStep, BurndownUnit, SprintWindowInput,
    };
    use openhelm_core::error::CoreError;
    use openhelm_core::ids::*;
    use openhelm_core::models::{
        compute_timer_hours, compute_unified_diff, derive_wiki_slug_from_title,
        extract_wp_macro_ids, normalize_wiki_slug, resolve_effective_hourly_rate,
        validate_and_normalize_custom_data, validate_and_normalize_grid,
        validate_board_mode_config, validate_cost_units, validate_enabled_modules,
        validate_rate, validate_sprint_dates, validate_sprint_transition, validate_story_points,
        validate_time_entry_hours, validate_wp_dates_and_metrics, validate_wp_sprint_bucket_xor,
        BoardMode, CustomFieldFormat, CustomFieldValidationSpec, EnabledModule, GridType,
        HourlyRateCandidate, RateScope, RelationDagGroup, RelationType, SprintLifecycleAction,
        SprintStatus,
    };
    use openhelm_core::rbac::{Permission, PermissionSet, RbacEvaluator};
    use openhelm_core::scheduling::{WorkingCalendar, WorkingDaysConfig};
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

    #[test]
    fn agile_board_modes_sprints_xor_and_burndown_series() {
        for (raw, expected) in [
            ("free", BoardMode::Free),
            ("basic", BoardMode::Free),
            ("status", BoardMode::Status),
            ("assignee", BoardMode::Assignee),
            ("version", BoardMode::Version),
            ("subproject", BoardMode::Subproject),
            ("parent_child", BoardMode::ParentChild),
            ("parent-child", BoardMode::ParentChild),
            ("custom_field", BoardMode::CustomField),
        ] {
            assert_eq!(BoardMode::try_from(raw).unwrap(), expected);
        }
        assert!(BoardMode::try_from("invalid_mode").is_err());

        assert!(validate_board_mode_config(BoardMode::CustomField, None, None).is_err());
        assert!(validate_board_mode_config(
            BoardMode::CustomField,
            Some(5),
            Some((CustomFieldFormat::List, true))
        )
        .is_err());
        assert!(validate_board_mode_config(
            BoardMode::CustomField,
            Some(5),
            Some((CustomFieldFormat::List, false))
        )
        .is_ok());

        // Sprint status & lifecycle validation
        assert_eq!(SprintStatus::try_from("in_planning").unwrap(), SprintStatus::Planned);
        assert!(validate_sprint_transition(
            SprintStatus::Planned,
            SprintLifecycleAction::Start,
            None,
            None
        )
        .is_err());
        let d1 = chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let d2 = chrono::NaiveDate::from_ymd_opt(2026, 6, 14).unwrap();
        assert!(validate_sprint_transition(
            SprintStatus::Planned,
            SprintLifecycleAction::Start,
            Some(d2),
            Some(d1)
        )
        .is_err());
        assert_eq!(
            validate_sprint_transition(
                SprintStatus::Planned,
                SprintLifecycleAction::Start,
                Some(d1),
                Some(d2)
            )
            .unwrap(),
            SprintStatus::Active
        );
        assert_eq!(
            validate_sprint_transition(
                SprintStatus::Active,
                SprintLifecycleAction::Complete,
                Some(d1),
                Some(d2)
            )
            .unwrap(),
            SprintStatus::Completed
        );
        assert!(validate_sprint_transition(
            SprintStatus::Planned,
            SprintLifecycleAction::Complete,
            Some(d1),
            Some(d2)
        )
        .is_err());

        // PG17 date lower bound
        assert!(validate_sprint_dates(
            chrono::NaiveDate::from_ymd_opt(-5000, 1, 1),
            Some(d2),
            false
        )
        .is_err());

        // XOR sprint vs backlog bucket & story points
        assert!(validate_wp_sprint_bucket_xor(Some(1), Some(2)).is_err());
        assert!(validate_wp_sprint_bucket_xor(Some(1), None).is_ok());
        assert!(validate_wp_sprint_bucket_xor(None, Some(2)).is_ok());
        assert!(validate_story_points(Some(-1)).is_err());
        assert!(validate_story_points(Some(0)).is_ok());

        // Burndown guideline flat across weekend & holiday + projection when active
        let cal = WorkingCalendar::new(
            &WorkingDaysConfig::default(),
            vec![chrono::NaiveDate::from_ymd_opt(2026, 6, 8).unwrap()], // Monday holiday
        )
        .unwrap();
        let start = chrono::NaiveDate::from_ymd_opt(2026, 6, 5).unwrap(); // Fri
        let finish = chrono::NaiveDate::from_ymd_opt(2026, 6, 12).unwrap(); // Fri
        let now = chrono::DateTime::parse_from_rfc3339("2026-06-09T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let win = build_chart_window(&SprintWindowInput {
            status: SprintStatus::Active,
            start_date: Some(start),
            finish_date: Some(finish),
            started_at: Some(
                chrono::DateTime::parse_from_rfc3339("2026-06-05T00:00:00Z")
                    .unwrap()
                    .with_timezone(&chrono::Utc),
            ),
            completed_at: None,
            now,
        });
        assert_eq!(win.step, BurndownStep::Hour);
        let rem_vals = vec![20.0; win.remaining_ticks.len()];
        let bd = compute_burndown_series(
            SprintStatus::Active,
            BurndownUnit::StoryPoints,
            &win,
            rem_vals,
            &cal,
        );
        assert_eq!(bd.initial_value, 20.0);
        assert!(!bd.projection.is_empty());
        assert!(!bd.non_working_intervals.is_empty());
        // Verify Sat 2026-06-06 .. Mon 2026-06-08 holiday is a flat plateau on guideline
        let sat_start = chrono::DateTime::parse_from_rfc3339("2026-06-06T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let mon_end = chrono::DateTime::parse_from_rfc3339("2026-06-09T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let sat_val = bd
            .guideline
            .iter()
            .find(|p| p.at == sat_start)
            .unwrap()
            .value;
        let mon_val = bd
            .guideline
            .iter()
            .find(|p| p.at == mon_end)
            .unwrap()
            .value;
        assert!((sat_val - mon_val).abs() < 1e-6);

        // Error response structured details for ApprovalGateMoveLocked
        let gate_err = CoreError::ApprovalGateMoveLocked {
            request_id: 42,
            gate_id: Some(7),
            gate_name: Some("Lead Signoff".into()),
            from_status_id: 1,
            to_status_id: 3,
        };
        assert_eq!(gate_err.http_status_code(), 403);
        let resp = gate_err.to_error_response();
        assert_eq!(resp.code, "APPROVAL_GATE_LOCKED");
        assert_eq!(resp.details.as_ref().unwrap()["gate_id"], 7);
        assert_eq!(resp.details.as_ref().unwrap()["to_status_id"], 3);
    }

    #[test]
    fn burndown_overdue_start_and_post_start_scope_added_guideline() {
        let cal = WorkingCalendar::new(&WorkingDaysConfig::default(), Vec::new()).unwrap();

        // 1. Overdue start: start_date..finish_date in July 2026, started_at in Dec 2026
        let overdue_start = chrono::NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        let overdue_finish = chrono::NaiveDate::from_ymd_opt(2026, 7, 14).unwrap();
        let overdue_started_at = chrono::DateTime::parse_from_rfc3339("2026-12-14T03:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let overdue_now = chrono::DateTime::parse_from_rfc3339("2026-12-14T04:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let overdue_win = build_chart_window(&SprintWindowInput {
            status: SprintStatus::Active,
            start_date: Some(overdue_start),
            finish_date: Some(overdue_finish),
            started_at: Some(overdue_started_at),
            completed_at: None,
            now: overdue_now,
        });
        assert_eq!(
            overdue_win.charted_from,
            chrono::DateTime::parse_from_rfc3339("2026-07-01T00:00:00Z")
                .unwrap()
                .with_timezone(&chrono::Utc)
        );
        assert_eq!(
            overdue_win.planned_finish,
            chrono::DateTime::parse_from_rfc3339("2026-07-14T23:59:59Z")
                .unwrap()
                .with_timezone(&chrono::Utc)
        );
        let overdue_bd = compute_burndown_series(
            SprintStatus::Active,
            BurndownUnit::StoryPoints,
            &overdue_win,
            vec![5.0; overdue_win.remaining_ticks.len()],
            &cal,
        );
        assert!(!overdue_bd.non_working_intervals.is_empty());
        assert!(overdue_bd.projection.is_empty());

        // 2. Post-started_at scope addition: remaining[0] == 0.0, scope added later -> non-zero sloped guideline
        let s_start = chrono::NaiveDate::from_ymd_opt(2026, 6, 8).unwrap();
        let s_finish = chrono::NaiveDate::from_ymd_opt(2026, 6, 12).unwrap();
        let s_win = build_chart_window(&SprintWindowInput {
            status: SprintStatus::Active,
            start_date: Some(s_start),
            finish_date: Some(s_finish),
            started_at: Some(
                chrono::DateTime::parse_from_rfc3339("2026-06-08T00:00:00Z")
                    .unwrap()
                    .with_timezone(&chrono::Utc),
            ),
            completed_at: None,
            now: chrono::DateTime::parse_from_rfc3339("2026-06-09T00:00:00Z")
                .unwrap()
                .with_timezone(&chrono::Utc),
        });
        let mut added_rem = vec![13.0; s_win.remaining_ticks.len()];
        added_rem[0] = 0.0;
        let added_bd = compute_burndown_series(
            SprintStatus::Active,
            BurndownUnit::StoryPoints,
            &s_win,
            added_rem,
            &cal,
        );
        assert_eq!(added_bd.initial_value, 13.0);
        assert_eq!(added_bd.guideline.first().unwrap().value, 13.0);
        assert_eq!(added_bd.guideline.last().unwrap().value, 0.0);
        assert!(added_bd.guideline.first().unwrap().value > added_bd.guideline.last().unwrap().value);

        // 3. Preloaded sprint with mid-sprint scope increase retains initial_value = remaining[0]
        let mut preloaded_rem = vec![10.0; s_win.remaining_ticks.len()];
        if preloaded_rem.len() > 2 {
            preloaded_rem[1] = 15.0;
            preloaded_rem[2] = 5.0;
        }
        let preloaded_bd = compute_burndown_series(
            SprintStatus::Active,
            BurndownUnit::StoryPoints,
            &s_win,
            preloaded_rem,
            &cal,
        );
        assert_eq!(preloaded_bd.initial_value, 10.0);

        // 4. Truly empty sprint stays 0.0
        let empty_bd = compute_burndown_series(
            SprintStatus::Active,
            BurndownUnit::StoryPoints,
            &s_win,
            vec![0.0; s_win.remaining_ticks.len()],
            &cal,
        );
        assert_eq!(empty_bd.initial_value, 0.0);
        assert_eq!(empty_bd.guideline.first().unwrap().value, 0.0);
    }

    #[test]
    fn m4_1_wiki_slug_macro_and_unified_diff() {
        assert_eq!(normalize_wiki_slug("  Getting Started! ").unwrap(), "getting-started");
        assert_eq!(normalize_wiki_slug("Architecture_v2").unwrap(), "architecture_v2");
        assert!(normalize_wiki_slug("   ").is_err());
        assert!(normalize_wiki_slug("a/b").is_err());
        assert!(normalize_wiki_slug("../secret").is_err());

        let md = "See #42 and (#108).\nIgnore `#999` and https://example.com/page#777.\n```rust\nlet x = \"#555\";\n```\nAlso #42 again and #7.";
        let ids = extract_wp_macro_ids(md);
        assert_eq!(ids, vec![7, 42, 108]);

        let diff = compute_unified_diff("line1\nline2\nline3\n", "line1\nline2-edited\nline3\nline4\n", 2);
        assert_eq!(diff.additions, 2);
        assert_eq!(diff.deletions, 1);
        assert!(!diff.hunks.is_empty());
        assert!(diff.unified_text.contains("-line2"));
        assert!(diff.unified_text.contains("+line2-edited"));
        assert!(diff.unified_text.contains("+line4"));
    }

    #[test]
    fn m4_1_time_costs_effective_rates_and_timer_validation() {
        let d_jan = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let d_mar = chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let d_jun = chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();

        let candidates = vec![
            HourlyRateCandidate { id: 1, user_id: None, project_id: None, valid_from: d_jan, rate: 50.0, currency: "USD".into() },
            HourlyRateCandidate { id: 2, user_id: None, project_id: Some(10), valid_from: d_jan, rate: 75.0, currency: "USD".into() },
            HourlyRateCandidate { id: 3, user_id: Some(7), project_id: None, valid_from: d_jan, rate: 100.0, currency: "USD".into() },
            HourlyRateCandidate { id: 4, user_id: Some(7), project_id: None, valid_from: d_jun, rate: 120.0, currency: "USD".into() },
            HourlyRateCandidate { id: 5, user_id: Some(7), project_id: Some(10), valid_from: d_mar, rate: 150.0, currency: "USD".into() },
        ];

        // Before March: user+global applies (100)
        let r1 = resolve_effective_hourly_rate(&candidates, 7, 10, chrono::NaiveDate::from_ymd_opt(2026, 2, 15).unwrap()).unwrap();
        assert_eq!(r1.rate, 100.0);
        assert_eq!(r1.scope, RateScope::UserDefault);

        // In April on proj 10: user+project applies (150) over user+global
        let r2 = resolve_effective_hourly_rate(&candidates, 7, 10, chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()).unwrap();
        assert_eq!(r2.rate, 150.0);
        assert_eq!(r2.scope, RateScope::UserProject);

        // In July on proj 20: user+global updated rate applies (120)
        let r3 = resolve_effective_hourly_rate(&candidates, 7, 20, chrono::NaiveDate::from_ymd_opt(2026, 7, 1).unwrap()).unwrap();
        assert_eq!(r3.rate, 120.0);
        assert_eq!(r3.scope, RateScope::UserDefault);

        // User 8 on proj 10: project default applies (75)
        let r4 = resolve_effective_hourly_rate(&candidates, 8, 10, d_mar).unwrap();
        assert_eq!(r4.rate, 75.0);
        assert_eq!(r4.scope, RateScope::ProjectDefault);

        // User 8 on proj 20: global applies (50)
        let r5 = resolve_effective_hourly_rate(&candidates, 8, 20, d_mar).unwrap();
        assert_eq!(r5.rate, 50.0);
        assert_eq!(r5.scope, RateScope::Global);

        // Timer calculation
        let t0 = chrono::DateTime::parse_from_rfc3339("2026-06-01T10:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let t1 = chrono::DateTime::parse_from_rfc3339("2026-06-01T11:30:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(compute_timer_hours(t0, t1).unwrap(), 1.5);
        assert_eq!(compute_timer_hours(t0, t0).unwrap(), 0.01);
        assert!(compute_timer_hours(t1, t0).is_err());

        assert!(validate_time_entry_hours(0.0, false).is_err());
        assert!(validate_time_entry_hours(0.0, true).is_ok());
        assert!(validate_cost_units(0.0).is_err());
        assert!(validate_rate(-1.0).is_err());
    }

    #[test]
    fn m4_1_dashboard_grid_validation_and_oos_rejection() {
        // Minimal M1.2 payload normalization
        let minimal = serde_json::json!([
            { "id": "pending_my_approval" },
            { "id": "my_work_packages" }
        ]);
        let norm = validate_and_normalize_grid(GridType::MyPage, None, None, &minimal).unwrap();
        assert_eq!(norm.widgets.len(), 2);
        assert_eq!(norm.widgets[0].identifier, "pending_my_approval");

        // Half-open CSS grid coordinates (end_column = column_count + 1)
        let full = serde_json::json!([
            {
                "id": "w1",
                "identifier": "time_costs_summary",
                "start_row": 1,
                "end_row": 3,
                "start_column": 1,
                "end_column": 5,
                "options": {}
            }
        ]);
        let ok_grid = validate_and_normalize_grid(GridType::ProjectOverview, Some(6), Some(4), &full).unwrap();
        assert_eq!(ok_grid.widgets[0].end_column, 5);

        // Reject OOS widgets
        for oos in ["meetings", "news", "forums", "documents", "budgets"] {
            let bad = serde_json::json!([{ "id": oos }]);
            assert!(
                matches!(
                    validate_and_normalize_grid(GridType::MyPage, None, None, &bad),
                    Err(CoreError::Validation { .. })
                ),
                "Expected OOS widget '{oos}' to be rejected"
            );
        }

        // Reject out-of-bounds end_column
        let oob = serde_json::json!([{
            "id": "w_oob",
            "identifier": "custom_text",
            "start_row": 1,
            "end_row": 2,
            "start_column": 1,
            "end_column": 6
        }]);
        assert!(validate_and_normalize_grid(GridType::MyPage, Some(6), Some(4), &oob).is_err());
    }

    #[test]
    fn m6_2_wiki_ascii_slug_and_cjk_deterministic_fallback() {
        assert!(normalize_wiki_slug("香港專案知識庫指南").is_err());
        assert_eq!(normalize_wiki_slug("香港 Guide 2").unwrap(), "guide-2");

        let s1 = derive_wiki_slug_from_title("香港專案知識庫指南").unwrap();
        let s2 = derive_wiki_slug_from_title("  香港專案知識庫指南  ").unwrap();
        let s3 = derive_wiki_slug_from_title("另一份文件").unwrap();
        assert_eq!(s1, s2);
        assert_ne!(s1, s3);
        assert!(s1.starts_with("wiki-"));
        assert!(s1.is_ascii());
        assert!(s1.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(derive_wiki_slug_from_title("Design / Architecture").unwrap(), "design-architecture");
        assert!(derive_wiki_slug_from_title("   ").is_err());
    }

    #[test]
    fn m6_2_dashboard_grid_overlap_rejected_and_adjacent_allowed() {
        let overlapping = serde_json::json!([
            {
                "id": "w1",
                "identifier": "my_work_packages",
                "start_row": 1,
                "end_row": 3,
                "start_column": 1,
                "end_column": 3
            },
            {
                "id": "w2",
                "identifier": "work_packages_overview",
                "start_row": 2,
                "end_row": 4,
                "start_column": 2,
                "end_column": 4
            }
        ]);
        assert!(matches!(
            validate_and_normalize_grid(GridType::ProjectOverview, Some(6), Some(4), &overlapping),
            Err(CoreError::Validation { .. })
        ));

        let adjacent = serde_json::json!([
            {
                "id": "w1",
                "identifier": "my_work_packages",
                "start_row": 1,
                "end_row": 3,
                "start_column": 1,
                "end_column": 3
            },
            {
                "id": "w2",
                "identifier": "work_packages_overview",
                "start_row": 1,
                "end_row": 3,
                "start_column": 3,
                "end_column": 5
            },
            {
                "id": "w3",
                "identifier": "custom_text",
                "start_row": 3,
                "end_row": 5,
                "start_column": 1,
                "end_column": 5
            }
        ]);
        assert!(
            validate_and_normalize_grid(GridType::ProjectOverview, Some(6), Some(4), &adjacent)
                .is_ok()
        );
    }

    #[test]
    fn m6_2_dashboard_grid_i64_overflow_rejected() {
        let overflow = serde_json::json!([
            {
                "id": "w_overflow",
                "identifier": "my_work_packages",
                "start_row": 1,
                "end_row": 4294967298_i64,
                "start_column": 1,
                "end_column": 3
            }
        ]);
        assert!(matches!(
            validate_and_normalize_grid(GridType::ProjectOverview, Some(6), Some(4), &overflow),
            Err(CoreError::Validation { .. })
        ));
    }
}
