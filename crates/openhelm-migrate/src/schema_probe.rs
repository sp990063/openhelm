use crate::report::SchemaDriftSummary;
use sqlx::{Postgres, Transaction};
use std::collections::{HashMap, HashSet};

pub const OOS_TABLE_ALLOWLIST: &[&str] = &[
    // Meetings
    "meetings",
    "recurring_meetings",
    "scheduled_meetings",
    "recurring_meeting_interim_responses",
    "recurring_meeting_historic_schedules",
    "meeting_sections",
    "meeting_agenda_items",
    "meeting_contents",
    "meeting_outcomes",
    "meeting_participants",
    "meeting_journals",
    "meeting_agenda_item_journals",
    "meeting_content_journals",
    "meeting_participant_journals",
    "meeting_section_journals",
    "meeting_outcome_journals",
    // News
    "news",
    "news_journals",
    "comments",
    // Forums
    "forums",
    "messages",
    "message_journals",
    "message_work_packages",
    // Documents
    "documents",
    "document_journals",
    // Budgets
    "budgets",
    "cost_objects",
    "budget_journals",
    "labor_budget_items",
    "material_budget_items",
    // External Storages
    "storages",
    "project_storages",
    "file_links",
    "last_project_folders",
    "storages_file_links_journals",
    // Repositories / SCM
    "repositories",
    "changesets",
    "changesets_work_packages",
    "changeset_journals",
    "changes",
    // BIM
    "ifc_models",
    "bcf_issues",
    "bcf_viewpoints",
    "bcf_comments",
    // GitHub / GitLab PR integration
    "github_pull_requests",
    "github_pull_requests_work_packages",
    "github_check_runs",
    "github_users",
    "deploy_targets",
    "deploy_status_checks",
    "gitlab_issues",
    "gitlab_issues_work_packages",
    "gitlab_merge_requests",
    "gitlab_merge_requests_work_packages",
    "gitlab_pipelines",
    "gitlab_users",
    // Jira import (explicitly out-of-scope)
    "jira_boards",
    "jira_sprints",
    "jira_imports",
    "jira_statuses",
    "jira_issues",
];

pub const DEFERRED_V2_V3_TABLES: &[&str] = &[];

#[derive(Debug, Clone)]
pub struct SchemaProfile {
    pub tables: HashSet<String>,
    pub columns: HashMap<String, HashSet<String>>,
    pub has_workflows_status_transitions: bool,
    pub status_has_category: bool,
    pub status_has_is_closed: bool,
    pub has_user_auth_provider_links: bool,
    pub users_has_identity_url: bool,
    pub users_has_ldap_auth_source_id: bool,
    pub has_ldap_auth_sources: bool,
    pub cf_has_settings_jsonb: bool,
    pub cf_has_direct_cols: bool,
    pub has_custom_actions: bool,
    pub has_automations: bool,
    // v3 Wiki & Time/Costs schema-drift flags
    pub has_wiki_contents: bool,
    pub has_wiki_content_versions: bool,
    pub has_wiki_page_journals: bool,
    pub has_wiki_content_journals: bool,
    pub wiki_pages_has_text: bool,
    pub time_entries_has_wp_id: bool,
    pub time_entries_has_entity: bool,
    pub cost_entries_has_wp_id: bool,
    pub cost_entries_has_entity: bool,
    pub time_entries_start_time_is_int: bool,
}

impl SchemaProfile {
    pub fn has_table(&self, name: &str) -> bool {
        self.tables.contains(name)
    }

    pub fn has_col(&self, table: &str, col: &str) -> bool {
        self.columns
            .get(table)
            .is_some_and(|cols| cols.contains(col))
    }

    pub fn drift_summary(&self) -> SchemaDriftSummary {
        let workflow_layout = if self.has_workflows_status_transitions {
            "2026_workflows_status_transitions".to_string()
        } else if self.has_table("workflows") {
            "classic_workflows".to_string()
        } else {
            "missing".to_string()
        };

        let status_layout = if self.status_has_category && self.status_has_is_closed {
            "dual_category_and_is_closed".to_string()
        } else if self.status_has_category {
            "2026_category_enum".to_string()
        } else if self.status_has_is_closed {
            "classic_is_closed".to_string()
        } else {
            "unknown".to_string()
        };

        let auth_link_layout = match (
            self.has_user_auth_provider_links,
            self.users_has_identity_url,
            self.has_ldap_auth_sources,
        ) {
            (true, true, true) => "hybrid_links_identity_url_and_ldap".to_string(),
            (true, false, _) => "user_auth_provider_links".to_string(),
            (false, true, _) => "legacy_identity_url".to_string(),
            _ => "minimal_local_only".to_string(),
        };

        let custom_field_layout = match (self.cf_has_settings_jsonb, self.cf_has_direct_cols) {
            (true, true) => "hybrid_settings_and_direct".to_string(),
            (true, false) => "2026_settings_jsonb".to_string(),
            (false, true) => "classic_direct_columns".to_string(),
            (false, false) => "minimal".to_string(),
        };

        let custom_action_layout = match (self.has_automations, self.has_custom_actions) {
            (true, _) => "2026_automations_deferred_m5".to_string(),
            (false, true) => "classic_custom_actions_deferred_m5".to_string(),
            (false, false) => "none".to_string(),
        };

        SchemaDriftSummary {
            workflow_layout,
            status_layout,
            auth_link_layout,
            custom_field_layout,
            custom_action_layout,
        }
    }
}

pub async fn probe_schema(tx: &mut Transaction<'_, Postgres>) -> anyhow::Result<SchemaProfile> {
    let table_rows: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text
         FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'",
    )
    .fetch_all(&mut **tx)
    .await?;

    let tables: HashSet<String> = table_rows.into_iter().collect();

    let col_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text
         FROM information_schema.columns
         WHERE table_schema = 'public'",
    )
    .fetch_all(&mut **tx)
    .await?;

    let mut columns: HashMap<String, HashSet<String>> = HashMap::new();
    for (t, c) in col_rows {
        columns.entry(t).or_default().insert(c);
    }

    let has_col = |t: &str, c: &str| columns.get(t).is_some_and(|s| s.contains(c));

    let start_time_type: Option<String> = sqlx::query_scalar(
        "SELECT data_type::text
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'time_entries' AND column_name = 'start_time'",
    )
    .fetch_optional(&mut **tx)
    .await?;
    let time_entries_start_time_is_int = start_time_type
        .as_deref()
        .is_some_and(|dt| matches!(dt, "integer" | "smallint" | "bigint"));

    Ok(SchemaProfile {
        has_workflows_status_transitions: tables.contains("workflows_status_transitions")
            && tables.contains("type_variants"),
        status_has_category: has_col("statuses", "category"),
        status_has_is_closed: has_col("statuses", "is_closed"),
        has_user_auth_provider_links: tables.contains("user_auth_provider_links"),
        users_has_identity_url: has_col("users", "identity_url"),
        users_has_ldap_auth_source_id: has_col("users", "ldap_auth_source_id"),
        has_ldap_auth_sources: tables.contains("ldap_auth_sources"),
        cf_has_settings_jsonb: has_col("custom_fields", "settings"),
        cf_has_direct_cols: has_col("custom_fields", "regexp")
            || has_col("custom_fields", "min_length"),
        has_custom_actions: tables.contains("custom_actions"),
        has_automations: tables.contains("automations"),
        has_wiki_contents: tables.contains("wiki_contents"),
        has_wiki_content_versions: tables.contains("wiki_content_versions"),
        has_wiki_page_journals: tables.contains("wiki_page_journals"),
        has_wiki_content_journals: tables.contains("wiki_content_journals"),
        wiki_pages_has_text: has_col("wiki_pages", "text"),
        time_entries_has_wp_id: has_col("time_entries", "work_package_id"),
        time_entries_has_entity: has_col("time_entries", "entity_type")
            && has_col("time_entries", "entity_id"),
        cost_entries_has_wp_id: has_col("cost_entries", "work_package_id"),
        cost_entries_has_entity: has_col("cost_entries", "entity_type")
            && has_col("cost_entries", "entity_id"),
        time_entries_start_time_is_int,
        tables,
        columns,
    })
}
