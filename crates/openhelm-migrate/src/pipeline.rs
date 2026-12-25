use crate::dry_run::run_dry_run_probe;
use crate::files::{
    resolve_source_attachment_path, stream_copy_and_verify_attachment, validate_source_files_dir,
    SourceAttachmentSpec,
};
use crate::report::{MigrateConfig, MigrationReport, MissingAttachment, TableCountEntry};
use crate::schema_probe::SchemaProfile;
use crate::transforms::{
    aggregate_custom_values, build_ltree_paths, classify_legacy_module, compute_wp_journal_diffs,
    convert_legacy_query, convert_legacy_start_time_minutes, derive_field_key,
    extract_board_column_match_value, html_or_textile_to_markdown, map_field_format,
    map_legacy_board_mode, map_legacy_dashboard_widget_identifier, map_legacy_permission,
    map_project_status_code, map_role_type, map_user_status, normalize_currency,
    normalize_dashboard_widget_options, normalize_journal_validity_periods,
    normalize_legacy_relation, normalize_wiki_slug_or_fallback, parse_legacy_working_days,
    parse_serialized_options, sanitize_attachment_filename, CustomFieldMeta, ModuleDisposition,
    QueryIdMaps, WpJournalSnapshot,
};
use anyhow::{bail, Context};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{json, Map, Value};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

const BATCH_SIZE: usize = 2000;

async fn alloc_ids(
    tx: &mut Transaction<'_, Postgres>,
    table: &str,
    count: usize,
) -> anyhow::Result<Vec<i64>> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT nextval(pg_get_serial_sequence($1, 'id'))::bigint
         FROM generate_series(1, $2)",
    )
    .bind(table)
    .bind(count as i64)
    .fetch_all(&mut **tx)
    .await?;
    Ok(ids)
}

pub async fn run_live_migration(cfg: &MigrateConfig) -> anyhow::Result<MigrationReport> {
    validate_source_files_dir(&cfg.source_files)?;
    let source_pool = PgPool::connect(&cfg.source_pg)
        .await
        .context("connecting to source legacy PostgreSQL")?;
    let target_pool = PgPool::connect(&cfg.target_pg)
        .await
        .context("connecting to target OpenHelm PostgreSQL")?;

    let (profile, mut report) =
        run_dry_run_probe(&source_pool, Some(&target_pool), cfg, true).await?;

    openhelm_db::run_migrations(&target_pool)
        .await
        .context("running OpenHelm target schema migrations")?;

    // Read source snapshots under a read-only transaction
    let mut src_tx = source_pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *src_tx)
        .await?;

    let src_data = load_source_snapshot(&mut src_tx, &profile).await?;
    src_tx.commit().await?;

    // Execute live target transaction
    let mut tx = target_pool.begin().await?;
    let mut created_files: Vec<PathBuf> = Vec::new();

    let result = execute_target_ingestion(
        &mut tx,
        cfg,
        &profile,
        &src_data,
        &mut report,
        &mut created_files,
    )
    .await;

    match result {
        Ok(()) => {
            tx.commit().await?;
            report.mode = "live".to_string();
            report.status = "live_ok".to_string();
            report.finished_at = Utc::now();
            Ok(report)
        }
        Err(err) => {
            let _ = tx.rollback().await;
            for f in created_files {
                let _ = tokio::fs::remove_file(&f).await;
                let mut cur = f.parent();
                while let Some(dir) = cur {
                    if dir == cfg.target_files {
                        break;
                    }
                    if tokio::fs::remove_dir(dir).await.is_err() {
                        break;
                    }
                    cur = dir.parent();
                }
            }
            Err(err)
        }
    }
}

#[derive(Debug, FromRow)]
struct LegacyUserRow {
    id: i64,
    login: String,
    firstname: String,
    lastname: String,
    mail: String,
    admin: bool,
    status: i32,
    language: String,
    user_type: String,
    identity_url: Option<String>,
    ldap_auth_source_id: Option<i64>,
    last_login_on: Option<DateTime<Utc>>,
    failed_login_count: i32,
    last_failed_login_on: Option<DateTime<Utc>>,
    first_login: bool,
    force_password_change: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyAuthProviderRow {
    id: i64,
    provider_type: String,
    slug: String,
    display_name: String,
    available: bool,
    limit_self_registration: bool,
    options: Value,
    creator_id: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyLdapRow {
    id: i64,
    name: String,
    host: String,
    port: i32,
    account: Option<String>,
    account_password: Option<String>,
    base_dn: Option<String>,
    attr_login: Option<String>,
    attr_firstname: Option<String>,
    attr_lastname: Option<String>,
    attr_mail: Option<String>,
    onthefly_register: bool,
    tls_mode: i32,
    verify_peer: bool,
    tls_certificate_string: Option<String>,
    filter_string: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyProjectRow {
    id: i64,
    name: String,
    description: Option<String>,
    public: bool,
    parent_id: Option<i64>,
    identifier: String,
    active: bool,
    status_code: Option<i32>,
    status_explanation: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyMemberRow {
    id: i64,
    user_id: i64,
    project_id: Option<i64>,
    entity_type: Option<String>,
    entity_id: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyTypeRow {
    id: i64,
    name: String,
    color: String,
    position: i32,
    is_default: bool,
    is_milestone: bool,
    is_in_roadmap: bool,
    is_standard: bool,
    description: Option<String>,
    attribute_groups: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyStatusRow {
    id: i64,
    name: String,
    color: String,
    position: i32,
    is_default: bool,
    is_closed: bool,
    is_readonly: bool,
    excluded_from_totals: bool,
    default_done_ratio: i32,
    category: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyPriorityRow {
    id: i64,
    name: String,
    color: String,
    position: i32,
    is_default: bool,
    active: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyCustomFieldRow {
    id: i64,
    raw_type: String,
    name: String,
    field_format: String,
    is_required: bool,
    is_for_all: bool,
    is_filter: bool,
    searchable: bool,
    editable: bool,
    multi_value: bool,
    admin_only: bool,
    default_value: Option<String>,
    position: i32,
    settings_json: Option<Value>,
    regexp: Option<String>,
    min_length: Option<i32>,
    max_length: Option<i32>,
    content_right_to_left: bool,
    allow_non_open_versions: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyWpRow {
    id: i64,
    type_id: i64,
    project_id: i64,
    subject: String,
    description: Option<String>,
    start_date: Option<NaiveDate>,
    due_date: Option<NaiveDate>,
    duration: Option<i32>,
    category_id: Option<i64>,
    status_id: i64,
    assigned_to_id: Option<i64>,
    priority_id: Option<i64>,
    version_id: Option<i64>,
    author_id: i64,
    lock_version: i32,
    done_ratio: i32,
    derived_done_ratio: Option<i32>,
    estimated_hours: Option<f64>,
    derived_estimated_hours: Option<f64>,
    remaining_hours: Option<f64>,
    parent_id: Option<i64>,
    responsible_id: Option<i64>,
    schedule_manually: bool,
    ignore_non_working_days: bool,
    story_points: Option<i32>,
    sprint_id: Option<i64>,
    position: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyJournalRow {
    id: i64,
    journable_id: i64,
    user_id: i64,
    notes: Option<String>,
    restricted: bool,
    version: i32,
    cause: Value,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    wp_type_id: Option<i64>,
    wp_status_id: Option<i64>,
    wp_priority_id: Option<i64>,
    wp_category_id: Option<i64>,
    wp_version_id: Option<i64>,
    wp_assigned_to_id: Option<i64>,
    wp_responsible_id: Option<i64>,
    wp_parent_id: Option<i64>,
    wp_subject: Option<String>,
    wp_description: Option<String>,
    wp_start_date: Option<NaiveDate>,
    wp_due_date: Option<NaiveDate>,
    wp_duration: Option<i32>,
    wp_done_ratio: Option<i32>,
    wp_estimated_hours: Option<f64>,
    wp_story_points: Option<i32>,
    wp_sprint_id: Option<i64>,
}

#[derive(Debug, FromRow)]
struct LegacyAttachmentRow {
    id: i64,
    container_type: String,
    container_id: i64,
    filename: String,
    disk_filename: String,
    filesize: i64,
    content_type: String,
    downloads: i32,
    author_id: i64,
    description: Option<String>,
    file_col: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyQueryRow {
    id: i64,
    project_id: Option<i64>,
    name: String,
    filters: Option<String>,
    user_id: i64,
    public: bool,
    hidden: bool,
    column_names: Option<String>,
    sort_criteria: Option<String>,
    group_by: Option<String>,
    display_sums: bool,
    timeline_visible: bool,
    show_hierarchies: bool,
    include_subprojects: bool,
    starred: bool,
    timeline_zoom_level: i32,
    view_options: Option<Value>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyNonWorkingDayRow {
    name: String,
    date: NaiveDate,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacySprintRow {
    id: i64,
    project_id: i64,
    name: String,
    goal: Option<String>,
    status: Option<String>,
    start_date: Option<NaiveDate>,
    finish_date: Option<NaiveDate>,
    sharing: String,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyVersionSettingRow {
    project_id: i64,
    version_id: i64,
}

#[derive(Debug, FromRow)]
struct LegacyGridRow {
    id: i64,
    project_id: Option<i64>,
    name: Option<String>,
    options: Option<String>,
    linked_type: Option<String>,
    linked_id: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyGridWidgetRow {
    grid_id: i64,
    start_column: i32,
    options: Option<String>,
}

#[derive(Debug, FromRow)]
struct LegacyOrderedWpRow {
    query_id: i64,
    work_package_id: i64,
    position: i32,
}

#[derive(Debug, FromRow)]
struct LegacyRoleRow {
    id: i64,
    name: String,
    role_type: Option<String>,
    builtin: i32,
    position: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyCategoryRow {
    id: i64,
    project_id: i64,
    name: String,
    assigned_to_id: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyVersionRow {
    id: i64,
    project_id: i64,
    name: String,
    description: Option<String>,
    start_date: Option<NaiveDate>,
    effective_date: Option<NaiveDate>,
    status: String,
    sharing: String,
    wiki_page_title: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyRelationRow {
    from_id: i64,
    to_id: i64,
    relation_type: String,
    lag: Option<i32>,
    description: Option<String>,
    created_at: DateTime<Utc>,
}

// v3 Legacy structs
#[derive(Debug, FromRow)]
struct LegacyWikiRow {
    id: i64,
    project_id: i64,
    start_page: String,
    status: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyWikiPageRow {
    id: i64,
    wiki_id: i64,
    title: String,
    slug: Option<String>,
    parent_id: Option<i64>,
    protected: bool,
    author_id: i64,
    lock_version: i32,
    text: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyWikiContentRow {
    id: i64,
    page_id: i64,
    author_id: i64,
    text: String,
    comments: Option<String>,
    version: i32,
    lock_version: i32,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyWikiRevisionRow {
    page_id: i64,
    author_id: i64,
    version: i32,
    text: String,
    comments: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyWikiRedirectRow {
    wiki_id: i64,
    title: String,
    redirects_to: String,
    created_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyTimeActivityRow {
    id: i64,
    name: String,
    position: i32,
    is_default: bool,
    active: bool,
    project_id: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyProjectTimeActivityRow {
    project_id: i64,
    activity_id: i64,
    active: bool,
}

#[derive(Debug, FromRow)]
struct LegacyCostTypeRow {
    id: i64,
    name: String,
    unit: String,
    unit_plural: String,
    is_default: bool,
    deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, FromRow)]
struct LegacyRateRow {
    valid_from: NaiveDate,
    rate: f64,
    rate_type: String,
    project_id: Option<i64>,
    user_id: Option<i64>,
    cost_type_id: Option<i64>,
}

#[derive(Debug, FromRow)]
struct LegacyTimeEntryRow {
    id: i64,
    project_id: i64,
    wp_id: Option<i64>,
    user_id: i64,
    logged_by_id: Option<i64>,
    activity_id: Option<i64>,
    hours: Option<f64>,
    comments: Option<String>,
    spent_on: NaiveDate,
    start_time_min: Option<i32>,
    start_time_ts: Option<DateTime<Utc>>,
    time_zone: Option<String>,
    ongoing: bool,
    overridden_costs: Option<f64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyCostEntryRow {
    project_id: i64,
    wp_id: Option<i64>,
    user_id: i64,
    logged_by_id: Option<i64>,
    cost_type_id: i64,
    units: f64,
    spent_on: NaiveDate,
    comments: Option<String>,
    overridden_costs: Option<f64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyDashboardGridRow {
    id: i64,
    grid_type: String,
    project_id: Option<i64>,
    user_id: Option<i64>,
    name: Option<String>,
    options: Option<String>,
    column_count: i32,
    row_count: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct LegacyDashboardWidgetRow {
    grid_id: i64,
    start_row: i32,
    end_row: i32,
    start_column: i32,
    end_column: i32,
    identifier: String,
    options: Option<String>,
}

struct SourceSnapshot {
    users: Vec<LegacyUserRow>,
    groups: Vec<LegacyUserRow>,
    passwords_by_user: HashMap<i64, String>,
    auth_providers: Vec<LegacyAuthProviderRow>,
    ldap_sources: Vec<LegacyLdapRow>,
    auth_links: Vec<(i64, i64, String)>,
    group_users: Vec<(i64, i64)>,
    roles: Vec<LegacyRoleRow>,
    role_permissions: Vec<(i64, String)>,
    projects: Vec<LegacyProjectRow>,
    enabled_modules: HashMap<i64, Vec<String>>,
    members: Vec<LegacyMemberRow>,
    member_roles: Vec<(i64, i64, i64, Option<i64>)>,
    types: Vec<LegacyTypeRow>,
    statuses: Vec<LegacyStatusRow>,
    priorities: Vec<LegacyPriorityRow>,
    categories: Vec<LegacyCategoryRow>,
    versions: Vec<LegacyVersionRow>,
    workflows: Vec<(i64, i64, i64, i64, bool, bool)>,
    custom_fields: Vec<LegacyCustomFieldRow>,
    custom_options: Vec<(i64, i64, String, i32, bool, DateTime<Utc>)>,
    custom_fields_projects: Vec<(i64, i64)>,
    custom_fields_types: Vec<(i64, i64)>,
    custom_values: Vec<(String, i64, i64, String)>,
    work_packages: Vec<LegacyWpRow>,
    relations: Vec<LegacyRelationRow>,
    journals: Vec<LegacyJournalRow>,
    customizable_journals: HashMap<i64, Vec<(i64, Option<String>)>>,
    attachable_journals: HashMap<i64, Vec<(i64, String)>>,
    attachments: Vec<LegacyAttachmentRow>,
    watchers: Vec<(String, i64, i64)>,
    queries: Vec<LegacyQueryRow>,
    working_days_raw: Option<String>,
    week_days_active: Option<Vec<i32>>,
    non_working_days: Vec<LegacyNonWorkingDayRow>,
    sprints: Vec<LegacySprintRow>,
    version_settings: Vec<LegacyVersionSettingRow>,
    board_grids: Vec<LegacyGridRow>,
    board_widgets: Vec<LegacyGridWidgetRow>,
    ordered_work_packages: Vec<LegacyOrderedWpRow>,
    // v3 Wiki
    wikis: Vec<LegacyWikiRow>,
    wiki_pages: Vec<LegacyWikiPageRow>,
    wiki_contents: Vec<LegacyWikiContentRow>,
    wiki_revisions: Vec<LegacyWikiRevisionRow>,
    wiki_redirects: Vec<LegacyWikiRedirectRow>,
    // v3 Time & Costs
    costs_currency: String,
    time_entry_activities: Vec<LegacyTimeActivityRow>,
    project_time_entry_activities: Vec<LegacyProjectTimeActivityRow>,
    cost_types: Vec<LegacyCostTypeRow>,
    rates: Vec<LegacyRateRow>,
    time_entries: Vec<LegacyTimeEntryRow>,
    cost_entries: Vec<LegacyCostEntryRow>,
    // v3 Dashboards (MyPage & ProjectOverview)
    dashboard_grids: Vec<LegacyDashboardGridRow>,
    dashboard_widgets: Vec<LegacyDashboardWidgetRow>,
}

async fn load_source_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    profile: &SchemaProfile,
) -> anyhow::Result<SourceSnapshot> {
    if !profile.status_has_is_closed && !profile.status_has_category {
        bail!(
            "Unsupported legacy statuses table layout (status_layout=unknown): neither 'statuses.is_closed' nor 'statuses.category' column exists"
        );
    }

    // 1. Users (in-scope + referenced DeletedUser/SystemUser/AnonymousUser) & Groups
    let identity_expr = if profile.users_has_identity_url {
        "u.identity_url"
    } else {
        "NULL::text"
    };
    let ldap_expr = if profile.users_has_ldap_auth_source_id {
        "u.ldap_auth_source_id"
    } else {
        "NULL::bigint"
    };
    let last_login_expr = if profile.has_col("users", "last_login_on") {
        "u.last_login_on::timestamptz"
    } else {
        "NULL::timestamptz"
    };
    let failed_login_expr = if profile.has_col("users", "failed_login_count") {
        "COALESCE(u.failed_login_count, 0)"
    } else {
        "0::int4"
    };
    let last_failed_expr = if profile.has_col("users", "last_failed_login_on") {
        "u.last_failed_login_on::timestamptz"
    } else {
        "NULL::timestamptz"
    };
    let first_login_expr = if profile.has_col("users", "first_login") {
        "COALESCE(u.first_login, TRUE)"
    } else {
        "TRUE"
    };
    let force_pw_expr = if profile.has_col("users", "force_password_change") {
        "COALESCE(u.force_password_change, FALSE)"
    } else {
        "FALSE"
    };
    let lang_expr = if profile.has_col("users", "language") {
        "COALESCE(NULLIF(TRIM(u.language), ''), 'en')"
    } else {
        "'en'::text"
    };

    let mut ref_checks = Vec::new();
    let wp_resp_cond = if profile.has_col("work_packages", "responsible_id") {
        " OR wp.responsible_id = u.id"
    } else {
        ""
    };
    ref_checks.push(format!(
        "EXISTS (SELECT 1 FROM work_packages wp WHERE wp.author_id = u.id OR wp.assigned_to_id = u.id{wp_resp_cond})"
    ));
    if profile.has_table("journals") {
        ref_checks.push("EXISTS (SELECT 1 FROM journals j WHERE j.user_id = u.id)".to_string());
    }
    if profile.has_table("attachments") {
        ref_checks.push("EXISTS (SELECT 1 FROM attachments a WHERE a.author_id = u.id)".to_string());
    }
    if profile.has_table("queries") {
        ref_checks.push("EXISTS (SELECT 1 FROM queries q WHERE q.user_id = u.id)".to_string());
    }
    if profile.has_table("wiki_pages") && profile.has_col("wiki_pages", "author_id") {
        ref_checks
            .push("EXISTS (SELECT 1 FROM wiki_pages wp WHERE wp.author_id = u.id)".to_string());
    }
    if profile.has_table("wiki_contents") && profile.has_col("wiki_contents", "author_id") {
        ref_checks.push(
            "EXISTS (SELECT 1 FROM wiki_contents wc WHERE wc.author_id = u.id)".to_string(),
        );
    }
    if profile.has_table("wiki_page_journals") && profile.has_col("wiki_page_journals", "author_id")
    {
        ref_checks.push(
            "EXISTS (SELECT 1 FROM wiki_page_journals wpj WHERE wpj.author_id = u.id)".to_string(),
        );
    }
    if profile.has_table("wiki_content_versions")
        && profile.has_col("wiki_content_versions", "author_id")
    {
        ref_checks.push(
            "EXISTS (SELECT 1 FROM wiki_content_versions wcv WHERE wcv.author_id = u.id)"
                .to_string(),
        );
    }
    if profile.has_table("time_entries") {
        if profile.has_col("time_entries", "logged_by_id") {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM time_entries te WHERE te.user_id = u.id OR te.logged_by_id = u.id)".to_string(),
            );
        } else {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM time_entries te WHERE te.user_id = u.id)".to_string(),
            );
        }
    }
    if profile.has_table("cost_entries") {
        if profile.has_col("cost_entries", "logged_by_id") {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM cost_entries ce WHERE ce.user_id = u.id OR ce.logged_by_id = u.id)".to_string(),
            );
        } else {
            ref_checks.push(
                "EXISTS (SELECT 1 FROM cost_entries ce WHERE ce.user_id = u.id)".to_string(),
            );
        }
    }
    if profile.has_table("rates") && profile.has_col("rates", "user_id") {
        ref_checks.push("EXISTS (SELECT 1 FROM rates r WHERE r.user_id = u.id)".to_string());
    }
    if profile.has_table("grids") && profile.has_col("grids", "user_id") {
        ref_checks.push("EXISTS (SELECT 1 FROM grids g WHERE g.user_id = u.id)".to_string());
    }
    let deleted_ref_clause = ref_checks.join(" OR ");

    let users_sql = format!(
        "SELECT u.id, COALESCE(u.login, '') AS login, COALESCE(u.firstname, '') AS firstname,
                COALESCE(u.lastname, '') AS lastname, COALESCE(u.mail, '') AS mail,
                u.admin, u.status, {lang_expr} AS language,
                u.type AS user_type, {identity_expr} AS identity_url,
                {ldap_expr} AS ldap_auth_source_id,
                {last_login_expr} AS last_login_on,
                {failed_login_expr} AS failed_login_count,
                {last_failed_expr} AS last_failed_login_on,
                {first_login_expr} AS first_login,
                {force_pw_expr} AS force_password_change,
                u.created_at::timestamptz AS created_at,
                u.updated_at::timestamptz AS updated_at
         FROM users u
         WHERE u.type = 'User'
            OR (u.type IN ('DeletedUser', 'SystemUser', 'AnonymousUser') AND ({deleted_ref_clause}))
         ORDER BY u.id ASC"
    );

    let users: Vec<LegacyUserRow> = sqlx::query_as(&users_sql).fetch_all(&mut **tx).await?;

    let groups_sql = format!(
        "SELECT u.id, COALESCE(u.login, '') AS login, COALESCE(u.firstname, '') AS firstname,
                COALESCE(u.lastname, '') AS lastname, COALESCE(u.mail, '') AS mail,
                u.admin, u.status, {lang_expr} AS language,
                u.type AS user_type, {identity_expr} AS identity_url,
                {ldap_expr} AS ldap_auth_source_id,
                {last_login_expr} AS last_login_on,
                {failed_login_expr} AS failed_login_count,
                {last_failed_expr} AS last_failed_login_on,
                {first_login_expr} AS first_login,
                {force_pw_expr} AS force_password_change,
                u.created_at::timestamptz AS created_at,
                u.updated_at::timestamptz AS updated_at
         FROM users u
         WHERE u.type = 'Group'
         ORDER BY u.id ASC"
    );
    let groups: Vec<LegacyUserRow> = sqlx::query_as(&groups_sql).fetch_all(&mut **tx).await?;

    // Passwords
    let mut passwords_by_user = HashMap::new();
    if profile.has_table("user_passwords") {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT user_id, hashed_password
             FROM user_passwords
             WHERE type = 'UserPassword::Bcrypt' OR hashed_password ~ '^\\$2[aby]\\$'
             ORDER BY updated_at DESC, id DESC",
        )
        .fetch_all(&mut **tx)
        .await?;
        for (uid, hash) in rows {
            passwords_by_user.entry(uid).or_insert(hash);
        }
    }

    // Auth Providers
    let auth_providers: Vec<LegacyAuthProviderRow> = if profile.has_table("auth_providers") {
        sqlx::query_as(
            "SELECT id, type AS provider_type, slug, display_name, available, limit_self_registration,
                    COALESCE(options, '{}'::jsonb) AS options, creator_id,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM auth_providers ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let ldap_sources: Vec<LegacyLdapRow> = if profile.has_table("ldap_auth_sources") {
        sqlx::query_as(
            "SELECT id, name, host, port, account, account_password, base_dn,
                    attr_login, attr_firstname, attr_lastname, attr_mail,
                    onthefly_register, tls_mode, verify_peer, tls_certificate_string,
                    filter_string, created_at::timestamptz AS created_at,
                    updated_at::timestamptz AS updated_at
             FROM ldap_auth_sources ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let auth_links = if profile.has_user_auth_provider_links {
        sqlx::query_as(
            "SELECT user_id, auth_provider_id, external_id
             FROM user_auth_provider_links ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let group_users = if profile.has_table("group_users") {
        sqlx::query_as("SELECT group_id, user_id FROM group_users")
            .fetch_all(&mut **tx)
            .await?
    } else {
        Vec::new()
    };

    let role_type_expr = if profile.has_col("roles", "type") {
        "type AS role_type"
    } else {
        "NULL::text AS role_type"
    };
    let role_builtin_expr = if profile.has_col("roles", "builtin") {
        "COALESCE(builtin, 0)"
    } else {
        "0::int4"
    };
    let role_pos_expr = if profile.has_col("roles", "position") {
        "COALESCE(position, 1)"
    } else {
        "1::int4"
    };
    let roles_sql = format!(
        "SELECT id, name, {role_type_expr}, {role_builtin_expr} AS builtin, {role_pos_expr} AS position,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM roles ORDER BY id ASC"
    );
    let roles: Vec<LegacyRoleRow> = sqlx::query_as(&roles_sql).fetch_all(&mut **tx).await?;

    let role_permissions = if profile.has_table("role_permissions") {
        sqlx::query_as("SELECT role_id, permission FROM role_permissions")
            .fetch_all(&mut **tx)
            .await?
    } else {
        Vec::new()
    };

    let proj_desc_expr = if profile.has_col("projects", "description") {
        "description"
    } else {
        "NULL::text"
    };
    let proj_public_expr = if profile.has_col("projects", "public") {
        "COALESCE(public, TRUE)"
    } else {
        "TRUE"
    };
    let proj_active_expr = if profile.has_col("projects", "active") {
        "COALESCE(active, TRUE)"
    } else {
        "TRUE"
    };
    let proj_status_code_expr = if profile.has_col("projects", "status_code") {
        "status_code"
    } else {
        "NULL::int4"
    };
    let proj_status_expl_expr = if profile.has_col("projects", "status_explanation") {
        "status_explanation"
    } else {
        "NULL::text"
    };
    let projects_sql = format!(
        "SELECT id, name, {proj_desc_expr} AS description, {proj_public_expr} AS public, parent_id, identifier,
                {proj_active_expr} AS active, {proj_status_code_expr} AS status_code,
                {proj_status_expl_expr} AS status_explanation,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM projects ORDER BY id ASC"
    );
    let projects: Vec<LegacyProjectRow> = sqlx::query_as(&projects_sql).fetch_all(&mut **tx).await?;

    let mut enabled_modules: HashMap<i64, Vec<String>> = HashMap::new();
    if profile.has_table("enabled_modules") {
        let rows: Vec<(i64, String)> =
            sqlx::query_as("SELECT project_id, name FROM enabled_modules ORDER BY id ASC")
                .fetch_all(&mut **tx)
                .await?;
        for (pid, name) in rows {
            enabled_modules.entry(pid).or_default().push(name);
        }
    }

    let members: Vec<LegacyMemberRow> = if profile.has_table("members") {
        let et_expr = if profile.has_col("members", "entity_type") {
            "entity_type"
        } else {
            "NULL::text"
        };
        let eid_expr = if profile.has_col("members", "entity_id") {
            "entity_id"
        } else {
            "NULL::bigint"
        };
        let mem_sql = format!(
            "SELECT id, user_id, project_id, {et_expr} AS entity_type, {eid_expr} AS entity_id,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM members ORDER BY id ASC"
        );
        sqlx::query_as(&mem_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let member_roles = if profile.has_table("member_roles") {
        let inh_expr = if profile.has_col("member_roles", "inherited_from") {
            "inherited_from"
        } else {
            "NULL::bigint"
        };
        let mr_sql = format!(
            "SELECT id, member_id, role_id, {inh_expr} AS inherited_from FROM member_roles ORDER BY id ASC"
        );
        sqlx::query_as(&mr_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    // Types
    let has_colors_table = profile.has_table("colors");
    let type_color_join = if has_colors_table && profile.has_col("types", "color_id") {
        "LEFT JOIN colors c ON c.id = t.color_id"
    } else {
        ""
    };
    let type_color_expr = if has_colors_table && profile.has_col("types", "color_id") {
        "COALESCE(c.hexcode, '#1A67A3')"
    } else {
        "'#1A67A3'::text"
    };
    let type_std_expr = if profile.has_col("types", "is_standard") {
        "COALESCE(t.is_standard, FALSE)"
    } else {
        "FALSE"
    };
    let type_desc_expr = if profile.has_col("types", "description") {
        "t.description"
    } else {
        "NULL::text"
    };
    let type_ag_expr = if profile.has_col("types", "attribute_groups") {
        "t.attribute_groups"
    } else {
        "NULL::text"
    };
    let types_sql = format!(
        "SELECT t.id, t.name, {type_color_expr} AS color, COALESCE(t.position, 1) AS position,
                COALESCE(t.is_default, FALSE) AS is_default,
                COALESCE(t.is_milestone, FALSE) AS is_milestone,
                COALESCE(t.is_in_roadmap, TRUE) AS is_in_roadmap,
                {type_std_expr} AS is_standard, {type_desc_expr} AS description,
                {type_ag_expr} AS attribute_groups, t.created_at::timestamptz AS created_at,
                t.updated_at::timestamptz AS updated_at
         FROM types t
         {type_color_join}
         ORDER BY t.id ASC"
    );
    let types: Vec<LegacyTypeRow> = sqlx::query_as(&types_sql).fetch_all(&mut **tx).await?;

    // Statuses (handle category vs is_closed drift + optional columns)
    let is_closed_expr = if profile.status_has_is_closed {
        "s.is_closed"
    } else {
        "(s.category = 'closed')"
    };
    let cat_expr = if profile.status_has_category {
        "s.category::text"
    } else {
        "NULL::text"
    };
    let status_color_join = if has_colors_table && profile.has_col("statuses", "color_id") {
        "LEFT JOIN colors c ON c.id = s.color_id"
    } else {
        ""
    };
    let status_color_expr = if has_colors_table && profile.has_col("statuses", "color_id") {
        "COALESCE(c.hexcode, '#1A67A3')"
    } else {
        "'#1A67A3'::text"
    };
    let status_readonly_expr = if profile.has_col("statuses", "is_readonly") {
        "COALESCE(s.is_readonly, FALSE)"
    } else {
        "FALSE"
    };
    let status_excl_expr = if profile.has_col("statuses", "excluded_from_totals") {
        "COALESCE(s.excluded_from_totals, FALSE)"
    } else {
        "FALSE"
    };
    let status_done_expr = if profile.has_col("statuses", "default_done_ratio") {
        "COALESCE(s.default_done_ratio, 0)"
    } else {
        "0::int4"
    };
    let statuses_sql = format!(
        "SELECT s.id, s.name, {status_color_expr} AS color, COALESCE(s.position, 1) AS position,
                COALESCE(s.is_default, FALSE) AS is_default,
                {is_closed_expr} AS is_closed, {status_readonly_expr} AS is_readonly,
                {status_excl_expr} AS excluded_from_totals,
                {status_done_expr} AS default_done_ratio, {cat_expr} AS category,
                s.created_at::timestamptz AS created_at, s.updated_at::timestamptz AS updated_at
         FROM statuses s
         {status_color_join}
         ORDER BY s.id ASC"
    );
    let statuses: Vec<LegacyStatusRow> = sqlx::query_as(&statuses_sql).fetch_all(&mut **tx).await?;

    let priorities: Vec<LegacyPriorityRow> = if profile.has_table("enumerations") {
        let enum_color_join = if has_colors_table && profile.has_col("enumerations", "color_id") {
            "LEFT JOIN colors c ON c.id = e.color_id"
        } else {
            ""
        };
        let enum_color_expr = if has_colors_table && profile.has_col("enumerations", "color_id") {
            "COALESCE(c.hexcode, '#737373')"
        } else {
            "'#737373'::text"
        };
        let prio_sql = format!(
            "SELECT e.id, e.name, {enum_color_expr} AS color, COALESCE(e.position, 1) AS position,
                    COALESCE(e.is_default, FALSE) AS is_default,
                    COALESCE(e.active, TRUE) AS active,
                    e.created_at::timestamptz AS created_at, e.updated_at::timestamptz AS updated_at
             FROM enumerations e
             {enum_color_join}
             WHERE e.type = 'IssuePriority'
             ORDER BY e.id ASC"
        );
        sqlx::query_as(&prio_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let categories: Vec<LegacyCategoryRow> = if profile.has_table("categories") {
        let cat_assignee_expr = if profile.has_col("categories", "assigned_to_id") {
            "assigned_to_id"
        } else {
            "NULL::bigint"
        };
        let cat_sql = format!(
            "SELECT id, project_id, name, {cat_assignee_expr} AS assigned_to_id,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM categories ORDER BY id ASC"
        );
        sqlx::query_as(&cat_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let versions: Vec<LegacyVersionRow> = if profile.has_table("versions") {
        let ver_desc_expr = if profile.has_col("versions", "description") {
            "description"
        } else {
            "NULL::text"
        };
        let ver_start_expr = if profile.has_col("versions", "start_date") {
            "start_date"
        } else {
            "NULL::date"
        };
        let ver_eff_expr = if profile.has_col("versions", "effective_date") {
            "effective_date"
        } else {
            "NULL::date"
        };
        let ver_status_expr = if profile.has_col("versions", "status") {
            "COALESCE(status, 'open')"
        } else {
            "'open'::text"
        };
        let ver_sharing_expr = if profile.has_col("versions", "sharing") {
            "COALESCE(sharing, 'none')"
        } else {
            "'none'::text"
        };
        let ver_wiki_expr = if profile.has_col("versions", "wiki_page_title") {
            "wiki_page_title"
        } else {
            "NULL::text"
        };
        let ver_sql = format!(
            "SELECT id, project_id, name, {ver_desc_expr} AS description,
                    {ver_start_expr} AS start_date, {ver_eff_expr} AS effective_date,
                    {ver_status_expr} AS status, {ver_sharing_expr} AS sharing,
                    {ver_wiki_expr} AS wiki_page_title,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM versions ORDER BY id ASC"
        );
        sqlx::query_as(&ver_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let workflows = if profile.has_workflows_status_transitions {
        sqlx::query_as(
            "SELECT tv.type_id, wst.role_id, wst.old_status_id, wst.new_status_id,
                    wst.assignee, wst.author
             FROM workflows_status_transitions wst
             JOIN type_variants tv ON tv.id = wst.type_variant_id",
        )
        .fetch_all(&mut **tx)
        .await?
    } else if profile.has_table("workflows") {
        sqlx::query_as(
            "SELECT type_id, role_id, old_status_id, new_status_id, assignee, author
             FROM workflows",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    // Custom fields (handle settings JSONB vs direct cols drift + optional older cols)
    let custom_fields: Vec<LegacyCustomFieldRow> = if profile.has_table("custom_fields") {
        let cf_settings_expr = if profile.cf_has_settings_jsonb {
            "settings"
        } else {
            "NULL::jsonb"
        };
        let cf_regexp_expr = if profile.has_col("custom_fields", "regexp") {
            "regexp"
        } else {
            "NULL::text"
        };
        let cf_min_expr = if profile.has_col("custom_fields", "min_length") {
            "min_length"
        } else {
            "NULL::integer"
        };
        let cf_max_expr = if profile.has_col("custom_fields", "max_length") {
            "max_length"
        } else {
            "NULL::integer"
        };
        let cf_rtl_expr = if profile.has_col("custom_fields", "content_right_to_left") {
            "COALESCE(content_right_to_left, FALSE)"
        } else {
            "FALSE"
        };
        let cf_non_open_expr = if profile.has_col("custom_fields", "allow_non_open_versions") {
            "COALESCE(allow_non_open_versions, FALSE)"
        } else {
            "FALSE"
        };
        let cf_admin_only_expr = if profile.has_col("custom_fields", "admin_only") {
            "COALESCE(admin_only, FALSE)"
        } else {
            "FALSE"
        };
        let cf_multi_expr = if profile.has_col("custom_fields", "multi_value") {
            "COALESCE(multi_value, FALSE)"
        } else {
            "FALSE"
        };
        let cf_editable_expr = if profile.has_col("custom_fields", "editable") {
            "COALESCE(editable, TRUE)"
        } else {
            "TRUE"
        };
        let cf_searchable_expr = if profile.has_col("custom_fields", "searchable") {
            "COALESCE(searchable, FALSE)"
        } else {
            "FALSE"
        };
        let cf_filter_expr = if profile.has_col("custom_fields", "is_filter") {
            "COALESCE(is_filter, FALSE)"
        } else {
            "FALSE"
        };
        let cf_default_expr = if profile.has_col("custom_fields", "default_value") {
            "default_value"
        } else {
            "NULL::text"
        };
        let cf_pos_expr = if profile.has_col("custom_fields", "position") {
            "COALESCE(position, 1)"
        } else {
            "1::int4"
        };
        let cf_sql = format!(
            "SELECT id, type AS raw_type, name, field_format,
                    COALESCE(is_required, FALSE) AS is_required,
                    COALESCE(is_for_all, FALSE) AS is_for_all,
                    {cf_filter_expr} AS is_filter,
                    {cf_searchable_expr} AS searchable,
                    {cf_editable_expr} AS editable,
                    {cf_multi_expr} AS multi_value,
                    {cf_admin_only_expr} AS admin_only,
                    {cf_default_expr} AS default_value,
                    {cf_pos_expr} AS position,
                    {cf_settings_expr} AS settings_json, {cf_regexp_expr} AS regexp,
                    {cf_min_expr} AS min_length, {cf_max_expr} AS max_length,
                    {cf_rtl_expr} AS content_right_to_left,
                    {cf_non_open_expr} AS allow_non_open_versions,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM custom_fields ORDER BY id ASC"
        );
        sqlx::query_as(&cf_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let custom_options = if profile.has_table("custom_options") {
        sqlx::query_as(
            "SELECT id, custom_field_id, value, position, COALESCE(default_value, FALSE), created_at::timestamptz
             FROM custom_options ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let custom_fields_projects = if profile.has_table("custom_fields_projects") {
        sqlx::query_as("SELECT custom_field_id, project_id FROM custom_fields_projects")
            .fetch_all(&mut **tx)
            .await?
    } else {
        Vec::new()
    };

    let custom_fields_types = if profile.has_table("custom_fields_types") {
        sqlx::query_as("SELECT custom_field_id, type_id FROM custom_fields_types")
            .fetch_all(&mut **tx)
            .await?
    } else {
        Vec::new()
    };

    let custom_values = if profile.has_table("custom_values") {
        sqlx::query_as(
            "SELECT customized_type, customized_id, custom_field_id, value
             FROM custom_values
             WHERE customized_type IN ('WorkPackage', 'Project', 'TimeEntry') AND value IS NOT NULL
             ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    // Work Packages (guard optional/newer OP columns)
    let wp_start_expr = if profile.has_col("work_packages", "start_date") {
        "start_date"
    } else {
        "NULL::date"
    };
    let wp_due_expr = if profile.has_col("work_packages", "due_date") {
        "due_date"
    } else {
        "NULL::date"
    };
    let wp_duration_expr = if profile.has_col("work_packages", "duration") {
        "duration"
    } else {
        "NULL::int4"
    };
    let wp_done_expr = if profile.has_col("work_packages", "done_ratio") {
        "COALESCE(done_ratio, 0)"
    } else {
        "0::int4"
    };
    let wp_derived_done_expr = if profile.has_col("work_packages", "derived_done_ratio") {
        "derived_done_ratio"
    } else {
        "NULL::int4"
    };
    let wp_est_expr = if profile.has_col("work_packages", "estimated_hours") {
        "estimated_hours::double precision"
    } else {
        "NULL::double precision"
    };
    let wp_derived_est_expr = if profile.has_col("work_packages", "derived_estimated_hours") {
        "derived_estimated_hours::double precision"
    } else {
        "NULL::double precision"
    };
    let wp_rem_expr = if profile.has_col("work_packages", "derived_remaining_hours") {
        "derived_remaining_hours::double precision"
    } else if profile.has_col("work_packages", "remaining_hours") {
        "remaining_hours::double precision"
    } else {
        "NULL::double precision"
    };
    let wp_resp_expr = if profile.has_col("work_packages", "responsible_id") {
        "responsible_id"
    } else {
        "NULL::bigint"
    };
    let wp_sched_expr = if profile.has_col("work_packages", "schedule_manually") {
        "COALESCE(schedule_manually, TRUE)"
    } else {
        "TRUE"
    };
    let wp_ignore_nwd_expr = if profile.has_col("work_packages", "ignore_non_working_days") {
        "COALESCE(ignore_non_working_days, FALSE)"
    } else {
        "FALSE"
    };
    let wp_lock_expr = if profile.has_col("work_packages", "lock_version") {
        "COALESCE(lock_version, 0)"
    } else {
        "0::int4"
    };
    let wp_sp_expr = if profile.has_col("work_packages", "story_points") {
        "story_points"
    } else {
        "NULL::int4"
    };
    let wp_sprint_expr = if profile.has_col("work_packages", "sprint_id") {
        "sprint_id"
    } else {
        "NULL::bigint"
    };
    let wp_pos_expr = if profile.has_col("work_packages", "position") {
        "COALESCE(position, 0)"
    } else {
        "0::int4"
    };
    let wp_sql = format!(
        "SELECT id, type_id, project_id, subject, description, {wp_start_expr} AS start_date,
                {wp_due_expr} AS due_date, {wp_duration_expr} AS duration,
                category_id, status_id, assigned_to_id, priority_id, version_id, author_id,
                {wp_lock_expr} AS lock_version, {wp_done_expr} AS done_ratio,
                {wp_derived_done_expr} AS derived_done_ratio,
                {wp_est_expr} AS estimated_hours,
                {wp_derived_est_expr} AS derived_estimated_hours,
                {wp_rem_expr} AS remaining_hours,
                parent_id, {wp_resp_expr} AS responsible_id,
                {wp_sched_expr} AS schedule_manually, {wp_ignore_nwd_expr} AS ignore_non_working_days,
                {wp_sp_expr} AS story_points, {wp_sprint_expr} AS sprint_id, {wp_pos_expr} AS position,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM work_packages ORDER BY id ASC"
    );
    let work_packages: Vec<LegacyWpRow> = sqlx::query_as(&wp_sql).fetch_all(&mut **tx).await?;

    let relations: Vec<LegacyRelationRow> = if profile.has_table("relations") {
        let rel_lag_expr = if profile.has_col("relations", "lag") {
            "lag"
        } else {
            "NULL::int4"
        };
        let rel_desc_expr = if profile.has_col("relations", "description") {
            "description"
        } else {
            "NULL::text"
        };
        let rel_sql = format!(
            "SELECT from_id, to_id, relation_type, {rel_lag_expr} AS lag, {rel_desc_expr} AS description,
                    created_at::timestamptz AS created_at
             FROM relations ORDER BY id ASC"
        );
        sqlx::query_as(&rel_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    // Journals (guard optional restricted/cause and work_package_journals columns)
    let journals: Vec<LegacyJournalRow> = if profile.has_table("journals") {
        let j_restricted_expr = if profile.has_col("journals", "restricted") {
            "COALESCE(j.restricted, FALSE)"
        } else {
            "FALSE"
        };
        let j_cause_expr = if profile.has_col("journals", "cause") {
            "COALESCE(j.cause, '{}'::jsonb)"
        } else {
            "'{}'::jsonb"
        };
        let has_wpj = profile.has_table("work_package_journals");
        let wj_join = if has_wpj {
            "LEFT JOIN work_package_journals wj ON j.data_type = 'WorkPackageJournal' AND wj.id = j.data_id"
        } else {
            ""
        };
        let wj_col = |col: &str, cast: &str| -> String {
            if has_wpj && profile.has_col("work_package_journals", col) {
                format!("wj.{col}{cast}")
            } else {
                format!("NULL::{cast_ty}", cast_ty = cast.trim_start_matches("::"))
            }
        };
        let wj_type_expr = if has_wpj && profile.has_col("work_package_journals", "type_id") {
            "wj.type_id"
        } else {
            "NULL::bigint"
        };
        let wj_status_expr = if has_wpj && profile.has_col("work_package_journals", "status_id") {
            "wj.status_id"
        } else {
            "NULL::bigint"
        };
        let wj_prio_expr = if has_wpj && profile.has_col("work_package_journals", "priority_id") {
            "wj.priority_id"
        } else {
            "NULL::bigint"
        };
        let wj_cat_expr = if has_wpj && profile.has_col("work_package_journals", "category_id") {
            "wj.category_id"
        } else {
            "NULL::bigint"
        };
        let wj_ver_expr = if has_wpj && profile.has_col("work_package_journals", "version_id") {
            "wj.version_id"
        } else {
            "NULL::bigint"
        };
        let wj_ass_expr = if has_wpj && profile.has_col("work_package_journals", "assigned_to_id") {
            "wj.assigned_to_id"
        } else {
            "NULL::bigint"
        };
        let wj_resp_expr = if has_wpj && profile.has_col("work_package_journals", "responsible_id") {
            "wj.responsible_id"
        } else {
            "NULL::bigint"
        };
        let wj_parent_expr = if has_wpj && profile.has_col("work_package_journals", "parent_id") {
            "wj.parent_id"
        } else {
            "NULL::bigint"
        };
        let wj_subj_expr = if has_wpj && profile.has_col("work_package_journals", "subject") {
            "wj.subject"
        } else {
            "NULL::text"
        };
        let wj_desc_expr = if has_wpj && profile.has_col("work_package_journals", "description") {
            "wj.description"
        } else {
            "NULL::text"
        };
        let wj_start_expr = if has_wpj && profile.has_col("work_package_journals", "start_date") {
            "wj.start_date"
        } else {
            "NULL::date"
        };
        let wj_due_expr = if has_wpj && profile.has_col("work_package_journals", "due_date") {
            "wj.due_date"
        } else {
            "NULL::date"
        };
        let wj_dur_expr = if has_wpj && profile.has_col("work_package_journals", "duration") {
            "wj.duration"
        } else {
            "NULL::int4"
        };
        let wj_done_expr = if has_wpj && profile.has_col("work_package_journals", "done_ratio") {
            "wj.done_ratio"
        } else {
            "NULL::int4"
        };
        let wj_est_expr = wj_col("estimated_hours", "::double precision");
        let wj_sp_expr = wj_col("story_points", "::int4");
        let wj_sprint_expr = wj_col("sprint_id", "::bigint");

        let journals_sql = format!(
            "SELECT j.id, j.journable_id, j.user_id, j.notes, {j_restricted_expr} AS restricted,
                    j.version, {j_cause_expr} AS cause,
                    j.created_at::timestamptz AS created_at, j.updated_at::timestamptz AS updated_at,
                    {wj_type_expr} AS wp_type_id, {wj_status_expr} AS wp_status_id,
                    {wj_prio_expr} AS wp_priority_id, {wj_cat_expr} AS wp_category_id,
                    {wj_ver_expr} AS wp_version_id, {wj_ass_expr} AS wp_assigned_to_id,
                    {wj_resp_expr} AS wp_responsible_id, {wj_parent_expr} AS wp_parent_id,
                    {wj_subj_expr} AS wp_subject, {wj_desc_expr} AS wp_description,
                    {wj_start_expr} AS wp_start_date, {wj_due_expr} AS wp_due_date,
                    {wj_dur_expr} AS wp_duration, {wj_done_expr} AS wp_done_ratio,
                    {wj_est_expr} AS wp_estimated_hours,
                    {wj_sp_expr} AS wp_story_points, {wj_sprint_expr} AS wp_sprint_id
             FROM journals j
             {wj_join}
             WHERE j.journable_type = 'WorkPackage'
             ORDER BY j.journable_id ASC, j.version ASC, j.id ASC"
        );
        sqlx::query_as(&journals_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let mut customizable_journals: HashMap<i64, Vec<(i64, Option<String>)>> = HashMap::new();
    if profile.has_table("customizable_journals") && profile.has_table("journals") {
        let rows: Vec<(i64, i64, Option<String>)> = sqlx::query_as(
            "SELECT cj.journal_id, cj.custom_field_id, cj.value
             FROM customizable_journals cj
             JOIN journals j ON j.id = cj.journal_id
             WHERE j.journable_type = 'WorkPackage'
             ORDER BY cj.id ASC",
        )
        .fetch_all(&mut **tx)
        .await?;
        for (jid, cfid, val) in rows {
            customizable_journals
                .entry(jid)
                .or_default()
                .push((cfid, val));
        }
    }

    let mut attachable_journals: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    if profile.has_table("attachable_journals") && profile.has_table("journals") {
        let rows: Vec<(i64, i64, String)> = sqlx::query_as(
            "SELECT aj.journal_id, aj.attachment_id, aj.filename
             FROM attachable_journals aj
             JOIN journals j ON j.id = aj.journal_id
             WHERE j.journable_type = 'WorkPackage'
             ORDER BY aj.id ASC",
        )
        .fetch_all(&mut **tx)
        .await?;
        for (jid, att_id, fname) in rows {
            attachable_journals
                .entry(jid)
                .or_default()
                .push((att_id, fname));
        }
    }

    let attachments: Vec<LegacyAttachmentRow> = if profile.has_table("attachments") {
        let file_col_expr = if profile.has_col("attachments", "file") {
            "file"
        } else {
            "NULL::text"
        };
        let disk_fn_expr = if profile.has_col("attachments", "disk_filename") {
            "COALESCE(disk_filename, '')"
        } else {
            "''::text"
        };
        let att_desc_expr = if profile.has_col("attachments", "description") {
            "description"
        } else {
            "NULL::text"
        };
        let att_sql = format!(
            "SELECT id, container_type, COALESCE(container_id, 0) AS container_id, filename,
                    {disk_fn_expr} AS disk_filename,
                    COALESCE(filesize, 0)::bigint AS filesize,
                    COALESCE(content_type, 'application/octet-stream') AS content_type,
                    COALESCE(downloads, 0) AS downloads, author_id, {att_desc_expr} AS description,
                    {file_col_expr} AS file_col, created_at::timestamptz AS created_at
             FROM attachments
             WHERE container_type IN ('WorkPackage', 'WikiPage', 'WikiContent')
             ORDER BY id ASC"
        );
        sqlx::query_as(&att_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let watchers = if profile.has_table("watchers") {
        sqlx::query_as(
            "SELECT watchable_type, watchable_id, user_id FROM watchers
             WHERE watchable_type IN ('WorkPackage', 'WikiPage')
             ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let queries: Vec<LegacyQueryRow> = if profile.has_table("queries") {
        let q_sums = if profile.has_col("queries", "display_sums") {
            "COALESCE(q.display_sums, FALSE)"
        } else {
            "FALSE"
        };
        let q_tl_vis = if profile.has_col("queries", "timeline_visible") {
            "COALESCE(q.timeline_visible, FALSE)"
        } else {
            "FALSE"
        };
        let q_hier = if profile.has_col("queries", "show_hierarchies") {
            "COALESCE(q.show_hierarchies, TRUE)"
        } else {
            "TRUE"
        };
        let q_subp = if profile.has_col("queries", "include_subprojects") {
            "COALESCE(q.include_subprojects, TRUE)"
        } else {
            "TRUE"
        };
        let q_star = if profile.has_col("queries", "starred") {
            "COALESCE(q.starred, FALSE)"
        } else {
            "FALSE"
        };
        let q_zoom = if profile.has_col("queries", "timeline_zoom_level") {
            "COALESCE(q.timeline_zoom_level, 0)"
        } else {
            "0::int4"
        };
        let q_hidden = if profile.has_col("queries", "hidden") {
            "COALESCE(q.hidden, FALSE)"
        } else {
            "FALSE"
        };
        let has_views = profile.has_table("views");
        let queries_sql = if has_views {
            format!(
                "SELECT q.id, q.project_id, q.name, q.filters, q.user_id, q.public,
                        {q_hidden} AS hidden,
                        q.column_names, q.sort_criteria, q.group_by, {q_sums} AS display_sums,
                        {q_tl_vis} AS timeline_visible, {q_hier} AS show_hierarchies,
                        {q_subp} AS include_subprojects, {q_star} AS starred,
                        {q_zoom} AS timeline_zoom_level, v.options AS view_options,
                        q.created_at::timestamptz AS created_at, q.updated_at::timestamptz AS updated_at
                 FROM queries q
                 LEFT JOIN LATERAL (
                     SELECT options FROM views WHERE query_id = q.id ORDER BY id ASC LIMIT 1
                 ) v ON TRUE
                 ORDER BY q.id ASC"
            )
        } else {
            format!(
                "SELECT q.id, q.project_id, q.name, q.filters, q.user_id, q.public,
                        {q_hidden} AS hidden,
                        q.column_names, q.sort_criteria, q.group_by, {q_sums} AS display_sums,
                        {q_tl_vis} AS timeline_visible, {q_hier} AS show_hierarchies,
                        {q_subp} AS include_subprojects, {q_star} AS starred,
                        {q_zoom} AS timeline_zoom_level, NULL::jsonb AS view_options,
                        q.created_at::timestamptz AS created_at, q.updated_at::timestamptz AS updated_at
                 FROM queries q
                 ORDER BY q.id ASC"
            )
        };
        sqlx::query_as(&queries_sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let working_days_raw: Option<String> = if profile.has_table("settings") {
        sqlx::query_scalar(
            "SELECT value FROM settings WHERE name = 'working_days' ORDER BY id DESC LIMIT 1",
        )
        .fetch_optional(&mut **tx)
        .await?
        .flatten()
    } else {
        None
    };

    let week_days_active: Option<Vec<i32>> = if working_days_raw.is_none() && profile.has_table("week_days") {
        let day_col = if profile.has_col("week_days", "day") {
            "day"
        } else {
            "iso_day"
        };
        let working_col = if profile.has_col("week_days", "working") {
            " WHERE working = TRUE"
        } else {
            ""
        };
        let days: Vec<i32> = sqlx::query_scalar(&format!(
            "SELECT {day_col}::int4 FROM week_days{working_col} ORDER BY {day_col} ASC"
        ))
        .fetch_all(&mut **tx)
        .await?;
        if days.is_empty() { None } else { Some(days) }
    } else {
        None
    };

    let non_working_days: Vec<LegacyNonWorkingDayRow> = if profile.has_table("non_working_days") {
        sqlx::query_as(
            "SELECT name, date, created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM non_working_days ORDER BY date ASC, id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let sprints: Vec<LegacySprintRow> = if profile.has_table("sprints") {
        let sp_status = if profile.has_col("sprints", "status") {
            "s.status::text"
        } else {
            "NULL::text"
        };
        let sp_sharing = if profile.has_col("sprints", "sharing") {
            "COALESCE(s.sharing, 'none')"
        } else {
            "'none'::text"
        };
        let sp_started = if profile.has_col("sprints", "started_at") {
            "s.started_at::timestamptz"
        } else {
            "NULL::timestamptz"
        };
        let sp_completed = if profile.has_col("sprints", "completed_at") {
            "s.completed_at::timestamptz"
        } else {
            "NULL::timestamptz"
        };
        let (goal_join, goal_expr) = if profile.has_table("sprint_goals") {
            (
                "LEFT JOIN LATERAL (SELECT text FROM sprint_goals sg WHERE sg.sprint_id = s.id ORDER BY sg.id DESC LIMIT 1) sg ON TRUE",
                "sg.text",
            )
        } else {
            ("", "NULL::text")
        };
        let sql = format!(
            "SELECT s.id, s.project_id, s.name, {goal_expr} AS goal, {sp_status} AS status,
                    s.start_date, s.finish_date, {sp_sharing} AS sharing,
                    {sp_started} AS started_at, {sp_completed} AS completed_at,
                    s.created_at::timestamptz AS created_at, s.updated_at::timestamptz AS updated_at
             FROM sprints s
             {goal_join}
             ORDER BY s.id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let version_settings: Vec<LegacyVersionSettingRow> = if profile.has_table("version_settings") {
        sqlx::query_as(
            "SELECT project_id, version_id FROM version_settings WHERE display IN (2, 3) ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let board_grids: Vec<LegacyGridRow> = if profile.has_table("grids") {
        let linked_type_expr = if profile.has_col("grids", "linked_type") {
            "linked_type"
        } else {
            "NULL::text"
        };
        let linked_id_expr = if profile.has_col("grids", "linked_id") {
            "linked_id"
        } else {
            "NULL::bigint"
        };
        let sql = format!(
            "SELECT id, project_id, name, options, {linked_type_expr} AS linked_type, {linked_id_expr} AS linked_id,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM grids
             WHERE type = 'Boards::Grid'
             ORDER BY id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let board_widgets: Vec<LegacyGridWidgetRow> = if profile.has_table("grid_widgets") && profile.has_table("grids") {
        sqlx::query_as(
            "SELECT gw.grid_id, gw.start_column, gw.options
             FROM grid_widgets gw
             INNER JOIN grids g ON g.id = gw.grid_id
             WHERE g.type = 'Boards::Grid' AND gw.identifier = 'work_package_query'
             ORDER BY gw.grid_id ASC, gw.start_column ASC, gw.id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let ordered_work_packages: Vec<LegacyOrderedWpRow> = if profile.has_table("ordered_work_packages") {
        sqlx::query_as(
            "SELECT query_id, work_package_id, position
             FROM ordered_work_packages
             ORDER BY query_id ASC, position ASC, id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    // v3 Wiki snapshot (supports both modern wiki_pages.text + wiki_page_journals AND classic wiki_contents + wiki_content_versions)
    let wikis: Vec<LegacyWikiRow> = if profile.has_table("wikis") {
        sqlx::query_as(
            "SELECT id, project_id,
                    COALESCE(NULLIF(TRIM(start_page), ''), 'wiki') AS start_page,
                    COALESCE(status, 1)::int4 AS status,
                    created_at::timestamptz AS created_at,
                    updated_at::timestamptz AS updated_at
             FROM wikis ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let wiki_pages: Vec<LegacyWikiPageRow> = if profile.has_table("wiki_pages") {
        let slug_expr = if profile.has_col("wiki_pages", "slug") {
            "slug"
        } else {
            "NULL::text"
        };
        let parent_expr = if profile.has_col("wiki_pages", "parent_id") {
            "parent_id"
        } else {
            "NULL::bigint"
        };
        let prot_expr = if profile.has_col("wiki_pages", "protected") {
            "COALESCE(protected, FALSE)"
        } else {
            "FALSE"
        };
        let author_expr = if profile.has_col("wiki_pages", "author_id") {
            "COALESCE(author_id, 1)"
        } else {
            "1::bigint"
        };
        let lock_expr = if profile.has_col("wiki_pages", "lock_version") {
            "COALESCE(lock_version, 0)"
        } else {
            "0::int4"
        };
        let text_expr = if profile.wiki_pages_has_text {
            "text"
        } else {
            "NULL::text"
        };
        let created_expr = if profile.has_col("wiki_pages", "created_at") {
            "created_at::timestamptz"
        } else {
            "NOW()"
        };
        let updated_expr = if profile.has_col("wiki_pages", "updated_at") {
            "updated_at::timestamptz"
        } else {
            "NOW()"
        };
        let sql = format!(
            "SELECT id, wiki_id, title, {slug_expr} AS slug, {parent_expr} AS parent_id,
                    {prot_expr} AS protected, {author_expr} AS author_id,
                    {lock_expr} AS lock_version, {text_expr} AS text,
                    {created_expr} AS created_at, {updated_expr} AS updated_at
             FROM wiki_pages ORDER BY id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let wiki_contents: Vec<LegacyWikiContentRow> = if profile.has_wiki_contents {
        let author_expr = if profile.has_col("wiki_contents", "author_id") {
            "COALESCE(author_id, 1)"
        } else {
            "1::bigint"
        };
        let comments_expr = if profile.has_col("wiki_contents", "comments") {
            "comments"
        } else {
            "NULL::text"
        };
        let ver_expr = if profile.has_col("wiki_contents", "version") {
            "COALESCE(version, 1)"
        } else {
            "1::int4"
        };
        let lock_expr = if profile.has_col("wiki_contents", "lock_version") {
            "COALESCE(lock_version, 0)"
        } else {
            "0::int4"
        };
        let sql = format!(
            "SELECT id, page_id, {author_expr} AS author_id, COALESCE(text, '') AS text,
                    {comments_expr} AS comments, {ver_expr} AS version,
                    {lock_expr} AS lock_version, updated_at::timestamptz AS updated_at
             FROM wiki_contents ORDER BY id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let mut wiki_revisions: Vec<LegacyWikiRevisionRow> = Vec::new();
    if profile.has_wiki_page_journals && profile.has_table("journals") {
        let rows: Vec<LegacyWikiRevisionRow> = sqlx::query_as(
            "SELECT j.journable_id AS page_id,
                    COALESCE(wpj.author_id, j.user_id) AS author_id,
                    GREATEST(j.version, 1)::int4 AS version,
                    COALESCE(wpj.text, '') AS text,
                    j.notes AS comments,
                    j.created_at::timestamptz AS created_at
             FROM journals j
             INNER JOIN wiki_page_journals wpj ON wpj.id = j.data_id
             WHERE j.journable_type = 'WikiPage'
             ORDER BY j.journable_id ASC, j.version ASC, j.id ASC",
        )
        .fetch_all(&mut **tx)
        .await?;
        wiki_revisions.extend(rows);
    } else if profile.has_wiki_content_journals
        && profile.has_table("journals")
        && profile.has_wiki_contents
    {
        let rows: Vec<LegacyWikiRevisionRow> = sqlx::query_as(
            "SELECT wc.page_id AS page_id,
                    COALESCE(wcj.author_id, j.user_id) AS author_id,
                    GREATEST(j.version, 1)::int4 AS version,
                    COALESCE(wcj.text, '') AS text,
                    j.notes AS comments,
                    j.created_at::timestamptz AS created_at
             FROM journals j
             INNER JOIN wiki_content_journals wcj ON wcj.id = j.data_id
             INNER JOIN wiki_contents wc ON wc.id = j.journable_id
             WHERE j.journable_type = 'WikiContent'
             ORDER BY wc.page_id ASC, j.version ASC, j.id ASC",
        )
        .fetch_all(&mut **tx)
        .await?;
        wiki_revisions.extend(rows);
    } else if profile.has_wiki_content_versions {
        let data_expr = if profile.has_col("wiki_content_versions", "data") {
            "COALESCE(convert_from(data::bytea, 'UTF8'), '')"
        } else if profile.has_col("wiki_content_versions", "text") {
            "COALESCE(text, '')"
        } else {
            "''::text"
        };
        let ver_expr = if profile.has_col("wiki_content_versions", "version") {
            "GREATEST(COALESCE(version, 1), 1)::int4"
        } else {
            "1::int4"
        };
        let comments_expr = if profile.has_col("wiki_content_versions", "comments") {
            "comments"
        } else {
            "NULL::text"
        };
        let sql = format!(
            "SELECT page_id, COALESCE(author_id, 1) AS author_id, {ver_expr} AS version,
                    {data_expr} AS text, {comments_expr} AS comments,
                    updated_at::timestamptz AS created_at
             FROM wiki_content_versions
             ORDER BY page_id ASC, version ASC, id ASC"
        );
        let rows: Vec<LegacyWikiRevisionRow> = sqlx::query_as(&sql).fetch_all(&mut **tx).await?;
        wiki_revisions.extend(rows);
    }

    let wiki_redirects: Vec<LegacyWikiRedirectRow> = if profile.has_table("wiki_redirects") {
        sqlx::query_as(
            "SELECT wiki_id, title, redirects_to, created_at::timestamptz AS created_at
             FROM wiki_redirects ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    // v3 Time & Costs snapshot
    let costs_currency_raw: Option<String> = if profile.has_table("settings") {
        sqlx::query_scalar(
            "SELECT value FROM settings WHERE name = 'costs_currency' ORDER BY id DESC LIMIT 1",
        )
        .fetch_optional(&mut **tx)
        .await?
        .flatten()
    } else {
        None
    };
    let costs_currency = normalize_currency(costs_currency_raw.as_deref());

    let time_entry_activities: Vec<LegacyTimeActivityRow> = if profile.has_table("enumerations") {
        let proj_expr = if profile.has_col("enumerations", "project_id") {
            "project_id"
        } else {
            "NULL::bigint"
        };
        let created_expr = if profile.has_col("enumerations", "created_at") {
            "created_at::timestamptz"
        } else {
            "NOW()"
        };
        let updated_expr = if profile.has_col("enumerations", "updated_at") {
            "updated_at::timestamptz"
        } else {
            "NOW()"
        };
        let sql = format!(
            "SELECT id, name, COALESCE(position, 1) AS position,
                    COALESCE(is_default, FALSE) AS is_default,
                    COALESCE(active, TRUE) AS active,
                    {proj_expr} AS project_id,
                    {created_expr} AS created_at,
                    {updated_expr} AS updated_at
             FROM enumerations
             WHERE type = 'TimeEntryActivity'
             ORDER BY position ASC, id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let project_time_entry_activities: Vec<LegacyProjectTimeActivityRow> =
        if profile.has_table("time_entry_activities_projects") {
            sqlx::query_as(
                "SELECT project_id, activity_id, COALESCE(active, TRUE) AS active
                 FROM time_entry_activities_projects ORDER BY id ASC",
            )
            .fetch_all(&mut **tx)
            .await?
        } else {
            Vec::new()
        };

    let cost_types: Vec<LegacyCostTypeRow> = if profile.has_table("cost_types") {
        let del_expr = if profile.has_col("cost_types", "deleted_at") {
            "deleted_at::timestamptz"
        } else {
            "NULL::timestamptz"
        };
        let def_expr = if profile.has_col("cost_types", "default") {
            "COALESCE(\"default\", FALSE)"
        } else {
            "FALSE"
        };
        let sql = format!(
            "SELECT id, name, unit, unit_plural, {def_expr} AS is_default, {del_expr} AS deleted_at
             FROM cost_types ORDER BY id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let rates: Vec<LegacyRateRow> = if profile.has_table("rates") {
        sqlx::query_as(
            "SELECT valid_from, rate::float8 AS rate, type AS rate_type, project_id, user_id, cost_type_id
             FROM rates ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let time_entries: Vec<LegacyTimeEntryRow> = if profile.has_table("time_entries") {
        let wp_expr = if profile.time_entries_has_wp_id && profile.time_entries_has_entity {
            "COALESCE(work_package_id, CASE WHEN entity_type = 'WorkPackage' THEN entity_id ELSE NULL END)"
        } else if profile.time_entries_has_wp_id {
            "work_package_id"
        } else if profile.time_entries_has_entity {
            "CASE WHEN entity_type = 'WorkPackage' THEN entity_id ELSE NULL END"
        } else {
            "NULL::bigint"
        };
        let logged_by_expr = if profile.has_col("time_entries", "logged_by_id") {
            "logged_by_id"
        } else {
            "NULL::bigint"
        };
        let ongoing_expr = if profile.has_col("time_entries", "ongoing") {
            "COALESCE(ongoing, FALSE)"
        } else {
            "FALSE"
        };
        let (start_min_expr, start_ts_expr) = if profile.has_col("time_entries", "start_time") {
            if profile.time_entries_start_time_is_int {
                ("start_time::int4", "NULL::timestamptz")
            } else {
                ("NULL::int4", "start_time::timestamptz")
            }
        } else {
            ("NULL::int4", "NULL::timestamptz")
        };
        let tz_expr = if profile.has_col("time_entries", "time_zone") {
            "time_zone"
        } else {
            "NULL::text"
        };
        let ovr_expr = if profile.has_col("time_entries", "overridden_costs") {
            "overridden_costs::float8"
        } else {
            "NULL::float8"
        };
        let sql = format!(
            "SELECT id, project_id, {wp_expr} AS wp_id, user_id, {logged_by_expr} AS logged_by_id,
                    activity_id, hours::float8 AS hours, comments, spent_on,
                    {start_min_expr} AS start_time_min, {start_ts_expr} AS start_time_ts,
                    {tz_expr} AS time_zone, {ongoing_expr} AS ongoing,
                    {ovr_expr} AS overridden_costs,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM time_entries ORDER BY id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    let cost_entries: Vec<LegacyCostEntryRow> = if profile.has_table("cost_entries") {
        let wp_expr = if profile.cost_entries_has_wp_id && profile.cost_entries_has_entity {
            "COALESCE(work_package_id, CASE WHEN entity_type = 'WorkPackage' THEN entity_id ELSE NULL END)"
        } else if profile.cost_entries_has_wp_id {
            "work_package_id"
        } else if profile.cost_entries_has_entity {
            "CASE WHEN entity_type = 'WorkPackage' THEN entity_id ELSE NULL END"
        } else {
            "NULL::bigint"
        };
        let logged_by_expr = if profile.has_col("cost_entries", "logged_by_id") {
            "logged_by_id"
        } else {
            "NULL::bigint"
        };
        let ovr_expr = if profile.has_col("cost_entries", "overridden_costs") {
            "overridden_costs::float8"
        } else {
            "NULL::float8"
        };
        let sql = format!(
            "SELECT project_id, {wp_expr} AS wp_id, user_id, {logged_by_expr} AS logged_by_id,
                    cost_type_id, units::float8 AS units, spent_on, comments,
                    {ovr_expr} AS overridden_costs,
                    created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
             FROM cost_entries ORDER BY id ASC"
        );
        sqlx::query_as(&sql).fetch_all(&mut **tx).await?
    } else {
        Vec::new()
    };

    // v3 Dashboard Grids & Widgets
    let dashboard_grids: Vec<LegacyDashboardGridRow> = if profile.has_table("grids") {
        sqlx::query_as(
            "SELECT id, type AS grid_type, project_id, user_id, name, options,
                    COALESCE(column_count, 4) AS column_count,
                    COALESCE(row_count, 6) AS row_count,
                    created_at::timestamptz AS created_at,
                    updated_at::timestamptz AS updated_at
             FROM grids
             WHERE type IN ('Grids::MyPage', 'Grids::Overview')
             ORDER BY id ASC",
        )
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };

    let dashboard_widgets: Vec<LegacyDashboardWidgetRow> =
        if profile.has_table("grid_widgets") && profile.has_table("grids") {
            sqlx::query_as(
                "SELECT gw.grid_id, gw.start_row, gw.end_row, gw.start_column, gw.end_column,
                        gw.identifier, gw.options
                 FROM grid_widgets gw
                 INNER JOIN grids g ON g.id = gw.grid_id
                 WHERE g.type IN ('Grids::MyPage', 'Grids::Overview')
                 ORDER BY gw.grid_id ASC, gw.start_row ASC, gw.start_column ASC, gw.id ASC",
            )
            .fetch_all(&mut **tx)
            .await?
        } else {
            Vec::new()
        };

    Ok(SourceSnapshot {
        users,
        groups,
        passwords_by_user,
        auth_providers,
        ldap_sources,
        auth_links,
        group_users,
        roles,
        role_permissions,
        projects,
        enabled_modules,
        members,
        member_roles,
        types,
        statuses,
        priorities,
        categories,
        versions,
        workflows,
        custom_fields,
        custom_options,
        custom_fields_projects,
        custom_fields_types,
        custom_values,
        work_packages,
        relations,
        journals,
        customizable_journals,
        attachable_journals,
        attachments,
        watchers,
        queries,
        working_days_raw,
        week_days_active,
        non_working_days,
        sprints,
        version_settings,
        board_grids,
        board_widgets,
        ordered_work_packages,
        wikis,
        wiki_pages,
        wiki_contents,
        wiki_revisions,
        wiki_redirects,
        costs_currency,
        time_entry_activities,
        project_time_entry_activities,
        cost_types,
        rates,
        time_entries,
        cost_entries,
        dashboard_grids,
        dashboard_widgets,
    })
}

async fn execute_target_ingestion(
    tx: &mut Transaction<'_, Postgres>,
    cfg: &MigrateConfig,
    _profile: &SchemaProfile,
    src: &SourceSnapshot,
    report: &mut MigrationReport,
    created_files: &mut Vec<PathBuf>,
) -> anyhow::Result<()> {
    let org_id = cfg.org_id;

    // 0. Ensure target organization exists
    let org_slug = if org_id == 1 {
        "default".to_string()
    } else {
        format!("org-{org_id}")
    };
    let org_name = if org_id == 1 {
        "Default Organization".to_string()
    } else {
        format!("Organization {org_id}")
    };
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, is_default)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(org_id)
    .bind(&org_slug)
    .bind(&org_name)
    .bind(org_id == 1)
    .execute(&mut **tx)
    .await?;

    // 0b. Working Days & Non-Working Days (v2)
    let mut wd_migrated = 0_i64;
    let mut parsed_weekdays: Option<Vec<u8>> = None;
    if let Some(ref raw_wd) = src.working_days_raw {
        parsed_weekdays = Some(parse_legacy_working_days(raw_wd)?);
    } else if let Some(ref active_days) = src.week_days_active {
        let mut days: Vec<u8> = active_days
            .iter()
            .filter_map(|&d| (1..=7).contains(&d).then_some(d as u8))
            .collect();
        days.sort_unstable();
        days.dedup();
        if !days.is_empty() {
            parsed_weekdays = Some(days);
        }
    }
    if let Some(days) = parsed_weekdays {
        let has = |d: u8| days.contains(&d);
        sqlx::query(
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
                 updated_at = NOW()",
        )
        .bind(org_id)
        .bind(has(1))
        .bind(has(2))
        .bind(has(3))
        .bind(has(4))
        .bind(has(5))
        .bind(has(6))
        .bind(has(7))
        .execute(&mut **tx)
        .await?;
        wd_migrated = 1;
    }

    let mut nwd_rows: Vec<&LegacyNonWorkingDayRow> = Vec::new();
    let mut seen_nwd_dates = HashSet::new();
    for nwd in &src.non_working_days {
        if !nwd.name.trim().is_empty() && seen_nwd_dates.insert(nwd.date) {
            nwd_rows.push(nwd);
        }
    }
    let nwd_ids = alloc_ids(tx, "non_working_days", nwd_rows.len()).await?;
    for (chunk, chunk_ids) in nwd_rows.chunks(BATCH_SIZE).zip(nwd_ids.chunks(BATCH_SIZE)) {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|r| r.name.trim().to_string()).collect();
        let dates: Vec<NaiveDate> = chunk.iter().map(|r| r.date).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.updated_at).collect();
        sqlx::query(
            "INSERT INTO non_working_days (id, org_id, name, date, created_at, updated_at)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::date[], $5::timestamptz[], $6::timestamptz[])
             ON CONFLICT (org_id, date) DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&dates)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Check WP ID collisions up front
    if !src.work_packages.is_empty() {
        let wp_ids: Vec<i64> = src.work_packages.iter().map(|w| w.id).collect();
        let existing_conflicts: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM work_packages WHERE id = ANY($1) ORDER BY id ASC",
        )
        .bind(&wp_ids)
        .fetch_all(&mut **tx)
        .await?;
        if !existing_conflicts.is_empty() {
            bail!(
                "Target work_packages already contains conflicting ID(s): {:?}. Migrate into a clean database or fresh target.",
                existing_conflicts
            );
        }
    }

    // 1. Users & Credentials (id_map)
    let existing_users: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, LOWER(login) FROM users WHERE org_id = $1",
    )
    .bind(org_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut existing_target_users: HashMap<String, i64> =
        existing_users.into_iter().map(|(id, l)| (l, id)).collect();
    let mut seen_logins: HashSet<String> = existing_target_users.keys().cloned().collect();

    let mut user_id_map: HashMap<i64, i64> = HashMap::new();
    let mut user_login_by_legacy_id: HashMap<i64, String> = HashMap::new();
    let mut users_to_insert = Vec::new();
    let mut reused_existing_users = 0_i64;
    for u in &src.users {
        let mut login = if u.user_type == "User" && !u.login.trim().is_empty() {
            u.login.trim().to_ascii_lowercase()
        } else {
            format!("deleted_user_{}", u.id)
        };
        if let Some(existing_id) = existing_target_users.remove(&login) {
            user_id_map.insert(u.id, existing_id);
            user_login_by_legacy_id.insert(u.id, login);
            reused_existing_users += 1;
            continue;
        }
        if seen_logins.contains(&login) {
            let base = login.clone();
            let mut candidate = format!("{base}_{}", u.id);
            let mut suffix = 1_usize;
            while seen_logins.contains(&candidate) {
                candidate = format!("{base}_{}_{}", u.id, suffix);
                suffix += 1;
            }
            report.warnings.push(format!(
                "Legacy user id={} login '{}' collided with another login; disambiguated to '{}'",
                u.id, u.login, candidate
            ));
            login = candidate;
        }
        seen_logins.insert(login.clone());
        user_login_by_legacy_id.insert(u.id, login.clone());
        users_to_insert.push((u, login));
    }

    let new_user_ids = alloc_ids(tx, "users", users_to_insert.len()).await?;
    for (idx, (u, _login)) in users_to_insert.iter().enumerate() {
        let tid = new_user_ids[idx];
        user_id_map.insert(u.id, tid);
    }

    for (chunk_rows, chunk_ids) in users_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_user_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk_rows.len()];
        let logins: Vec<String> = chunk_rows.iter().map(|(_, l)| l.clone()).collect();
        let firstnames: Vec<String> = chunk_rows.iter().map(|(u, _)| u.firstname.clone()).collect();
        let lastnames: Vec<String> = chunk_rows.iter().map(|(u, _)| u.lastname.clone()).collect();
        let mails: Vec<String> = chunk_rows.iter().map(|(u, _)| u.mail.clone()).collect();
        let admins: Vec<bool> = chunk_rows.iter().map(|(u, _)| u.admin).collect();
        let statuses: Vec<&str> = chunk_rows
            .iter()
            .map(|(u, _)| {
                if u.user_type == "User" {
                    map_user_status(u.status)
                } else {
                    "deleted"
                }
            })
            .collect();
        let langs: Vec<String> = chunk_rows.iter().map(|(u, _)| u.language.clone()).collect();
        let last_logins: Vec<Option<DateTime<Utc>>> =
            chunk_rows.iter().map(|(u, _)| u.last_login_on).collect();
        let failed_counts: Vec<i32> =
            chunk_rows.iter().map(|(u, _)| u.failed_login_count).collect();
        let last_failed: Vec<Option<DateTime<Utc>>> = chunk_rows
            .iter()
            .map(|(u, _)| u.last_failed_login_on)
            .collect();
        let first_logins: Vec<bool> = chunk_rows.iter().map(|(u, _)| u.first_login).collect();
        let force_pws: Vec<bool> = chunk_rows
            .iter()
            .map(|(u, _)| u.force_password_change)
            .collect();
        let createds: Vec<DateTime<Utc>> =
            chunk_rows.iter().map(|(u, _)| u.created_at).collect();
        let updateds: Vec<DateTime<Utc>> =
            chunk_rows.iter().map(|(u, _)| u.updated_at).collect();

        sqlx::query(
            "INSERT INTO users (
                id, org_id, login, firstname, lastname, mail, admin, status, language,
                last_login_on, failed_login_count, last_failed_login_on,
                first_login, force_password_change, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::text[], $6::text[],
                $7::boolean[], $8::text[], $9::text[], $10::timestamptz[], $11::int4[],
                $12::timestamptz[], $13::boolean[], $14::boolean[], $15::timestamptz[], $16::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&logins)
        .bind(&firstnames)
        .bind(&lastnames)
        .bind(&mails)
        .bind(&admins)
        .bind(&statuses)
        .bind(&langs)
        .bind(&last_logins)
        .bind(&failed_counts)
        .bind(&last_failed)
        .bind(&first_logins)
        .bind(&force_pws)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Credentials (bcrypt preserved; ON CONFLICT DO NOTHING preserves existing admin argon2id)
    let mut cred_rows = Vec::new();
    for (&legacy_uid, hash) in &src.passwords_by_user {
        if let Some(&target_uid) = user_id_map.get(&legacy_uid) {
            cred_rows.push((target_uid, hash.clone()));
        }
    }
    for chunk in cred_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let uids: Vec<i64> = chunk.iter().map(|(u, _)| *u).collect();
        let algos = vec!["bcrypt"; chunk.len()];
        let hashes: Vec<String> = chunk.iter().map(|(_, h)| h.clone()).collect();
        sqlx::query(
            "INSERT INTO user_credentials (org_id, user_id, algorithm, password_hash)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::text[])
             ON CONFLICT (org_id, user_id) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&uids)
        .bind(&algos)
        .bind(&hashes)
        .execute(&mut **tx)
        .await?;
    }

    // 2. Auth providers & external identities
    let existing_aps: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, slug FROM auth_providers WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut ap_by_slug: HashMap<String, i64> =
        existing_aps.into_iter().map(|(id, s)| (s, id)).collect();
    let mut ap_id_map: HashMap<i64, i64> = HashMap::new();
    let mut ldap_id_map: HashMap<i64, i64> = HashMap::new();

    struct PendingAp {
        is_ldap: bool,
        legacy_id: i64,
        provider_type: &'static str,
        slug: String,
        display_name: String,
        enabled: bool,
        limit_self_reg: bool,
        options: Value,
        creator_id: Option<i64>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }

    let mut aps_to_insert = Vec::new();
    for ap in &src.auth_providers {
        if let Some(&eid) = ap_by_slug.get(&ap.slug) {
            ap_id_map.insert(ap.id, eid);
            continue;
        }
        let ptype = match ap.provider_type.as_str() {
            "Saml::Provider" | "saml" => "saml",
            _ => "oidc",
        };
        let mut opts = ap.options.clone();
        if ptype == "oidc" {
            if let Value::Object(ref mut m) = opts {
                if !m.contains_key("issuer_url") {
                    if let Some(v) = m.get("issuer").or_else(|| m.get("host")).cloned() {
                        m.insert("issuer_url".into(), v);
                    }
                }
                if !m.contains_key("client_id") {
                    if let Some(v) = m.get("identifier").cloned() {
                        m.insert("client_id".into(), v);
                    }
                }
                if !m.contains_key("client_secret") {
                    if let Some(v) = m.get("secret").cloned() {
                        m.insert("client_secret".into(), v);
                    }
                }
            }
        }
        aps_to_insert.push(PendingAp {
            is_ldap: false,
            legacy_id: ap.id,
            provider_type: ptype,
            slug: ap.slug.clone(),
            display_name: ap.display_name.clone(),
            enabled: ap.available,
            limit_self_reg: ap.limit_self_registration,
            options: opts,
            creator_id: ap.creator_id.and_then(|cid| user_id_map.get(&cid).copied()),
            created_at: ap.created_at,
            updated_at: ap.updated_at,
        });
    }

    for l in &src.ldap_sources {
        let slug = format!("ldap-{}", l.id);
        if let Some(&eid) = ap_by_slug.get(&slug) {
            ldap_id_map.insert(l.id, eid);
            continue;
        }
        let tls_mode = match l.tls_mode {
            1 => "start_tls",
            2 => "ldaps",
            _ => "plain",
        };
        let opts = json!({
            "host": l.host,
            "port": l.port,
            "tls_mode": tls_mode,
            "verify_peer": l.verify_peer,
            "tls_certificate_pem": l.tls_certificate_string,
            "bind_dn": l.account,
            "account_password": l.account_password,
            "base_dn": l.base_dn,
            "user_filter": l.filter_string.clone().unwrap_or_else(|| "(uid={login})".to_string()),
            "attr_login": l.attr_login.clone().unwrap_or_else(|| "uid".to_string()),
            "attr_firstname": l.attr_firstname.clone().unwrap_or_else(|| "givenName".to_string()),
            "attr_lastname": l.attr_lastname.clone().unwrap_or_else(|| "sn".to_string()),
            "attr_mail": l.attr_mail.clone().unwrap_or_else(|| "mail".to_string()),
            "onthefly_register": l.onthefly_register,
        });
        aps_to_insert.push(PendingAp {
            is_ldap: true,
            legacy_id: l.id,
            provider_type: "ldap",
            slug,
            display_name: l.name.clone(),
            enabled: true,
            limit_self_reg: !l.onthefly_register,
            options: opts,
            creator_id: None,
            created_at: l.created_at,
            updated_at: l.updated_at,
        });
    }

    let new_ap_ids = alloc_ids(tx, "auth_providers", aps_to_insert.len()).await?;
    for (idx, ap) in aps_to_insert.iter().enumerate() {
        let tid = new_ap_ids[idx];
        ap_by_slug.insert(ap.slug.clone(), tid);
        if ap.is_ldap {
            ldap_id_map.insert(ap.legacy_id, tid);
        } else {
            ap_id_map.insert(ap.legacy_id, tid);
        }
    }
    for (chunk, chunk_ids) in aps_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_ap_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let ptypes: Vec<&str> = chunk.iter().map(|a| a.provider_type).collect();
        let slugs: Vec<String> = chunk.iter().map(|a| a.slug.clone()).collect();
        let names: Vec<String> = chunk.iter().map(|a| a.display_name.clone()).collect();
        let enableds: Vec<bool> = chunk.iter().map(|a| a.enabled).collect();
        let limits: Vec<bool> = chunk.iter().map(|a| a.limit_self_reg).collect();
        let opts: Vec<Value> = chunk.iter().map(|a| a.options.clone()).collect();
        let creators: Vec<Option<i64>> = chunk.iter().map(|a| a.creator_id).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|a| a.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|a| a.updated_at).collect();

        sqlx::query(
            "INSERT INTO auth_providers (
                id, org_id, provider_type, slug, display_name, enabled,
                limit_self_registration, options, creator_id, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::text[],
                $6::boolean[], $7::boolean[], $8::jsonb[], $9::bigint[],
                $10::timestamptz[], $11::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&ptypes)
        .bind(&slugs)
        .bind(&names)
        .bind(&enableds)
        .bind(&limits)
        .bind(&opts)
        .bind(&creators)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // External identities (Source 1: links, Source 2: identity_url, Source 3: ldap_auth_source_id)
    let mut ext_rows: Vec<(i64, i64, String)> = Vec::new();
    let mut seen_ext_pairs: HashSet<(i64, i64)> = HashSet::new();
    for (uid, ap_id, sub) in &src.auth_links {
        if let (Some(&t_uid), Some(&t_ap)) = (user_id_map.get(uid), ap_id_map.get(ap_id)) {
            if seen_ext_pairs.insert((t_uid, t_ap)) {
                ext_rows.push((t_uid, t_ap, sub.clone()));
            }
        }
    }
    for u in &src.users {
        let Some(&t_uid) = user_id_map.get(&u.id) else {
            continue;
        };
        if let Some(ref iurl) = u.identity_url {
            if let Some((slug, sub)) = iurl.split_once(':') {
                if let Some(&t_ap) = ap_by_slug.get(slug.trim()) {
                    let sub_t = sub.trim();
                    if !sub_t.is_empty() && seen_ext_pairs.insert((t_uid, t_ap)) {
                        ext_rows.push((t_uid, t_ap, sub_t.to_string()));
                    }
                }
            }
        }
        if let Some(ldap_id) = u.ldap_auth_source_id {
            if let Some(&t_ap) = ldap_id_map.get(&ldap_id) {
                if let Some(login) = user_login_by_legacy_id.get(&u.id) {
                    if seen_ext_pairs.insert((t_uid, t_ap)) {
                        ext_rows.push((t_uid, t_ap, login.clone()));
                    }
                }
            }
        }
    }
    for chunk in ext_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let uids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let apids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let subs: Vec<String> = chunk.iter().map(|r| r.2.clone()).collect();
        sqlx::query(
            "INSERT INTO external_identities (org_id, user_id, auth_provider_id, external_subject)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::text[])
             ON CONFLICT DO NOTHING",
        )
        .bind(&orgs)
        .bind(&uids)
        .bind(&apids)
        .bind(&subs)
        .execute(&mut **tx)
        .await?;
    }

    // 3. Groups & Group Members
    let existing_groups: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, LOWER(name) FROM groups WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut group_by_name: HashMap<String, i64> =
        existing_groups.into_iter().map(|(id, n)| (n, id)).collect();
    let mut group_id_map: HashMap<i64, i64> = HashMap::new();
    let mut groups_to_insert = Vec::new();
    for g in &src.groups {
        let name = if !g.lastname.trim().is_empty() {
            g.lastname.trim().to_string()
        } else if !g.login.trim().is_empty() {
            g.login.trim().to_string()
        } else {
            format!("group_{}", g.id)
        };
        if let Some(&eid) = group_by_name.get(&name.to_ascii_lowercase()) {
            group_id_map.insert(g.id, eid);
        } else {
            groups_to_insert.push((g, name));
        }
    }
    let new_group_ids = alloc_ids(tx, "groups", groups_to_insert.len()).await?;
    for (idx, (g, name)) in groups_to_insert.iter().enumerate() {
        let tid = new_group_ids[idx];
        group_id_map.insert(g.id, tid);
        group_by_name.insert(name.to_ascii_lowercase(), tid);
    }
    for (chunk, chunk_ids) in groups_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_group_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|(_, n)| n.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|(g, _)| g.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|(g, _)| g.updated_at).collect();
        sqlx::query(
            "INSERT INTO groups (id, org_id, name, created_at, updated_at)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::timestamptz[], $5::timestamptz[])",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut gm_rows = Vec::new();
    for (gid, uid) in &src.group_users {
        if let (Some(&t_gid), Some(&t_uid)) = (group_id_map.get(gid), user_id_map.get(uid)) {
            gm_rows.push((t_gid, t_uid));
        }
    }
    for chunk in gm_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let gids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let uids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        sqlx::query(
            "INSERT INTO group_members (org_id, group_id, user_id)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[])
             ON CONFLICT (group_id, user_id) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&gids)
        .bind(&uids)
        .execute(&mut **tx)
        .await?;
    }

    // 4. Roles & Permissions (match builtin 1/2 or LOWER(name), insert others)
    let existing_roles: Vec<(i64, String, i32)> =
        sqlx::query_as("SELECT id, LOWER(name), builtin FROM roles WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut role_by_builtin: HashMap<i32, i64> = HashMap::new();
    let mut role_by_name: HashMap<String, i64> = HashMap::new();
    for (id, name, builtin) in existing_roles {
        if builtin == 1 || builtin == 2 {
            role_by_builtin.insert(builtin, id);
        }
        role_by_name.insert(name, id);
    }

    let mut role_id_map: HashMap<i64, i64> = HashMap::new();
    let mut roles_to_insert = Vec::new();
    for r in &src.roles {
        let Some(rtype) = map_role_type(r.role_type.as_deref()) else {
            continue;
        };
        if r.builtin == 1 || r.builtin == 2 {
            if let Some(&eid) = role_by_builtin.get(&r.builtin) {
                role_id_map.insert(r.id, eid);
                continue;
            }
        }
        if let Some(&eid) = role_by_name.get(&r.name.trim().to_ascii_lowercase()) {
            role_id_map.insert(r.id, eid);
            continue;
        }
        roles_to_insert.push((
            r.id,
            r.name.clone(),
            rtype,
            r.builtin,
            r.position,
            r.created_at,
            r.updated_at,
        ));
    }
    let new_role_ids = alloc_ids(tx, "roles", roles_to_insert.len()).await?;
    for (idx, r) in roles_to_insert.iter().enumerate() {
        let tid = new_role_ids[idx];
        role_id_map.insert(r.0, tid);
        role_by_name.insert(r.1.trim().to_ascii_lowercase(), tid);
    }
    for (chunk, chunk_ids) in roles_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_role_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|r| r.1.clone()).collect();
        let types: Vec<&str> = chunk.iter().map(|r| r.2).collect();
        let builtins: Vec<i32> = chunk.iter().map(|r| r.3).collect();
        let positions: Vec<i32> = chunk.iter().map(|r| r.4).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.5).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.6).collect();
        sqlx::query(
            "INSERT INTO roles (id, org_id, name, role_type, builtin, position, created_at, updated_at)
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::int4[],
                $6::int4[], $7::timestamptz[], $8::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&types)
        .bind(&builtins)
        .bind(&positions)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut perms_by_role: HashMap<i64, HashSet<&'static str>> = HashMap::new();
    let mut mapped_source_perms = 0_i64;
    let mut dropped_oos_perms = 0_i64;
    for (rid, perm) in &src.role_permissions {
        let Some(&t_rid) = role_id_map.get(rid) else {
            dropped_oos_perms += 1;
            continue;
        };
        if let Some(mapped) = map_legacy_permission(perm) {
            perms_by_role.entry(t_rid).or_default().insert(mapped);
            mapped_source_perms += 1;
        } else {
            dropped_oos_perms += 1;
        }
    }
    // Ensure roles with save_queries or manage_public_queries also hold view_queries
    for set in perms_by_role.values_mut() {
        if set.contains("save_queries") || set.contains("manage_public_queries") {
            set.insert("view_queries");
        }
    }
    let mut rp_rows: Vec<(i64, &'static str)> = Vec::new();
    for (t_rid, set) in perms_by_role {
        for p in set {
            rp_rows.push((t_rid, p));
        }
    }
    for chunk in rp_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let rids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let perms: Vec<&str> = chunk.iter().map(|r| r.1).collect();
        sqlx::query(
            "INSERT INTO role_permissions (org_id, role_id, permission)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::text[])
             ON CONFLICT (role_id, permission) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&rids)
        .bind(&perms)
        .execute(&mut **tx)
        .await?;
    }

    // 5. Types, Statuses, Priorities
    let existing_types: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, LOWER(name) FROM wp_types WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut type_by_name: HashMap<String, i64> =
        existing_types.into_iter().map(|(id, n)| (n, id)).collect();
    let mut type_id_map: HashMap<i64, i64> = HashMap::new();
    let mut types_to_insert = Vec::new();
    for t in &src.types {
        if let Some(&eid) = type_by_name.get(&t.name.trim().to_ascii_lowercase()) {
            type_id_map.insert(t.id, eid);
        } else {
            types_to_insert.push(t);
        }
    }
    let new_type_ids = alloc_ids(tx, "wp_types", types_to_insert.len()).await?;
    for (idx, t) in types_to_insert.iter().enumerate() {
        let tid = new_type_ids[idx];
        type_id_map.insert(t.id, tid);
        type_by_name.insert(t.name.trim().to_ascii_lowercase(), tid);
    }
    for (chunk, chunk_ids) in types_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_type_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|t| t.name.clone()).collect();
        let colors: Vec<String> = chunk.iter().map(|t| t.color.clone()).collect();
        let positions: Vec<i32> = chunk.iter().map(|t| t.position).collect();
        let defaults: Vec<bool> = chunk.iter().map(|t| t.is_default).collect();
        let milestones: Vec<bool> = chunk.iter().map(|t| t.is_milestone).collect();
        let roadmaps: Vec<bool> = chunk.iter().map(|t| t.is_in_roadmap).collect();
        let standards: Vec<bool> = chunk.iter().map(|t| t.is_standard).collect();
        let descs: Vec<Option<String>> = chunk.iter().map(|t| t.description.clone()).collect();
        let attr_groups: Vec<Value> = chunk
            .iter()
            .map(|t| match t.attribute_groups.as_deref().map(str::trim) {
                Some(s) if !s.is_empty() => {
                    let parsed = parse_serialized_options(Some(s));
                    if parsed == json!({}) && !s.starts_with('{') {
                        json!([])
                    } else {
                        parsed
                    }
                }
                _ => json!([]),
            })
            .collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|t| t.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|t| t.updated_at).collect();

        sqlx::query(
            "INSERT INTO wp_types (
                id, org_id, name, color, position, is_default, is_milestone,
                is_in_roadmap, is_standard, description, attribute_groups, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::int4[],
                $6::boolean[], $7::boolean[], $8::boolean[], $9::boolean[], $10::text[],
                $11::jsonb[], $12::timestamptz[], $13::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&colors)
        .bind(&positions)
        .bind(&defaults)
        .bind(&milestones)
        .bind(&roadmaps)
        .bind(&standards)
        .bind(&descs)
        .bind(&attr_groups)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let existing_statuses: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, LOWER(name) FROM wp_statuses WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut status_by_name: HashMap<String, i64> =
        existing_statuses.into_iter().map(|(id, n)| (n, id)).collect();
    let mut status_id_map: HashMap<i64, i64> = HashMap::new();
    let mut statuses_to_insert = Vec::new();
    for s in &src.statuses {
        if let Some(&eid) = status_by_name.get(&s.name.trim().to_ascii_lowercase()) {
            status_id_map.insert(s.id, eid);
        } else {
            statuses_to_insert.push(s);
        }
    }
    let new_status_ids = alloc_ids(tx, "wp_statuses", statuses_to_insert.len()).await?;
    for (idx, s) in statuses_to_insert.iter().enumerate() {
        let tid = new_status_ids[idx];
        status_id_map.insert(s.id, tid);
        status_by_name.insert(s.name.trim().to_ascii_lowercase(), tid);
    }
    for (chunk, chunk_ids) in statuses_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_status_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|s| s.name.clone()).collect();
        let colors: Vec<String> = chunk.iter().map(|s| s.color.clone()).collect();
        let positions: Vec<i32> = chunk.iter().map(|s| s.position).collect();
        let defaults: Vec<bool> = chunk.iter().map(|s| s.is_default).collect();
        let closeds: Vec<bool> = chunk.iter().map(|s| s.is_closed).collect();
        let readonlys: Vec<bool> = chunk.iter().map(|s| s.is_readonly).collect();
        let excludeds: Vec<bool> = chunk.iter().map(|s| s.excluded_from_totals).collect();
        let done_ratios: Vec<i32> = chunk
            .iter()
            .map(|s| s.default_done_ratio.clamp(0, 100))
            .collect();
        let categories: Vec<&str> = chunk
            .iter()
            .map(|s| match s.category.as_deref() {
                Some("to_do") => "to_do",
                Some("in_progress") => "in_progress",
                Some("closed") => "closed",
                _ if s.is_closed => "closed",
                _ if s.default_done_ratio == 0 => "to_do",
                _ => "in_progress",
            })
            .collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|s| s.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|s| s.updated_at).collect();

        sqlx::query(
            "INSERT INTO wp_statuses (
                id, org_id, name, color, position, is_default, is_closed, is_readonly,
                excluded_from_totals, default_done_ratio, category, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::int4[],
                $6::boolean[], $7::boolean[], $8::boolean[], $9::boolean[], $10::int4[],
                $11::text[], $12::timestamptz[], $13::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&colors)
        .bind(&positions)
        .bind(&defaults)
        .bind(&closeds)
        .bind(&readonlys)
        .bind(&excludeds)
        .bind(&done_ratios)
        .bind(&categories)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let existing_priorities: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, LOWER(name) FROM priorities WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut prio_by_name: HashMap<String, i64> =
        existing_priorities.into_iter().map(|(id, n)| (n, id)).collect();
    let mut priority_id_map: HashMap<i64, i64> = HashMap::new();
    let mut prios_to_insert = Vec::new();
    for p in &src.priorities {
        if let Some(&eid) = prio_by_name.get(&p.name.trim().to_ascii_lowercase()) {
            priority_id_map.insert(p.id, eid);
        } else {
            prios_to_insert.push(p);
        }
    }
    let new_prio_ids = alloc_ids(tx, "priorities", prios_to_insert.len()).await?;
    for (idx, p) in prios_to_insert.iter().enumerate() {
        let tid = new_prio_ids[idx];
        priority_id_map.insert(p.id, tid);
        prio_by_name.insert(p.name.trim().to_ascii_lowercase(), tid);
    }
    for (chunk, chunk_ids) in prios_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_prio_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|p| p.name.clone()).collect();
        let colors: Vec<String> = chunk.iter().map(|p| p.color.clone()).collect();
        let positions: Vec<i32> = chunk.iter().map(|p| p.position).collect();
        let defaults: Vec<bool> = chunk.iter().map(|p| p.is_default).collect();
        let actives: Vec<bool> = chunk.iter().map(|p| p.active).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|p| p.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|p| p.updated_at).collect();
        sqlx::query(
            "INSERT INTO priorities (
                id, org_id, name, color, position, is_default, active, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::int4[],
                $6::boolean[], $7::boolean[], $8::timestamptz[], $9::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&colors)
        .bind(&positions)
        .bind(&defaults)
        .bind(&actives)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // 6. Custom Fields & Options (before Projects so projects.custom_data can be populated cleanly)
    let existing_cfs: Vec<(i64, String, String, String, bool)> = sqlx::query_as(
        "SELECT id, customized_type, field_key, field_format, multi_value
         FROM custom_fields WHERE org_id = $1",
    )
    .bind(org_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut used_keys_by_type: HashMap<String, HashSet<String>> = HashMap::new();
    let mut existing_cf_lookup: HashMap<(String, String), (i64, String, bool)> = HashMap::new();
    for (id, ctype, fkey, fmt, mv) in existing_cfs {
        used_keys_by_type
            .entry(ctype.clone())
            .or_default()
            .insert(fkey.clone());
        existing_cf_lookup.insert((ctype, fkey), (id, fmt, mv));
    }

    let mut cf_id_map: HashMap<i64, i64> = HashMap::new();
    let mut cf_meta_by_legacy_id: HashMap<i64, CustomFieldMeta> = HashMap::new();
    let mut cfs_to_insert = Vec::new();
    for cf in &src.custom_fields {
        let ctype = match cf.raw_type.as_str() {
            "ProjectCustomField" | "Project" => "Project",
            "UserCustomField" | "User" => "User",
            "GroupCustomField" | "Group" => "Group",
            "VersionCustomField" | "Version" => "Version",
            "TimeEntryCustomField" | "TimeEntry" => "TimeEntry",
            _ => "WorkPackage",
        }
        .to_string();
        let fmt = map_field_format(&cf.field_format).to_string();
        let used = used_keys_by_type.entry(ctype.clone()).or_default();
        let field_key = derive_field_key(&cf.name, cf.id, used);
        if let Some((eid, efmt, emv)) = existing_cf_lookup.get(&(ctype.clone(), field_key.clone())) {
            cf_id_map.insert(cf.id, *eid);
            cf_meta_by_legacy_id.insert(
                cf.id,
                CustomFieldMeta {
                    legacy_id: cf.id,
                    target_id: *eid,
                    customized_type: ctype,
                    field_key,
                    field_format: efmt.clone(),
                    multi_value: *emv,
                },
            );
            continue;
        }
        cfs_to_insert.push((cf, ctype, field_key, fmt));
    }

    let new_cf_ids = alloc_ids(tx, "custom_fields", cfs_to_insert.len()).await?;
    for (idx, (cf, ctype, field_key, fmt)) in cfs_to_insert.iter().enumerate() {
        let tid = new_cf_ids[idx];
        cf_id_map.insert(cf.id, tid);
        cf_meta_by_legacy_id.insert(
            cf.id,
            CustomFieldMeta {
                legacy_id: cf.id,
                target_id: tid,
                customized_type: ctype.clone(),
                field_key: field_key.clone(),
                field_format: fmt.clone(),
                multi_value: cf.multi_value,
            },
        );
    }

    let mut option_id_to_value: HashMap<i64, String> = HashMap::new();
    for (opt_id, _cf_id, val, _pos, _def, _created) in &src.custom_options {
        option_id_to_value.insert(*opt_id, val.clone());
    }

    for (chunk, chunk_ids) in cfs_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_cf_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let ctypes: Vec<String> = chunk.iter().map(|(_, ct, _, _)| ct.clone()).collect();
        let names: Vec<String> = chunk.iter().map(|(cf, _, _, _)| cf.name.clone()).collect();
        let fkeys: Vec<String> = chunk.iter().map(|(_, _, fk, _)| fk.clone()).collect();
        let fmts: Vec<String> = chunk.iter().map(|(_, _, _, fmt)| fmt.clone()).collect();
        let reqs: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.is_required).collect();
        let for_alls: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.is_for_all).collect();
        let filters: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.is_filter).collect();
        let searchables: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.searchable).collect();
        let editables: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.editable).collect();
        let mvs: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.multi_value).collect();
        let admin_onlys: Vec<bool> = chunk.iter().map(|(cf, _, _, _)| cf.admin_only).collect();
        let default_vals: Vec<Option<String>> = chunk
            .iter()
            .map(|(cf, _, _, fmt)| {
                cf.default_value.as_ref().map(|dv| {
                    if fmt == "list" {
                        dv.trim()
                            .parse::<i64>()
                            .ok()
                            .and_then(|oid| option_id_to_value.get(&oid).cloned())
                            .unwrap_or_else(|| dv.clone())
                    } else {
                        dv.clone()
                    }
                })
            })
            .collect();
        let positions: Vec<i32> = chunk.iter().map(|(cf, _, _, _)| cf.position).collect();
        let settings: Vec<Value> = chunk
            .iter()
            .map(|(cf, _, _, _)| {
                if let Some(ref s) = cf.settings_json {
                    s.clone()
                } else {
                    let mut m = Map::new();
                    if let Some(ref r) = cf.regexp {
                        m.insert("regexp".into(), json!(r));
                    }
                    if let Some(min_l) = cf.min_length {
                        m.insert("min_length".into(), json!(min_l));
                    }
                    if let Some(max_l) = cf.max_length {
                        m.insert("max_length".into(), json!(max_l));
                    }
                    if cf.content_right_to_left {
                        m.insert("content_right_to_left".into(), json!(true));
                    }
                    if cf.allow_non_open_versions {
                        m.insert("allow_non_open_versions".into(), json!(true));
                    }
                    Value::Object(m)
                }
            })
            .collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|(cf, _, _, _)| cf.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|(cf, _, _, _)| cf.updated_at).collect();

        sqlx::query(
            "INSERT INTO custom_fields (
                id, org_id, customized_type, name, field_key, field_format,
                is_required, is_for_all, is_filter, searchable, editable, multi_value,
                admin_only, default_value, position, settings, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::text[], $6::text[],
                $7::boolean[], $8::boolean[], $9::boolean[], $10::boolean[], $11::boolean[], $12::boolean[],
                $13::boolean[], $14::text[], $15::int4[], $16::jsonb[], $17::timestamptz[], $18::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&ctypes)
        .bind(&names)
        .bind(&fkeys)
        .bind(&fmts)
        .bind(&reqs)
        .bind(&for_alls)
        .bind(&filters)
        .bind(&searchables)
        .bind(&editables)
        .bind(&mvs)
        .bind(&admin_onlys)
        .bind(&default_vals)
        .bind(&positions)
        .bind(&settings)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Custom field options
    let mut opt_rows = Vec::new();
    for (_oid, cf_id, val, pos, is_def, created_at) in &src.custom_options {
        if let Some(&t_cf_id) = cf_id_map.get(cf_id) {
            opt_rows.push((t_cf_id, val.clone(), *pos, *is_def, *created_at));
        }
    }
    for chunk in opt_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let cfids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let vals: Vec<String> = chunk.iter().map(|r| r.1.clone()).collect();
        let pos: Vec<i32> = chunk.iter().map(|r| r.2).collect();
        let defs: Vec<bool> = chunk.iter().map(|r| r.3).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.4).collect();
        sqlx::query(
            "INSERT INTO custom_field_options (org_id, custom_field_id, value, position, is_default, created_at)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::int4[], $5::boolean[], $6::timestamptz[])
             ON CONFLICT (custom_field_id, value) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&cfids)
        .bind(&vals)
        .bind(&pos)
        .bind(&defs)
        .bind(&createds)
        .execute(&mut **tx)
        .await?;
    }

    // Custom field types
    let mut cft_rows = Vec::new();
    for (cf_id, type_id) in &src.custom_fields_types {
        if let (Some(&t_cf), Some(&t_type)) = (cf_id_map.get(cf_id), type_id_map.get(type_id)) {
            cft_rows.push((t_cf, t_type));
        }
    }
    for chunk in cft_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let cfids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let tids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        sqlx::query(
            "INSERT INTO custom_field_types (org_id, custom_field_id, type_id)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[])
             ON CONFLICT (custom_field_id, type_id) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&cfids)
        .bind(&tids)
        .execute(&mut **tx)
        .await?;
    }

    // Group custom values by (customized_type, customized_id)
    let mut proj_custom_vals: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    let mut wp_custom_vals: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    let mut te_custom_vals: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for (ctype, cid, cf_id, val) in &src.custom_values {
        if ctype == "Project" {
            proj_custom_vals
                .entry(*cid)
                .or_default()
                .push((*cf_id, val.clone()));
        } else if ctype == "WorkPackage" {
            wp_custom_vals
                .entry(*cid)
                .or_default()
                .push((*cf_id, val.clone()));
        } else if ctype == "TimeEntry" {
            te_custom_vals
                .entry(*cid)
                .or_default()
                .push((*cf_id, val.clone()));
        }
    }

    // 7. Projects (with ltree computed on target project IDs)
    let existing_projs: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, LOWER(identifier), path::text FROM projects WHERE org_id = $1",
    )
    .bind(org_id)
    .fetch_all(&mut **tx)
    .await?;
    let proj_by_ident: HashMap<String, (i64, String)> = existing_projs
        .into_iter()
        .map(|(id, ident, path)| (ident, (id, path)))
        .collect();
    let mut project_id_map: HashMap<i64, i64> = HashMap::new();
    let mut existing_proj_paths: HashMap<i64, String> = HashMap::new();
    let mut projects_to_insert = Vec::new();
    for p in &src.projects {
        let ident = p.identifier.trim().to_ascii_lowercase();
        if let Some((eid, epath)) = proj_by_ident.get(&ident) {
            project_id_map.insert(p.id, *eid);
            existing_proj_paths.insert(*eid, epath.clone());
        } else {
            projects_to_insert.push(p);
        }
    }
    let new_proj_ids = alloc_ids(tx, "projects", projects_to_insert.len()).await?;
    let mut new_proj_by_target_id: HashMap<i64, &LegacyProjectRow> = HashMap::new();
    for (idx, p) in projects_to_insert.iter().enumerate() {
        let tid = new_proj_ids[idx];
        project_id_map.insert(p.id, tid);
        new_proj_by_target_id.insert(tid, p);
    }

    let all_proj_nodes: Vec<(i64, Option<i64>)> = src
        .projects
        .iter()
        .map(|p| {
            let tid = project_id_map
                .get(&p.id)
                .copied()
                .with_context(|| format!("Missing target project mapping for legacy project id={}", p.id))?;
            let tparent = p.parent_id.and_then(|pid| project_id_map.get(&pid).copied());
            Ok((tid, tparent))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let (topo_proj_ids, mut proj_paths) = build_ltree_paths(&all_proj_nodes)?;
    for (eid, epath) in existing_proj_paths {
        proj_paths.insert(eid, epath);
    }

    let ordered_new_projs: Vec<&LegacyProjectRow> = topo_proj_ids
        .iter()
        .filter_map(|tid| new_proj_by_target_id.get(tid).copied())
        .collect();

    let empty_id_map = HashMap::new();
    for chunk in ordered_new_projs.chunks(BATCH_SIZE) {
        let ids: Vec<i64> = chunk
            .iter()
            .map(|p| {
                project_id_map
                    .get(&p.id)
                    .copied()
                    .with_context(|| format!("Missing target project mapping for legacy project id={}", p.id))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let orgs = vec![org_id; chunk.len()];
        let idents: Vec<String> = chunk
            .iter()
            .map(|p| p.identifier.trim().to_ascii_lowercase())
            .collect();
        let names: Vec<String> = chunk.iter().map(|p| p.name.clone()).collect();
        let descs: Vec<Option<String>> = chunk.iter().map(|p| p.description.clone()).collect();
        let publics: Vec<bool> = chunk.iter().map(|p| p.public).collect();
        let actives: Vec<bool> = chunk.iter().map(|p| p.active).collect();
        let parent_ids: Vec<Option<i64>> = chunk
            .iter()
            .map(|p| p.parent_id.and_then(|pid| project_id_map.get(&pid).copied()))
            .collect();
        let paths: Vec<String> = ids
            .iter()
            .map(|tid| proj_paths.get(tid).cloned().unwrap_or_else(|| tid.to_string()))
            .collect();
        let status_codes: Vec<Option<&str>> = chunk
            .iter()
            .map(|p| map_project_status_code(p.status_code))
            .collect();
        let status_expls: Vec<Option<String>> =
            chunk.iter().map(|p| p.status_explanation.clone()).collect();
        let modules: Vec<Vec<String>> = chunk
            .iter()
            .map(|p| {
                let mut mods = Vec::new();
                if let Some(raw_mods) = src.enabled_modules.get(&p.id) {
                    for rm in raw_mods {
                        if let ModuleDisposition::InScope(m) = classify_legacy_module(rm) {
                            let ms = m.to_string();
                            if !mods.contains(&ms) {
                                mods.push(ms);
                            }
                        }
                    }
                }
                if mods.iter().any(|m| m == "work_package_tracking")
                    && !mods.iter().any(|m| m == "gantt")
                {
                    mods.push("gantt".to_string());
                }
                mods
            })
            .collect();
        let custom_datas: Vec<Value> = chunk
            .iter()
            .map(|p| {
                let rows = proj_custom_vals.get(&p.id).map(Vec::as_slice).unwrap_or(&[]);
                aggregate_custom_values(
                    rows,
                    &cf_meta_by_legacy_id,
                    &option_id_to_value,
                    &user_id_map,
                    &empty_id_map,
                )
            })
            .collect();
        let settings = vec![json!({}); chunk.len()];
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|p| p.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|p| p.updated_at).collect();

        // PostgreSQL UNNEST cannot pass Vec<Vec<String>> as text[][] cleanly, so encode modules as JSONB arrays and unpack
        let modules_json: Vec<Value> = modules
            .into_iter()
            .map(|m| Value::Array(m.into_iter().map(Value::String).collect()))
            .collect();

        sqlx::query(
            "INSERT INTO projects (
                id, org_id, identifier, name, description, public, active, parent_id, path,
                status_code, status_explanation, enabled_modules, custom_data, settings, created_at, updated_at
             )
             SELECT u.id, u.org_id, u.identifier, u.name, u.description, u.public, u.active, u.parent_id,
                    u.path::ltree, u.status_code, u.status_explanation,
                    ARRAY(SELECT jsonb_array_elements_text(u.mods_json)),
                    u.custom_data, u.settings, u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::text[],
                $6::boolean[], $7::boolean[], $8::bigint[], $9::text[],
                $10::text[], $11::text[], $12::jsonb[], $13::jsonb[], $14::jsonb[],
                $15::timestamptz[], $16::timestamptz[]
             ) AS u(
                id, org_id, identifier, name, description, public, active, parent_id,
                path, status_code, status_explanation, mods_json, custom_data, settings,
                created_at, updated_at
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&idents)
        .bind(&names)
        .bind(&descs)
        .bind(&publics)
        .bind(&actives)
        .bind(&parent_ids)
        .bind(&paths)
        .bind(&status_codes)
        .bind(&status_expls)
        .bind(&modules_json)
        .bind(&custom_datas)
        .bind(&settings)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Custom field projects
    let mut cfp_rows = Vec::new();
    for (cf_id, pid) in &src.custom_fields_projects {
        if let (Some(&t_cf), Some(&t_pid)) = (cf_id_map.get(cf_id), project_id_map.get(pid)) {
            cfp_rows.push((t_cf, t_pid));
        }
    }
    for chunk in cfp_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let cfids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let pids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        sqlx::query(
            "INSERT INTO custom_field_projects (org_id, custom_field_id, project_id)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[])
             ON CONFLICT (custom_field_id, project_id) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&cfids)
        .bind(&pids)
        .execute(&mut **tx)
        .await?;
    }

    // 8. Categories, Versions, Workflows
    let mut category_id_map: HashMap<i64, i64> = HashMap::new();
    let existing_cats: Vec<(i64, i64, String)> =
        sqlx::query_as("SELECT id, project_id, LOWER(name) FROM categories WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut cat_lookup: HashMap<(i64, String), i64> = existing_cats
        .into_iter()
        .map(|(id, pid, n)| ((pid, n), id))
        .collect();
    let mut cats_to_insert = Vec::new();
    for c in &src.categories {
        let Some(&t_pid) = project_id_map.get(&c.project_id) else {
            continue;
        };
        if let Some(&eid) = cat_lookup.get(&(t_pid, c.name.trim().to_ascii_lowercase())) {
            category_id_map.insert(c.id, eid);
        } else {
            cats_to_insert.push((
                c.id,
                t_pid,
                c.name.clone(),
                c.assigned_to_id.and_then(|uid| user_id_map.get(&uid).copied()),
                c.created_at,
                c.updated_at,
            ));
        }
    }
    let new_cat_ids = alloc_ids(tx, "categories", cats_to_insert.len()).await?;
    for (idx, c) in cats_to_insert.iter().enumerate() {
        let tid = new_cat_ids[idx];
        category_id_map.insert(c.0, tid);
        cat_lookup.insert((c.1, c.2.trim().to_ascii_lowercase()), tid);
    }
    for (chunk, chunk_ids) in cats_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_cat_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|c| c.1).collect();
        let names: Vec<String> = chunk.iter().map(|c| c.2.clone()).collect();
        let assignees: Vec<Option<i64>> = chunk.iter().map(|c| c.3).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.4).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.5).collect();
        sqlx::query(
            "INSERT INTO categories (id, org_id, project_id, name, assigned_to_id, created_at, updated_at)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::bigint[], $6::timestamptz[], $7::timestamptz[])",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&names)
        .bind(&assignees)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut version_id_map: HashMap<i64, i64> = HashMap::new();
    let existing_vers: Vec<(i64, i64, String)> =
        sqlx::query_as("SELECT id, project_id, LOWER(name) FROM versions WHERE org_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?;
    let mut ver_lookup: HashMap<(i64, String), i64> = existing_vers
        .into_iter()
        .map(|(id, pid, n)| ((pid, n), id))
        .collect();
    let mut vers_to_insert = Vec::new();
    for v in &src.versions {
        let Some(&t_pid) = project_id_map.get(&v.project_id) else {
            continue;
        };
        if let Some(&eid) = ver_lookup.get(&(t_pid, v.name.trim().to_ascii_lowercase())) {
            version_id_map.insert(v.id, eid);
        } else {
            let start_date = match (v.start_date, v.effective_date) {
                (Some(sd), Some(ed)) if ed < sd => {
                    report.warnings.push(format!(
                        "Version id={} '{}' has effective_date {} < start_date {}; clearing start_date",
                        v.id, v.name, ed, sd
                    ));
                    None
                }
                (sd, _) => sd,
            };
            let status = match v.status.as_str() {
                "open" | "locked" | "closed" => v.status.clone(),
                _ => "open".to_string(),
            };
            let sharing = match v.sharing.as_str() {
                "none" | "descendants" | "hierarchy" | "tree" | "system" => v.sharing.clone(),
                _ => "none".to_string(),
            };
            vers_to_insert.push((
                v.id,
                t_pid,
                v.name.clone(),
                v.description.clone(),
                start_date,
                v.effective_date,
                status,
                sharing,
                v.wiki_page_title.clone(),
                v.created_at,
                v.updated_at,
            ));
        }
    }
    let new_ver_ids = alloc_ids(tx, "versions", vers_to_insert.len()).await?;
    for (idx, v) in vers_to_insert.iter().enumerate() {
        let tid = new_ver_ids[idx];
        version_id_map.insert(v.0, tid);
        ver_lookup.insert((v.1, v.2.trim().to_ascii_lowercase()), tid);
    }
    for (chunk, chunk_ids) in vers_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_ver_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|v| v.1).collect();
        let names: Vec<String> = chunk.iter().map(|v| v.2.clone()).collect();
        let descs: Vec<Option<String>> = chunk.iter().map(|v| v.3.clone()).collect();
        let sds: Vec<Option<NaiveDate>> = chunk.iter().map(|v| v.4).collect();
        let eds: Vec<Option<NaiveDate>> = chunk.iter().map(|v| v.5).collect();
        let statuses: Vec<String> = chunk.iter().map(|v| v.6.clone()).collect();
        let sharings: Vec<String> = chunk.iter().map(|v| v.7.clone()).collect();
        let wiki_titles: Vec<Option<String>> = chunk.iter().map(|v| v.8.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|v| v.9).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|v| v.10).collect();

        sqlx::query(
            "INSERT INTO versions (
                id, org_id, project_id, name, description, start_date, effective_date,
                status, sharing, wiki_page_title, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::text[],
                $6::date[], $7::date[], $8::text[], $9::text[], $10::text[],
                $11::timestamptz[], $12::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&names)
        .bind(&descs)
        .bind(&sds)
        .bind(&eds)
        .bind(&statuses)
        .bind(&sharings)
        .bind(&wiki_titles)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Workflows
    let mut wf_rows = Vec::new();
    let mut seen_wf = HashSet::new();
    for &(tid, rid, old_sid, new_sid, assignee, author) in &src.workflows {
        if let (Some(&tt), Some(&tr), Some(&to), Some(&tn)) = (
            type_id_map.get(&tid),
            role_id_map.get(&rid),
            status_id_map.get(&old_sid),
            status_id_map.get(&new_sid),
        ) {
            if seen_wf.insert((tt, tr, to, tn, assignee, author)) {
                wf_rows.push((tt, tr, to, tn, assignee, author));
            }
        }
    }
    for chunk in wf_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let tids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let rids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let olds: Vec<i64> = chunk.iter().map(|r| r.2).collect();
        let news: Vec<i64> = chunk.iter().map(|r| r.3).collect();
        let assignees: Vec<bool> = chunk.iter().map(|r| r.4).collect();
        let authors: Vec<bool> = chunk.iter().map(|r| r.5).collect();
        sqlx::query(
            "INSERT INTO workflows (org_id, type_id, role_id, old_status_id, new_status_id, assignee, author)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[], $6::boolean[], $7::boolean[])
             ON CONFLICT (org_id, type_id, role_id, old_status_id, new_status_id, assignee, author) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&tids)
        .bind(&rids)
        .bind(&olds)
        .bind(&news)
        .bind(&assignees)
        .bind(&authors)
        .execute(&mut **tx)
        .await?;
    }

    // 8b. Sprints (Modern `sprints` + `sprint_goals`, or Classic `version_settings` fallback)
    let mut sprint_id_map: HashMap<i64, i64> = HashMap::new();
    let mut version_to_sprint_map: HashMap<(i64, i64), i64> = HashMap::new();

    struct PendingSprint {
        legacy_sprint_id: Option<i64>,
        legacy_proj_ver: Option<(i64, i64)>,
        project_id: i64,
        name: String,
        goal: Option<String>,
        status: &'static str,
        start_date: Option<NaiveDate>,
        finish_date: Option<NaiveDate>,
        sharing: String,
        started_at: Option<DateTime<Utc>>,
        completed_at: Option<DateTime<Utc>>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }

    let mut pending_sprints: Vec<PendingSprint> = Vec::new();
    if !src.sprints.is_empty() {
        for s in &src.sprints {
            let Some(&t_pid) = project_id_map.get(&s.project_id) else {
                continue;
            };
            let status = if s.completed_at.is_some()
                || s.status.as_deref() == Some("completed")
            {
                "completed"
            } else if s.started_at.is_some() || s.status.as_deref() == Some("active") {
                "active"
            } else {
                "planned"
            };
            let mut sd = s.start_date;
            let mut fd = s.finish_date;
            if let (Some(a), Some(b)) = (sd, fd) {
                if b < a {
                    fd = Some(a);
                }
            }
            let (started_at, completed_at) = match status {
                "active" => {
                    let s_date = sd.unwrap_or_else(|| s.created_at.date_naive());
                    let f_date = fd.unwrap_or_else(|| s_date + chrono::Duration::days(14));
                    sd = Some(s_date);
                    fd = Some(if f_date < s_date { s_date } else { f_date });
                    (Some(s.started_at.unwrap_or(s.created_at)), None)
                }
                "completed" => (
                    Some(s.started_at.unwrap_or(s.created_at)),
                    Some(s.completed_at.unwrap_or(s.updated_at)),
                ),
                _ => (None, None),
            };
            let sharing = match s.sharing.as_str() {
                "none" | "descendants" | "hierarchy" | "tree" | "system" => s.sharing.clone(),
                _ => "none".to_string(),
            };
            pending_sprints.push(PendingSprint {
                legacy_sprint_id: Some(s.id),
                legacy_proj_ver: None,
                project_id: t_pid,
                name: s.name.trim().to_string(),
                goal: s.goal.clone(),
                status,
                start_date: sd,
                finish_date: fd,
                sharing,
                started_at,
                completed_at,
                created_at: s.created_at,
                updated_at: s.updated_at,
            });
        }
    } else if !src.version_settings.is_empty() {
        let ver_by_id: HashMap<i64, &LegacyVersionRow> =
            src.versions.iter().map(|v| (v.id, v)).collect();
        let mut seen_pv = HashSet::new();
        for vs in &src.version_settings {
            if !seen_pv.insert((vs.project_id, vs.version_id)) {
                continue;
            }
            let Some(&t_pid) = project_id_map.get(&vs.project_id) else {
                continue;
            };
            let Some(v) = ver_by_id.get(&vs.version_id) else {
                continue;
            };
            let status = match v.status.as_str() {
                "closed" => "completed",
                "locked" => "active",
                _ => "planned",
            };
            let mut sd = v.start_date;
            let mut fd = v.effective_date;
            if let (Some(a), Some(b)) = (sd, fd) {
                if b < a {
                    fd = Some(a);
                }
            }
            let (started_at, completed_at) = match status {
                "active" => {
                    let s_date = sd.unwrap_or_else(|| v.created_at.date_naive());
                    let f_date = fd.unwrap_or_else(|| s_date + chrono::Duration::days(14));
                    sd = Some(s_date);
                    fd = Some(if f_date < s_date { s_date } else { f_date });
                    (Some(v.created_at), None)
                }
                "completed" => (Some(v.created_at), Some(v.updated_at)),
                _ => (None, None),
            };
            pending_sprints.push(PendingSprint {
                legacy_sprint_id: None,
                legacy_proj_ver: Some((t_pid, v.id)),
                project_id: t_pid,
                name: v.name.trim().to_string(),
                goal: v.description.clone(),
                status,
                start_date: sd,
                finish_date: fd,
                sharing: "none".to_string(),
                started_at,
                completed_at,
                created_at: v.created_at,
                updated_at: v.updated_at,
            });
        }
    }

    let new_sprint_ids = alloc_ids(tx, "sprints", pending_sprints.len()).await?;
    for (idx, ps) in pending_sprints.iter().enumerate() {
        let tid = new_sprint_ids[idx];
        if let Some(lsid) = ps.legacy_sprint_id {
            sprint_id_map.insert(lsid, tid);
        }
        if let Some((t_pid, lvid)) = ps.legacy_proj_ver {
            version_to_sprint_map.insert((t_pid, lvid), tid);
        }
    }
    for (chunk, chunk_ids) in pending_sprints
        .chunks(BATCH_SIZE)
        .zip(new_sprint_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|s| s.project_id).collect();
        let names: Vec<String> = chunk.iter().map(|s| s.name.clone()).collect();
        let goals: Vec<Option<String>> = chunk.iter().map(|s| s.goal.clone()).collect();
        let statuses: Vec<&str> = chunk.iter().map(|s| s.status).collect();
        let sds: Vec<Option<NaiveDate>> = chunk.iter().map(|s| s.start_date).collect();
        let fds: Vec<Option<NaiveDate>> = chunk.iter().map(|s| s.finish_date).collect();
        let sharings: Vec<String> = chunk.iter().map(|s| s.sharing.clone()).collect();
        let starteds: Vec<Option<DateTime<Utc>>> = chunk.iter().map(|s| s.started_at).collect();
        let completeds: Vec<Option<DateTime<Utc>>> = chunk.iter().map(|s| s.completed_at).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|s| s.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|s| s.updated_at).collect();

        sqlx::query(
            "INSERT INTO sprints (
                id, org_id, project_id, name, goal, status, start_date, finish_date,
                sharing, started_at, completed_at, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::text[], $6::text[],
                $7::date[], $8::date[], $9::text[], $10::timestamptz[], $11::timestamptz[],
                $12::timestamptz[], $13::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&names)
        .bind(&goals)
        .bind(&statuses)
        .bind(&sds)
        .bind(&fds)
        .bind(&sharings)
        .bind(&starteds)
        .bind(&completeds)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // 9. Project Memberships & Member Roles (with inherited_from_membership_id translation)
    let mut membership_id_map: HashMap<i64, i64> = HashMap::new();
    struct PendingMembership {
        legacy_id: i64,
        project_id: Option<i64>,
        user_id: Option<i64>,
        group_id: Option<i64>,
        entity_type: Option<String>,
        entity_id: Option<i64>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }
    let mut mems_to_insert = Vec::new();
    for m in &src.members {
        let t_pid = match m.project_id {
            Some(pid) => match project_id_map.get(&pid).copied() {
                Some(tp) => Some(tp),
                None => continue,
            },
            None => None,
        };
        let (t_uid, t_gid) = if let Some(&uid) = user_id_map.get(&m.user_id) {
            (Some(uid), None)
        } else if let Some(&gid) = group_id_map.get(&m.user_id) {
            (None, Some(gid))
        } else {
            continue;
        };
        if m.entity_type.is_some() && t_uid.is_none() {
            continue;
        }
        if let Some(ref et) = m.entity_type {
            if et != "WorkPackage" {
                continue;
            }
        }
        mems_to_insert.push(PendingMembership {
            legacy_id: m.id,
            project_id: t_pid,
            user_id: t_uid,
            group_id: t_gid,
            entity_type: m.entity_type.clone(),
            entity_id: m.entity_id,
            created_at: m.created_at,
            updated_at: m.updated_at,
        });
    }
    let new_mem_ids = alloc_ids(tx, "project_memberships", mems_to_insert.len()).await?;
    for (idx, m) in mems_to_insert.iter().enumerate() {
        membership_id_map.insert(m.legacy_id, new_mem_ids[idx]);
    }
    for (chunk, chunk_ids) in mems_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_mem_ids.chunks(BATCH_SIZE))
    {
        let ids: Vec<i64> = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<Option<i64>> = chunk.iter().map(|m| m.project_id).collect();
        let uids: Vec<Option<i64>> = chunk.iter().map(|m| m.user_id).collect();
        let gids: Vec<Option<i64>> = chunk.iter().map(|m| m.group_id).collect();
        let etypes: Vec<Option<String>> = chunk.iter().map(|m| m.entity_type.clone()).collect();
        let eids: Vec<Option<i64>> = chunk.iter().map(|m| m.entity_id).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|m| m.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|m| m.updated_at).collect();
        sqlx::query(
            "INSERT INTO project_memberships (
                id, org_id, project_id, user_id, group_id, entity_type, entity_id, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[],
                $6::text[], $7::bigint[], $8::timestamptz[], $9::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&uids)
        .bind(&gids)
        .bind(&etypes)
        .bind(&eids)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Build legacy member_role_id -> legacy member_id lookup for inherited_from resolution
    let mr_id_to_member_id: HashMap<i64, i64> = src
        .member_roles
        .iter()
        .map(|&(mr_id, m_id, _, _)| (mr_id, m_id))
        .collect();
    let mut pmr_rows = Vec::new();
    for &(_mr_id, m_id, r_id, inh_mr_id) in &src.member_roles {
        let (Some(&t_pm_id), Some(&t_r_id)) = (membership_id_map.get(&m_id), role_id_map.get(&r_id))
        else {
            continue;
        };
        let inh_pm_id = inh_mr_id
            .and_then(|parent_mr| mr_id_to_member_id.get(&parent_mr).copied())
            .and_then(|parent_m| membership_id_map.get(&parent_m).copied());
        pmr_rows.push((t_pm_id, t_r_id, inh_pm_id));
    }
    for chunk in pmr_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let pmids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let rids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let inhs: Vec<Option<i64>> = chunk.iter().map(|r| r.2).collect();
        sqlx::query(
            "INSERT INTO project_member_roles (
                org_id, project_membership_id, role_id, inherited_from_membership_id
             )
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[])
             ON CONFLICT DO NOTHING",
        )
        .bind(&orgs)
        .bind(&pmids)
        .bind(&rids)
        .bind(&inhs)
        .execute(&mut **tx)
        .await?;
    }

    // 10. Work Packages (EXPLICIT legacy #id preserved + ltree hierarchy_path + JSONB custom_data)
    let wp_nodes: Vec<(i64, Option<i64>)> = src
        .work_packages
        .iter()
        .map(|w| (w.id, w.parent_id))
        .collect();
    let (topo_wp_ids, wp_paths) = build_ltree_paths(&wp_nodes)?;
    let wp_by_id: HashMap<i64, &LegacyWpRow> =
        src.work_packages.iter().map(|w| (w.id, w)).collect();
    let ordered_wps: Vec<&LegacyWpRow> = topo_wp_ids
        .iter()
        .filter_map(|id| wp_by_id.get(id).copied())
        .collect();
    let valid_wp_ids: HashSet<i64> = ordered_wps.iter().map(|w| w.id).collect();

    for chunk in ordered_wps.chunks(BATCH_SIZE) {
        let mut ids = Vec::with_capacity(chunk.len());
        let orgs = vec![org_id; chunk.len()];
        let mut pids = Vec::with_capacity(chunk.len());
        let mut tids = Vec::with_capacity(chunk.len());
        let mut sids = Vec::with_capacity(chunk.len());
        let mut prios = Vec::with_capacity(chunk.len());
        let mut cats = Vec::with_capacity(chunk.len());
        let mut vers = Vec::with_capacity(chunk.len());
        let mut authors = Vec::with_capacity(chunk.len());
        let mut assignees = Vec::with_capacity(chunk.len());
        let mut responsibles = Vec::with_capacity(chunk.len());
        let mut parents = Vec::with_capacity(chunk.len());
        let mut paths = Vec::with_capacity(chunk.len());

        for w in chunk {
            ids.push(w.id);
            pids.push(project_id_map.get(&w.project_id).copied().with_context(|| {
                format!(
                    "WorkPackage #{} references missing legacy project_id={}",
                    w.id, w.project_id
                )
            })?);
            tids.push(type_id_map.get(&w.type_id).copied().with_context(|| {
                format!(
                    "WorkPackage #{} references missing legacy type_id={}",
                    w.id, w.type_id
                )
            })?);
            sids.push(status_id_map.get(&w.status_id).copied().with_context(|| {
                format!(
                    "WorkPackage #{} references missing legacy status_id={}",
                    w.id, w.status_id
                )
            })?);
            prios.push(w.priority_id.and_then(|p| priority_id_map.get(&p).copied()));
            cats.push(w.category_id.and_then(|c| category_id_map.get(&c).copied()));
            vers.push(w.version_id.and_then(|v| version_id_map.get(&v).copied()));
            authors.push(user_id_map.get(&w.author_id).copied().with_context(|| {
                format!(
                    "WorkPackage #{} references missing legacy author_id={}",
                    w.id, w.author_id
                )
            })?);
            let assignee = match w.assigned_to_id {
                Some(u) => {
                    if let Some(&tid) = user_id_map.get(&u) {
                        Some(tid)
                    } else {
                        if group_id_map.contains_key(&u) {
                            report.warnings.push(format!(
                                "WorkPackage #{} legacy assigned_to_id={} references a Group, which OpenHelm does not support on work_packages.assigned_to_id; cleared to NULL",
                                w.id, u
                            ));
                        }
                        None
                    }
                }
                None => None,
            };
            assignees.push(assignee);
            let responsible = match w.responsible_id {
                Some(u) => {
                    if let Some(&tid) = user_id_map.get(&u) {
                        Some(tid)
                    } else {
                        if group_id_map.contains_key(&u) {
                            report.warnings.push(format!(
                                "WorkPackage #{} legacy responsible_id={} references a Group, which OpenHelm does not support on work_packages.responsible_id; cleared to NULL",
                                w.id, u
                            ));
                        }
                        None
                    }
                }
                None => None,
            };
            responsibles.push(responsible);
            parents.push(w.parent_id.filter(|p| valid_wp_ids.contains(p)));
            paths.push(wp_paths.get(&w.id).cloned().with_context(|| {
                format!("Missing computed ltree hierarchy path for WorkPackage #{}", w.id)
            })?);
        }
        let subjects: Vec<String> = chunk.iter().map(|w| w.subject.clone()).collect();
        let descs: Vec<Option<String>> = chunk
            .iter()
            .map(|w| {
                w.description
                    .as_deref()
                    .map(html_or_textile_to_markdown)
            })
            .collect();
        let start_dates: Vec<Option<NaiveDate>> = chunk
            .iter()
            .map(|w| match (w.start_date, w.due_date) {
                (Some(sd), Some(dd)) if dd < sd => None,
                (sd, _) => sd,
            })
            .collect();
        let due_dates: Vec<Option<NaiveDate>> = chunk.iter().map(|w| w.due_date).collect();
        let durations: Vec<Option<i32>> = chunk
            .iter()
            .map(|w| w.duration.map(|d| d.max(0)))
            .collect();
        let done_ratios: Vec<i32> = chunk
            .iter()
            .map(|w| w.done_ratio.clamp(0, 100))
            .collect();
        let derived_done: Vec<Option<i32>> = chunk.iter().map(|w| w.derived_done_ratio).collect();
        let est_hours: Vec<Option<f64>> = chunk.iter().map(|w| w.estimated_hours).collect();
        let derived_est: Vec<Option<f64>> =
            chunk.iter().map(|w| w.derived_estimated_hours).collect();
        let rem_hours: Vec<Option<f64>> = chunk.iter().map(|w| w.remaining_hours).collect();
        let sched_mans: Vec<bool> = chunk.iter().map(|w| w.schedule_manually).collect();
        let ignore_nwds: Vec<bool> = chunk.iter().map(|w| w.ignore_non_working_days).collect();
        let story_points: Vec<Option<i32>> = chunk
            .iter()
            .map(|w| w.story_points.map(|sp| sp.max(0)))
            .collect();
        let sprint_ids: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| {
                let t_pid = project_id_map.get(&w.project_id).copied();
                w.sprint_id
                    .and_then(|sid| sprint_id_map.get(&sid).copied())
                    .or_else(|| {
                        t_pid.and_then(|tp| {
                            w.version_id
                                .and_then(|vid| version_to_sprint_map.get(&(tp, vid)).copied())
                        })
                    })
            })
            .collect();
        let positions: Vec<i32> = chunk.iter().map(|w| w.position).collect();
        let lock_vers: Vec<i32> = chunk.iter().map(|w| w.lock_version).collect();
        let custom_datas: Vec<Value> = chunk
            .iter()
            .map(|w| {
                let rows = wp_custom_vals.get(&w.id).map(Vec::as_slice).unwrap_or(&[]);
                aggregate_custom_values(
                    rows,
                    &cf_meta_by_legacy_id,
                    &option_id_to_value,
                    &user_id_map,
                    &version_id_map,
                )
            })
            .collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|w| w.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|w| w.updated_at).collect();

        sqlx::query(
            "INSERT INTO work_packages (
                id, org_id, project_id, type_id, status_id, priority_id, category_id, version_id,
                author_id, assigned_to_id, responsible_id, parent_id, hierarchy_path, subject,
                description, start_date, due_date, duration, done_ratio, derived_done_ratio,
                estimated_hours, derived_estimated_hours, remaining_hours,
                schedule_manually, ignore_non_working_days, story_points, sprint_id, position,
                lock_version, custom_data, created_at, updated_at
             )
             SELECT u.id, u.org_id, u.project_id, u.type_id, u.status_id, u.priority_id,
                    u.category_id, u.version_id, u.author_id, u.assigned_to_id, u.responsible_id,
                    u.parent_id, u.hierarchy_path::ltree, u.subject, u.description, u.start_date,
                    u.due_date, u.duration, u.done_ratio, u.derived_done_ratio, u.estimated_hours,
                    u.derived_estimated_hours, u.remaining_hours, u.schedule_manually,
                    u.ignore_non_working_days, u.story_points, u.sprint_id, u.position,
                    u.lock_version, u.custom_data, u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[], $6::bigint[],
                $7::bigint[], $8::bigint[], $9::bigint[], $10::bigint[], $11::bigint[], $12::bigint[],
                $13::text[], $14::text[], $15::text[], $16::date[], $17::date[], $18::int4[],
                $19::int4[], $20::int4[], $21::float8[], $22::float8[], $23::float8[],
                $24::boolean[], $25::boolean[], $26::int4[], $27::bigint[], $28::int4[],
                $29::int4[], $30::jsonb[], $31::timestamptz[], $32::timestamptz[]
             ) AS u(
                id, org_id, project_id, type_id, status_id, priority_id, category_id, version_id,
                author_id, assigned_to_id, responsible_id, parent_id, hierarchy_path, subject,
                description, start_date, due_date, duration, done_ratio, derived_done_ratio,
                estimated_hours, derived_estimated_hours, remaining_hours, schedule_manually,
                ignore_non_working_days, story_points, sprint_id, position, lock_version,
                custom_data, created_at, updated_at
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&tids)
        .bind(&sids)
        .bind(&prios)
        .bind(&cats)
        .bind(&vers)
        .bind(&authors)
        .bind(&assignees)
        .bind(&responsibles)
        .bind(&parents)
        .bind(&paths)
        .bind(&subjects)
        .bind(&descs)
        .bind(&start_dates)
        .bind(&due_dates)
        .bind(&durations)
        .bind(&done_ratios)
        .bind(&derived_done)
        .bind(&est_hours)
        .bind(&derived_est)
        .bind(&rem_hours)
        .bind(&sched_mans)
        .bind(&ignore_nwds)
        .bind(&story_points)
        .bind(&sprint_ids)
        .bind(&positions)
        .bind(&lock_vers)
        .bind(&custom_datas)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // 11. Relations (all 8 semantic types + canonical reversal + lag)
    let mut rel_rows = Vec::new();
    let mut seen_rels = HashSet::new();
    for rel in &src.relations {
        if !valid_wp_ids.contains(&rel.from_id) || !valid_wp_ids.contains(&rel.to_id) {
            continue;
        }
        if let Some((f, t, norm_type)) =
            normalize_legacy_relation(rel.from_id, rel.to_id, &rel.relation_type)
        {
            if seen_rels.insert((f, t, norm_type)) {
                rel_rows.push((
                    f,
                    t,
                    norm_type,
                    rel.lag.map(|l| l.clamp(-2000, 2000)),
                    rel.description.clone(),
                    rel.created_at,
                ));
            }
        }
    }
    for chunk in rel_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let froms: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let tos: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let types: Vec<&str> = chunk.iter().map(|r| r.2).collect();
        let lags: Vec<Option<i32>> = chunk.iter().map(|r| r.3).collect();
        let descs: Vec<Option<String>> = chunk.iter().map(|r| r.4.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.5).collect();
        sqlx::query(
            "INSERT INTO work_package_relations (
                org_id, from_id, to_id, relation_type, lag, description, created_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[],
                $5::int4[], $6::text[], $7::timestamptz[]
             )
             ON CONFLICT (org_id, from_id, to_id, relation_type) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&froms)
        .bind(&tos)
        .bind(&types)
        .bind(&lags)
        .bind(&descs)
        .bind(&createds)
        .execute(&mut **tx)
        .await?;
    }

    // 11b. Wiki (wikis, wiki_pages w/ topological parent_id + slug dedup, wiki_contents, wiki_content_revisions, wiki_redirects)
    let mut wiki_id_map: HashMap<i64, i64> = HashMap::new();
    let mut wiki_project_by_target_wiki: HashMap<i64, i64> = HashMap::new();
    let mut pending_wikis = Vec::new();
    let mut seen_wiki_projects = HashSet::new();
    for w in &src.wikis {
        let Some(&t_pid) = project_id_map.get(&w.project_id) else {
            continue;
        };
        if !seen_wiki_projects.insert(t_pid) {
            continue;
        }
        pending_wikis.push((w, t_pid));
    }
    let new_wiki_ids = alloc_ids(tx, "wikis", pending_wikis.len()).await?;
    for (idx, (w, t_pid)) in pending_wikis.iter().enumerate() {
        let tid = new_wiki_ids[idx];
        wiki_id_map.insert(w.id, tid);
        wiki_project_by_target_wiki.insert(tid, *t_pid);
    }
    for (chunk, chunk_ids) in pending_wikis
        .chunks(BATCH_SIZE)
        .zip(new_wiki_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|(_, p)| *p).collect();
        let starts: Vec<String> = chunk
            .iter()
            .map(|(w, _)| {
                let s = w.start_page.trim();
                if s.is_empty() { "wiki".to_string() } else { s.to_string() }
            })
            .collect();
        let statuses: Vec<i32> = chunk
            .iter()
            .map(|(w, _)| if matches!(w.status, 0 | 1) { w.status } else { 1 })
            .collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|(w, _)| w.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|(w, _)| w.updated_at).collect();
        sqlx::query(
            "INSERT INTO wikis (id, org_id, project_id, start_page, status, created_at, updated_at)
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::int4[],
                $6::timestamptz[], $7::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&starts)
        .bind(&statuses)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut wiki_page_id_map: HashMap<i64, i64> = HashMap::new();
    let mut wiki_page_slug_by_target_wiki: HashMap<(i64, String), i64> = HashMap::new();
    let mut wiki_page_title_by_target_wiki: HashMap<(i64, String), i64> = HashMap::new();
    let mut wiki_page_target_wiki: HashMap<i64, i64> = HashMap::new();
    let mut wiki_content_to_page_map: HashMap<i64, i64> = HashMap::new();

    let fallback_wiki_author_id = user_id_map
        .values()
        .copied()
        .min()
        .unwrap_or(1);

    let wiki_pages_by_id: HashMap<i64, &LegacyWikiPageRow> =
        src.wiki_pages.iter().map(|p| (p.id, p)).collect();

    // Topological ordering of wiki_pages within valid wikis (break cross-wiki or cyclic parent_id -> None)
    let mut wiki_parent_nodes: Vec<(i64, Option<i64>)> = Vec::new();
    for p in &src.wiki_pages {
        if !wiki_id_map.contains_key(&p.wiki_id) {
            continue;
        }
        let valid_parent = p.parent_id.filter(|pid| {
            *pid != p.id
                && wiki_pages_by_id
                    .get(pid)
                    .is_some_and(|par| par.wiki_id == p.wiki_id)
        });
        wiki_parent_nodes.push((p.id, valid_parent));
    }

    let ordered_wiki_page_ids: Vec<i64> = match build_ltree_paths(&wiki_parent_nodes) {
        Ok((ordered, _)) => ordered,
        Err(e) => {
            report.warnings.push(format!(
                "Wiki page parent hierarchy contained a cycle ({e}); flattening cyclic parent links"
            ));
            wiki_parent_nodes.iter().map(|(id, _)| *id).collect()
        }
    };

    let new_wp_page_ids = alloc_ids(tx, "wiki_pages", ordered_wiki_page_ids.len()).await?;
    for (idx, leg_id) in ordered_wiki_page_ids.iter().enumerate() {
        wiki_page_id_map.insert(*leg_id, new_wp_page_ids[idx]);
    }

    let mut used_wiki_slugs: HashMap<i64, HashSet<String>> = HashMap::new();
    let mut prepared_wiki_pages = Vec::with_capacity(ordered_wiki_page_ids.len());
    let mut inserted_page_set: HashSet<i64> = HashSet::new();

    for (idx, leg_id) in ordered_wiki_page_ids.iter().enumerate() {
        let p = wiki_pages_by_id[leg_id];
        let t_wiki_id = wiki_id_map[&p.wiki_id];
        let t_proj_id = wiki_project_by_target_wiki[&t_wiki_id];
        let t_page_id = new_wp_page_ids[idx];
        let t_author_id = user_id_map
            .get(&p.author_id)
            .copied()
            .unwrap_or(fallback_wiki_author_id);

        let t_parent_id = p
            .parent_id
            .and_then(|pid| wiki_page_id_map.get(&pid).copied())
            .filter(|tpid| *tpid != t_page_id && inserted_page_set.contains(tpid));

        let raw_slug = p
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&p.title);
        let base_slug = normalize_wiki_slug_or_fallback(raw_slug, p.id);
        let used = used_wiki_slugs.entry(t_wiki_id).or_default();
        let slug = if used.insert(base_slug.clone()) {
            base_slug
        } else {
            let dedup = format!("{}-{}", base_slug, p.id);
            used.insert(dedup.clone());
            dedup
        };

        inserted_page_set.insert(t_page_id);
        wiki_page_target_wiki.insert(t_page_id, t_wiki_id);
        wiki_page_slug_by_target_wiki.insert((t_wiki_id, slug.to_ascii_lowercase()), t_page_id);
        wiki_page_title_by_target_wiki
            .insert((t_wiki_id, p.title.trim().to_ascii_lowercase()), t_page_id);

        prepared_wiki_pages.push((
            t_page_id,
            t_wiki_id,
            t_proj_id,
            t_parent_id,
            p.title.trim().to_string(),
            slug,
            p.protected,
            (idx + 1) as i32,
            t_author_id,
            p.lock_version.max(0),
            p.created_at,
            p.updated_at,
        ));
    }

    for chunk in prepared_wiki_pages.chunks(BATCH_SIZE) {
        let ids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let orgs = vec![org_id; chunk.len()];
        let wids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let pids: Vec<i64> = chunk.iter().map(|r| r.2).collect();
        let parents: Vec<Option<i64>> = chunk.iter().map(|r| r.3).collect();
        let titles: Vec<String> = chunk.iter().map(|r| r.4.clone()).collect();
        let slugs: Vec<String> = chunk.iter().map(|r| r.5.clone()).collect();
        let prots: Vec<bool> = chunk.iter().map(|r| r.6).collect();
        let pos: Vec<i32> = chunk.iter().map(|r| r.7).collect();
        let authors: Vec<i64> = chunk.iter().map(|r| r.8).collect();
        let locks: Vec<i32> = chunk.iter().map(|r| r.9).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.10).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.11).collect();
        sqlx::query(
            "INSERT INTO wiki_pages (
                id, org_id, wiki_id, project_id, parent_id, title, slug,
                protected, position, author_id, lock_version, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[],
                $6::text[], $7::text[], $8::bool[], $9::int4[], $10::bigint[], $11::int4[],
                $12::timestamptz[], $13::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&wids)
        .bind(&pids)
        .bind(&parents)
        .bind(&titles)
        .bind(&slugs)
        .bind(&prots)
        .bind(&pos)
        .bind(&authors)
        .bind(&locks)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Build wiki_contents & wiki_content_revisions (supporting modern wiki_pages.text + classic wiki_contents)
    let mut contents_by_leg_page: HashMap<i64, &LegacyWikiContentRow> = HashMap::new();
    for wc in &src.wiki_contents {
        if let Some(&t_page_id) = wiki_page_id_map.get(&wc.page_id) {
            wiki_content_to_page_map.insert(wc.id, t_page_id);
        }
        contents_by_leg_page.insert(wc.page_id, wc);
    }

    let mut revs_by_leg_page: HashMap<i64, Vec<&LegacyWikiRevisionRow>> = HashMap::new();
    for rev in &src.wiki_revisions {
        revs_by_leg_page.entry(rev.page_id).or_default().push(rev);
    }

    struct PendingWikiContent {
        page_id: i64,
        author_id: i64,
        text: String,
        comments: Option<String>,
        version: i32,
        lock_version: i32,
        updated_at: DateTime<Utc>,
    }
    struct PendingWikiRevision {
        page_id: i64,
        author_id: i64,
        version: i32,
        text: String,
        comments: Option<String>,
        created_at: DateTime<Utc>,
    }

    let mut pending_wc: Vec<PendingWikiContent> = Vec::new();
    let mut pending_revs: Vec<PendingWikiRevision> = Vec::new();

    for leg_id in &ordered_wiki_page_ids {
        let p = wiki_pages_by_id[leg_id];
        let t_page_id = wiki_page_id_map[leg_id];
        let t_page_author = user_id_map
            .get(&p.author_id)
            .copied()
            .unwrap_or(fallback_wiki_author_id);

        let wc_opt = contents_by_leg_page.get(leg_id).copied();
        let raw_current_text = wc_opt
            .map(|wc| wc.text.as_str())
            .or(p.text.as_deref())
            .unwrap_or("");
        let current_md = html_or_textile_to_markdown(raw_current_text);
        let current_comments = wc_opt.and_then(|wc| wc.comments.clone());
        let current_author = wc_opt
            .and_then(|wc| user_id_map.get(&wc.author_id).copied())
            .unwrap_or(t_page_author);
        let current_updated = wc_opt.map(|wc| wc.updated_at).unwrap_or(p.updated_at);
        let current_lock = wc_opt.map(|wc| wc.lock_version).unwrap_or(p.lock_version);

        let mut page_revs = revs_by_leg_page.remove(leg_id).unwrap_or_default();
        page_revs.sort_by_key(|r| (r.version, r.created_at));

        let mut max_ver = 0_i32;
        if page_revs.is_empty() {
            let ver = wc_opt.map(|wc| wc.version.max(1)).unwrap_or(1);
            max_ver = ver;
            pending_revs.push(PendingWikiRevision {
                page_id: t_page_id,
                author_id: current_author,
                version: ver,
                text: current_md.clone(),
                comments: current_comments.clone(),
                created_at: p.created_at,
            });
        } else {
            let mut seen_vers = HashSet::new();
            let mut next_ver = 1_i32;
            for r in page_revs {
                let mut v = r.version.max(1);
                if !seen_vers.insert(v) {
                    v = next_ver;
                    while !seen_vers.insert(v) {
                        v += 1;
                    }
                }
                next_ver = v + 1;
                max_ver = max_ver.max(v);
                let r_author = user_id_map
                    .get(&r.author_id)
                    .copied()
                    .unwrap_or(t_page_author);
                pending_revs.push(PendingWikiRevision {
                    page_id: t_page_id,
                    author_id: r_author,
                    version: v,
                    text: html_or_textile_to_markdown(&r.text),
                    comments: r.comments.clone(),
                    created_at: r.created_at,
                });
            }
        }

        let final_version = max_ver.max(wc_opt.map(|wc| wc.version).unwrap_or(1)).max(1);
        pending_wc.push(PendingWikiContent {
            page_id: t_page_id,
            author_id: current_author,
            text: current_md,
            comments: current_comments,
            version: final_version,
            lock_version: current_lock.max(0),
            updated_at: current_updated,
        });
    }

    let new_wc_ids = alloc_ids(tx, "wiki_contents", pending_wc.len()).await?;
    for (chunk, chunk_ids) in pending_wc
        .chunks(BATCH_SIZE)
        .zip(new_wc_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|c| c.page_id).collect();
        let authors: Vec<i64> = chunk.iter().map(|c| c.author_id).collect();
        let texts: Vec<String> = chunk.iter().map(|c| c.text.clone()).collect();
        let comments: Vec<Option<String>> = chunk.iter().map(|c| c.comments.clone()).collect();
        let vers: Vec<i32> = chunk.iter().map(|c| c.version).collect();
        let locks: Vec<i32> = chunk.iter().map(|c| c.lock_version).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.updated_at).collect();
        sqlx::query(
            "INSERT INTO wiki_contents (
                id, org_id, page_id, author_id, text, comments, version, lock_version, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::text[],
                $6::text[], $7::int4[], $8::int4[], $9::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&authors)
        .bind(&texts)
        .bind(&comments)
        .bind(&vers)
        .bind(&locks)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let new_rev_ids = alloc_ids(tx, "wiki_content_revisions", pending_revs.len()).await?;
    for (chunk, chunk_ids) in pending_revs
        .chunks(BATCH_SIZE)
        .zip(new_rev_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|r| r.page_id).collect();
        let authors: Vec<i64> = chunk.iter().map(|r| r.author_id).collect();
        let vers: Vec<i32> = chunk.iter().map(|r| r.version).collect();
        let texts: Vec<String> = chunk.iter().map(|r| r.text.clone()).collect();
        let comments: Vec<Option<String>> = chunk.iter().map(|r| r.comments.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.created_at).collect();
        sqlx::query(
            "INSERT INTO wiki_content_revisions (
                id, org_id, page_id, author_id, version, text, comments, created_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[],
                $5::int4[], $6::text[], $7::text[], $8::timestamptz[]
             )
             ON CONFLICT (org_id, page_id, version) DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&authors)
        .bind(&vers)
        .bind(&texts)
        .bind(&comments)
        .bind(&createds)
        .execute(&mut **tx)
        .await?;
    }

    // wiki_redirects (resolve redirects_to -> redirects_to_page_id & redirects_to_wiki_id)
    let mut pending_redirects = Vec::new();
    let mut seen_redirect_titles: HashSet<(i64, String)> = HashSet::new();
    for redir in &src.wiki_redirects {
        let Some(&t_wiki_id) = wiki_id_map.get(&redir.wiki_id) else {
            continue;
        };
        let norm_title = normalize_wiki_slug_or_fallback(&redir.title, 0);
        if norm_title == "page-0" {
            continue;
        }
        let target_norm = normalize_wiki_slug_or_fallback(&redir.redirects_to, 0);
        let target_lower = redir.redirects_to.trim().to_ascii_lowercase();
        let target_page_id = wiki_page_slug_by_target_wiki
            .get(&(t_wiki_id, target_norm.clone()))
            .or_else(|| wiki_page_slug_by_target_wiki.get(&(t_wiki_id, target_lower.clone())))
            .or_else(|| wiki_page_title_by_target_wiki.get(&(t_wiki_id, target_lower)))
            .copied();

        let Some(t_target_page_id) = target_page_id else {
            report.warnings.push(format!(
                "Skipped wiki_redirect '{}' -> '{}': target page not found in wiki {}",
                redir.title, redir.redirects_to, redir.wiki_id
            ));
            continue;
        };
        let t_target_wiki_id = wiki_page_target_wiki
            .get(&t_target_page_id)
            .copied()
            .unwrap_or(t_wiki_id);
        let canonical_target_slug = target_norm;
        if norm_title.eq_ignore_ascii_case(&canonical_target_slug) {
            continue;
        }
        if !seen_redirect_titles.insert((t_wiki_id, norm_title.to_ascii_lowercase())) {
            continue;
        }
        pending_redirects.push((
            t_wiki_id,
            norm_title,
            canonical_target_slug,
            t_target_page_id,
            t_target_wiki_id,
            redir.created_at,
        ));
    }
    let new_redir_ids = alloc_ids(tx, "wiki_redirects", pending_redirects.len()).await?;
    for (chunk, chunk_ids) in pending_redirects
        .chunks(BATCH_SIZE)
        .zip(new_redir_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let wids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let titles: Vec<String> = chunk.iter().map(|r| r.1.clone()).collect();
        let tos: Vec<String> = chunk.iter().map(|r| r.2.clone()).collect();
        let tpids: Vec<i64> = chunk.iter().map(|r| r.3).collect();
        let twids: Vec<i64> = chunk.iter().map(|r| r.4).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.5).collect();
        sqlx::query(
            "INSERT INTO wiki_redirects (
                id, org_id, wiki_id, title, redirects_to,
                redirects_to_page_id, redirects_to_wiki_id, created_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[],
                $5::text[], $6::bigint[], $7::bigint[], $8::timestamptz[]
             )
             ON CONFLICT (org_id, wiki_id, LOWER(title)) DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&wids)
        .bind(&titles)
        .bind(&tos)
        .bind(&tpids)
        .bind(&twids)
        .bind(&createds)
        .execute(&mut **tx)
        .await?;
    }

    // 12. Attachments (WorkPackage + WikiPage/WikiContent: streaming 64 KiB copy + SHA-256 verification before DB insert)
    let mut att_audit = crate::report::AttachmentsAudit::default();
    struct VerifiedAttachment {
        target_id: i64,
        container_type: &'static str,
        container_id: i64,
        filename: String,
        disk_path: String,
        content_type: String,
        filesize: i64,
        sha256: String,
        description: Option<String>,
        author_id: i64,
        downloads: i32,
        created_at: DateTime<Utc>,
    }
    let mut resolved_atts = Vec::new();
    for att in &src.attachments {
        let (target_ctype, target_cid): (&'static str, i64) = match att.container_type.as_str() {
            "WorkPackage" => {
                if !valid_wp_ids.contains(&att.container_id) {
                    continue;
                }
                ("WorkPackage", att.container_id)
            }
            "WikiPage" => {
                let Some(&t_page_id) = wiki_page_id_map.get(&att.container_id) else {
                    continue;
                };
                ("WikiPage", t_page_id)
            }
            "WikiContent" => {
                let Some(&t_page_id) = wiki_content_to_page_map.get(&att.container_id) else {
                    continue;
                };
                ("WikiPage", t_page_id)
            }
            _ => continue,
        };
        let t_author = user_id_map.get(&att.author_id).copied().with_context(|| {
            format!(
                "Attachment id={} ({} #{}) references missing legacy author_id={}",
                att.id, target_ctype, target_cid, att.author_id
            )
        })?;
        att_audit.checked += 1;
        let spec = SourceAttachmentSpec {
            id: att.id,
            container_id: att.container_id,
            filename: att.filename.clone(),
            disk_filename: att.disk_filename.clone(),
            file_col: att.file_col.clone(),
            filesize: att.filesize,
        };
        let (found_path, expected_path) = resolve_source_attachment_path(&cfg.source_files, &spec);
        match found_path {
            Some(src_path) => resolved_atts.push((att, target_ctype, target_cid, src_path, t_author)),
            None => {
                att_audit.missing_on_disk += 1;
                att_audit.missing_files.push(MissingAttachment {
                    id: att.id,
                    container_id: att.container_id,
                    filename: att.filename.clone(),
                    expected_path,
                    reason: "source file not found on disk".to_string(),
                });
            }
        }
    }

    if att_audit.missing_on_disk > 0 {
        let details: Vec<String> = att_audit
            .missing_files
            .iter()
            .map(|m| {
                format!(
                    "id={} (container=#{} '{}' expected at {})",
                    m.id, m.container_id, m.filename, m.expected_path
                )
            })
            .collect();
        bail!(
            "Aborting live migration: {} attachment file(s) missing on disk: {}",
            att_audit.missing_on_disk,
            details.join("; ")
        );
    }

    let mut att_candidates = Vec::with_capacity(resolved_atts.len());
    let mut size_mismatch_details: Vec<String> = Vec::new();
    for (att, target_ctype, target_cid, src_path, t_author) in resolved_atts {
        let safe_name = sanitize_attachment_filename(&att.filename);
        let folder = if target_ctype == "WikiPage" { "wiki" } else { "wp" };
        let rel_path = format!("{org_id}/{folder}/{}/{}_{}", target_cid, att.id, safe_name);
        let (written_bytes, sha256, final_path) =
            stream_copy_and_verify_attachment(&src_path, &cfg.target_files, &rel_path).await?;
        created_files.push(final_path);
        if att.filesize > 0 && written_bytes != att.filesize {
            att_audit.size_mismatches += 1;
            size_mismatch_details.push(format!(
                "id={} (container=#{} '{}' expected {} bytes, got {})",
                att.id, target_cid, att.filename, att.filesize, written_bytes
            ));
        }
        att_audit.copied_and_verified += 1;
        att_audit.bytes_copied += written_bytes as u64;
        att_candidates.push((att, target_ctype, target_cid, rel_path, written_bytes, sha256, t_author));
    }
    if att_audit.size_mismatches > 0 {
        if !cfg.allow_size_mismatch {
            bail!(
                "Aborting live migration: {} attachment file(s) have byte size mismatches (pass --allow-size-mismatch to allow): {}",
                att_audit.size_mismatches,
                size_mismatch_details.join("; ")
            );
        }
        report.warnings.push(format!(
            "Allowed {} attachment byte size mismatch(es): {}",
            att_audit.size_mismatches,
            size_mismatch_details.join("; ")
        ));
    }

    let new_att_ids = alloc_ids(tx, "attachments", att_candidates.len()).await?;
    let mut att_id_map: HashMap<i64, i64> = HashMap::new();
    let mut verified_atts = Vec::with_capacity(att_candidates.len());
    for (idx, (att, target_ctype, target_cid, rel_path, written_bytes, sha256, t_author)) in
        att_candidates.into_iter().enumerate()
    {
        let tid = new_att_ids[idx];
        att_id_map.insert(att.id, tid);
        verified_atts.push(VerifiedAttachment {
            target_id: tid,
            container_type: target_ctype,
            container_id: target_cid,
            filename: att.filename.clone(),
            disk_path: rel_path,
            content_type: att.content_type.clone(),
            filesize: written_bytes,
            sha256,
            description: att.description.clone(),
            author_id: t_author,
            downloads: att.downloads,
            created_at: att.created_at,
        });
    }
    for chunk in verified_atts.chunks(BATCH_SIZE) {
        let ids: Vec<i64> = chunk.iter().map(|a| a.target_id).collect();
        let orgs = vec![org_id; chunk.len()];
        let ctypes: Vec<&str> = chunk.iter().map(|a| a.container_type).collect();
        let cids: Vec<i64> = chunk.iter().map(|a| a.container_id).collect();
        let fnames: Vec<String> = chunk.iter().map(|a| a.filename.clone()).collect();
        let dpaths: Vec<String> = chunk.iter().map(|a| a.disk_path.clone()).collect();
        let mimes: Vec<String> = chunk.iter().map(|a| a.content_type.clone()).collect();
        let sizes: Vec<i64> = chunk.iter().map(|a| a.filesize).collect();
        let shas: Vec<String> = chunk.iter().map(|a| a.sha256.clone()).collect();
        let descs: Vec<Option<String>> = chunk.iter().map(|a| a.description.clone()).collect();
        let authors: Vec<i64> = chunk.iter().map(|a| a.author_id).collect();
        let dls: Vec<i32> = chunk.iter().map(|a| a.downloads).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|a| a.created_at).collect();
        sqlx::query(
            "INSERT INTO attachments (
                id, org_id, container_type, container_id, filename, disk_path,
                content_type, filesize, sha256, description, author_id, downloads, created_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::bigint[], $5::text[], $6::text[],
                $7::text[], $8::bigint[], $9::text[], $10::text[], $11::bigint[], $12::int4[], $13::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&ctypes)
        .bind(&cids)
        .bind(&fnames)
        .bind(&dpaths)
        .bind(&mimes)
        .bind(&sizes)
        .bind(&shas)
        .bind(&descs)
        .bind(&authors)
        .bind(&dls)
        .bind(&createds)
        .execute(&mut **tx)
        .await?;
    }
    report.attachments_audit = att_audit;

    // 13. Journals + Journal Changes
    let mut journals_by_wp: BTreeMap<i64, Vec<&LegacyJournalRow>> = BTreeMap::new();
    for j in &src.journals {
        if valid_wp_ids.contains(&j.journable_id) {
            journals_by_wp.entry(j.journable_id).or_default().push(j);
        }
    }

    struct PreparedJournal {
        target_id: i64,
        wp_id: i64,
        user_id: i64,
        version: i32,
        notes: Option<String>,
        restricted: bool,
        cause: Value,
        lower: DateTime<Utc>,
        upper: Option<DateTime<Utc>>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
        snapshot: Option<WpJournalSnapshot>,
    }

    let total_wp_journals: usize = journals_by_wp.values().map(Vec::len).sum();
    let new_journal_ids = alloc_ids(tx, "journals", total_wp_journals).await?;
    let mut j_id_iter = new_journal_ids.into_iter();

    let mut prepared_journals = Vec::with_capacity(total_wp_journals);
    for (wp_id, jlist) in journals_by_wp {
        let ts_vec: Vec<DateTime<Utc>> = jlist.iter().map(|j| j.created_at).collect();
        let periods = normalize_journal_validity_periods(&ts_vec);
        for (idx, j) in jlist.into_iter().enumerate() {
            let tid = j_id_iter
                .next()
                .context("internal error: journal ID allocation count mismatch")?;
            let (lower, upper) = periods[idx];
            let t_uid = user_id_map.get(&j.user_id).copied().with_context(|| {
                format!(
                    "Journal id={} (WorkPackage #{}) references missing legacy user_id={}",
                    j.id, wp_id, j.user_id
                )
            })?;
            let notes = j.notes.as_deref().map(html_or_textile_to_markdown);

            let snapshot = if let (Some(raw_type), Some(raw_status), Some(subj)) =
                (j.wp_type_id, j.wp_status_id, j.wp_subject.as_ref())
            {
                let mut cf_map = BTreeMap::new();
                if let Some(cjs) = src.customizable_journals.get(&j.id) {
                    let mut grouped: Vec<(i64, String)> = Vec::new();
                    for (cf_id, val_opt) in cjs {
                        if let Some(v) = val_opt {
                            grouped.push((*cf_id, v.clone()));
                        }
                    }
                    if let Value::Object(obj) = aggregate_custom_values(
                        &grouped,
                        &cf_meta_by_legacy_id,
                        &option_id_to_value,
                        &user_id_map,
                        &version_id_map,
                    ) {
                        for (k, v) in obj {
                            cf_map.insert(k, v);
                        }
                    }
                }
                let mut att_map = BTreeMap::new();
                if let Some(ajs) = src.attachable_journals.get(&j.id) {
                    for (att_id, fname) in ajs {
                        let mapped_att_id = att_id_map.get(att_id).copied().unwrap_or(*att_id);
                        att_map.insert(mapped_att_id, fname.clone());
                    }
                }
                let mapped_type = match type_id_map.get(&raw_type).copied() {
                    Some(tid) => Some(tid),
                    None => {
                        report.warnings.push(format!(
                            "Journal id={} (WorkPackage #{} v{}) references deleted legacy type_id={}; omitting unmapped type_id from journal diff",
                            j.id, wp_id, j.version, raw_type
                        ));
                        None
                    }
                };
                let mapped_status = match status_id_map.get(&raw_status).copied() {
                    Some(sid) => Some(sid),
                    None => {
                        report.warnings.push(format!(
                            "Journal id={} (WorkPackage #{} v{}) references deleted legacy status_id={}; omitting unmapped status_id from journal diff",
                            j.id, wp_id, j.version, raw_status
                        ));
                        None
                    }
                };
                Some(WpJournalSnapshot {
                    type_id: mapped_type,
                    status_id: mapped_status,
                    priority_id: j
                        .wp_priority_id
                        .and_then(|p| priority_id_map.get(&p).copied()),
                    category_id: j
                        .wp_category_id
                        .and_then(|c| category_id_map.get(&c).copied()),
                    version_id: j
                        .wp_version_id
                        .and_then(|v| version_id_map.get(&v).copied()),
                    assigned_to_id: j
                        .wp_assigned_to_id
                        .and_then(|u| user_id_map.get(&u).copied()),
                    responsible_id: j
                        .wp_responsible_id
                        .and_then(|u| user_id_map.get(&u).copied()),
                    parent_id: j.wp_parent_id.filter(|p| valid_wp_ids.contains(p)),
                    subject: subj.clone(),
                    description: j
                        .wp_description
                        .as_deref()
                        .map(html_or_textile_to_markdown),
                    start_date: j.wp_start_date,
                    due_date: j.wp_due_date,
                    duration: j.wp_duration,
                    done_ratio: j.wp_done_ratio.unwrap_or(0),
                    estimated_hours: j.wp_estimated_hours,
                    story_points: j.wp_story_points.map(|sp| sp.max(0)),
                    sprint_id: j.wp_sprint_id.and_then(|sid| sprint_id_map.get(&sid).copied()),
                    custom_fields: cf_map,
                    attachments: att_map,
                })
            } else {
                None
            };

            prepared_journals.push(PreparedJournal {
                target_id: tid,
                wp_id,
                user_id: t_uid,
                version: j.version,
                notes,
                restricted: j.restricted,
                cause: j.cause.clone(),
                lower,
                upper,
                created_at: j.created_at,
                updated_at: j.updated_at,
                snapshot,
            });
        }
    }

    for chunk in prepared_journals.chunks(BATCH_SIZE) {
        let ids: Vec<i64> = chunk.iter().map(|j| j.target_id).collect();
        let orgs = vec![org_id; chunk.len()];
        let jtypes = vec!["WorkPackage"; chunk.len()];
        let jids: Vec<i64> = chunk.iter().map(|j| j.wp_id).collect();
        let uids: Vec<i64> = chunk.iter().map(|j| j.user_id).collect();
        let versions: Vec<i32> = chunk.iter().map(|j| j.version).collect();
        let notes: Vec<Option<String>> = chunk.iter().map(|j| j.notes.clone()).collect();
        let restricteds: Vec<bool> = chunk.iter().map(|j| j.restricted).collect();
        let causes: Vec<Value> = chunk.iter().map(|j| j.cause.clone()).collect();
        let lowers: Vec<DateTime<Utc>> = chunk.iter().map(|j| j.lower).collect();
        let uppers: Vec<Option<DateTime<Utc>>> = chunk.iter().map(|j| j.upper).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|j| j.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|j| j.updated_at).collect();

        sqlx::query(
            "INSERT INTO journals (
                id, org_id, journable_type, journable_id, user_id, version, notes,
                restricted, cause, validity_period, created_at, updated_at
             )
             SELECT u.id, u.org_id, u.journable_type, u.journable_id, u.user_id, u.version,
                    u.notes, u.restricted, u.cause, tstzrange(u.lower_ts, u.upper_ts, '[)'),
                    u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::bigint[], $5::bigint[], $6::int4[],
                $7::text[], $8::boolean[], $9::jsonb[], $10::timestamptz[], $11::timestamptz[],
                $12::timestamptz[], $13::timestamptz[]
             ) AS u(
                id, org_id, journable_type, journable_id, user_id, version, notes,
                restricted, cause, lower_ts, upper_ts, created_at, updated_at
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&jtypes)
        .bind(&jids)
        .bind(&uids)
        .bind(&versions)
        .bind(&notes)
        .bind(&restricteds)
        .bind(&causes)
        .bind(&lowers)
        .bind(&uppers)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // Compute and insert journal_changes diffs per WP
    let mut jc_rows: Vec<(i64, String, Option<Value>, Option<Value>)> = Vec::new();
    let mut prev_by_wp: HashMap<i64, &WpJournalSnapshot> = HashMap::new();
    for pj in &prepared_journals {
        if let Some(ref curr) = pj.snapshot {
            let prev = prev_by_wp.get(&pj.wp_id).copied();
            for diff in compute_wp_journal_diffs(prev, curr) {
                jc_rows.push((
                    pj.target_id,
                    diff.field_name,
                    diff.old_value,
                    diff.new_value,
                ));
            }
            prev_by_wp.insert(pj.wp_id, curr);
        }
    }
    for chunk in jc_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let jids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let fields: Vec<String> = chunk.iter().map(|r| r.1.clone()).collect();
        let olds: Vec<Option<Value>> = chunk.iter().map(|r| r.2.clone()).collect();
        let news: Vec<Option<Value>> = chunk.iter().map(|r| r.3.clone()).collect();
        sqlx::query(
            "INSERT INTO journal_changes (org_id, journal_id, field_name, old_value, new_value)
             SELECT * FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::jsonb[], $5::jsonb[])",
        )
        .bind(&orgs)
        .bind(&jids)
        .bind(&fields)
        .bind(&olds)
        .bind(&news)
        .execute(&mut **tx)
        .await?;
    }

    // 14. Watchers (WorkPackage + WikiPage)
    let mut w_rows: Vec<(&'static str, i64, i64)> = Vec::new();
    let mut seen_w: HashSet<(&'static str, i64, i64)> = HashSet::new();
    for (wtype, wid, uid) in &src.watchers {
        let Some(&t_uid) = user_id_map.get(uid) else {
            continue;
        };
        let mapped: Option<(&'static str, i64)> = match wtype.as_str() {
            "WorkPackage" if valid_wp_ids.contains(wid) => Some(("WorkPackage", *wid)),
            "WikiPage" => wiki_page_id_map
                .get(wid)
                .copied()
                .map(|tpid| ("WikiPage", tpid)),
            _ => None,
        };
        if let Some((t_type, t_id)) = mapped {
            if seen_w.insert((t_type, t_id, t_uid)) {
                w_rows.push((t_type, t_id, t_uid));
            }
        }
    }
    for chunk in w_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let wtypes: Vec<&str> = chunk.iter().map(|r| r.0).collect();
        let wids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let uids: Vec<i64> = chunk.iter().map(|r| r.2).collect();
        sqlx::query(
            "INSERT INTO watchers (org_id, watchable_type, watchable_id, user_id)
             SELECT * FROM UNNEST($1::bigint[], $2::text[], $3::bigint[], $4::bigint[])
             ON CONFLICT (org_id, watchable_type, watchable_id, user_id) DO NOTHING",
        )
        .bind(&orgs)
        .bind(&wtypes)
        .bind(&wids)
        .bind(&uids)
        .execute(&mut **tx)
        .await?;
    }

    // 15. Saved Queries
    let q_maps = QueryIdMaps {
        cf_id_map: &cf_id_map,
        status_id_map: &status_id_map,
        type_id_map: &type_id_map,
        priority_id_map: &priority_id_map,
        user_id_map: &user_id_map,
        version_id_map: &version_id_map,
        category_id_map: &category_id_map,
        project_id_map: &project_id_map,
    };
    let mut sq_rows = Vec::new();
    let queries_by_id: HashMap<i64, &LegacyQueryRow> =
        src.queries.iter().map(|q| (q.id, q)).collect();
    for q in &src.queries {
        if q.hidden {
            continue;
        }
        let Some(&t_uid) = user_id_map.get(&q.user_id) else {
            continue;
        };
        let t_pid = match q.project_id {
            Some(pid) => match project_id_map.get(&pid).copied() {
                Some(tp) => Some(tp),
                None => continue,
            },
            None => None,
        };
        let (filters, columns, sort_by, group_by, zoom) = convert_legacy_query(
            q.filters.as_deref(),
            q.column_names.as_deref(),
            q.sort_criteria.as_deref(),
            q.group_by.as_deref(),
            q.timeline_zoom_level,
            &q_maps,
        )?;
        sq_rows.push((
            t_pid,
            t_uid,
            q.name.clone(),
            q.public,
            q.starred,
            q.include_subprojects,
            q.show_hierarchies,
            q.display_sums,
            filters,
            columns,
            sort_by,
            group_by,
            q.timeline_visible,
            zoom,
            q.view_options.clone().unwrap_or_else(|| json!({})),
            q.created_at,
            q.updated_at,
        ));
    }
    for chunk in sq_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<Option<i64>> = chunk.iter().map(|r| r.0).collect();
        let uids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let names: Vec<String> = chunk.iter().map(|r| r.2.clone()).collect();
        let publics: Vec<bool> = chunk.iter().map(|r| r.3).collect();
        let starreds: Vec<bool> = chunk.iter().map(|r| r.4).collect();
        let inc_subs: Vec<bool> = chunk.iter().map(|r| r.5).collect();
        let show_hiers: Vec<bool> = chunk.iter().map(|r| r.6).collect();
        let sums: Vec<bool> = chunk.iter().map(|r| r.7).collect();
        let filters: Vec<Value> = chunk.iter().map(|r| r.8.clone()).collect();
        let cols: Vec<Value> = chunk.iter().map(|r| r.9.clone()).collect();
        let sorts: Vec<Value> = chunk.iter().map(|r| r.10.clone()).collect();
        let groups: Vec<Option<String>> = chunk.iter().map(|r| r.11.clone()).collect();
        let tl_vis: Vec<bool> = chunk.iter().map(|r| r.12).collect();
        let zooms: Vec<String> = chunk.iter().map(|r| r.13.clone()).collect();
        let tss = vec![json!([]); chunk.len()];
        let opts: Vec<Value> = chunk.iter().map(|r| r.14.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.15).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.16).collect();

        sqlx::query(
            "INSERT INTO saved_queries (
                org_id, project_id, user_id, name, is_public, starred,
                include_subprojects, show_hierarchies, display_sums,
                filters, columns, sort_by, group_by, timeline_visible,
                timeline_zoom_level, timestamps, options, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::boolean[], $6::boolean[],
                $7::boolean[], $8::boolean[], $9::boolean[],
                $10::jsonb[], $11::jsonb[], $12::jsonb[], $13::text[], $14::boolean[],
                $15::text[], $16::jsonb[], $17::jsonb[], $18::timestamptz[], $19::timestamptz[]
             )",
        )
        .bind(&orgs)
        .bind(&pids)
        .bind(&uids)
        .bind(&names)
        .bind(&publics)
        .bind(&starreds)
        .bind(&inc_subs)
        .bind(&show_hiers)
        .bind(&sums)
        .bind(&filters)
        .bind(&cols)
        .bind(&sorts)
        .bind(&groups)
        .bind(&tl_vis)
        .bind(&zooms)
        .bind(&tss)
        .bind(&opts)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // 15b. Boards, Columns & Cards (from `grids` type='Boards::Grid', `grid_widgets`, `ordered_work_packages`)
    struct PendingBoard {
        legacy_grid_id: i64,
        project_id: i64,
        sprint_id: Option<i64>,
        name: String,
        board_mode: &'static str,
        custom_field_id: Option<i64>,
        filters: Value,
        options: Value,
        position: i32,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }
    struct PendingBoardCol {
        board_id: i64,
        legacy_query_id: Option<i64>,
        name: String,
        match_value: Option<Value>,
        position: i32,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }
    struct PendingBoardCard {
        board_id: i64,
        column_id: i64,
        work_package_id: i64,
        position: i32,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }

    let mut pending_boards = Vec::new();
    for (idx, g) in src.board_grids.iter().enumerate() {
        let Some(l_pid) = g.project_id else {
            continue;
        };
        let Some(&t_pid) = project_id_map.get(&l_pid) else {
            continue;
        };
        let opts = parse_serialized_options(g.options.as_deref());
        let btype = opts.get("type").and_then(|v| v.as_str());
        let attr = opts.get("attribute").and_then(|v| v.as_str());
        let (mode, cf_id) = map_legacy_board_mode(btype, attr, &cf_id_map);
        let filters = opts
            .get("filters")
            .cloned()
            .filter(|v| v.is_array())
            .unwrap_or_else(|| json!([]));
        let sprint_id = if g.linked_type.as_deref() == Some("Sprint") {
            g.linked_id.and_then(|sid| sprint_id_map.get(&sid).copied())
        } else {
            None
        };
        let name = g
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Board")
            .to_string();
        pending_boards.push(PendingBoard {
            legacy_grid_id: g.id,
            project_id: t_pid,
            sprint_id,
            name,
            board_mode: mode,
            custom_field_id: cf_id,
            filters,
            options: opts,
            position: idx as i32,
            created_at: g.created_at,
            updated_at: g.updated_at,
        });
    }

    let new_board_ids = alloc_ids(tx, "boards", pending_boards.len()).await?;
    let mut board_by_grid_id: HashMap<i64, (i64, &str, Option<i64>)> = HashMap::new();
    for (idx, pb) in pending_boards.iter().enumerate() {
        let bid = new_board_ids[idx];
        board_by_grid_id.insert(pb.legacy_grid_id, (bid, pb.board_mode, pb.custom_field_id));
    }

    for (chunk, chunk_ids) in pending_boards
        .chunks(BATCH_SIZE)
        .zip(new_board_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|b| b.project_id).collect();
        let sids: Vec<Option<i64>> = chunk.iter().map(|b| b.sprint_id).collect();
        let names: Vec<String> = chunk.iter().map(|b| b.name.clone()).collect();
        let modes: Vec<&str> = chunk.iter().map(|b| b.board_mode).collect();
        let cf_ids: Vec<Option<i64>> = chunk.iter().map(|b| b.custom_field_id).collect();
        let filters: Vec<Value> = chunk.iter().map(|b| b.filters.clone()).collect();
        let opts: Vec<Value> = chunk.iter().map(|b| b.options.clone()).collect();
        let positions: Vec<i32> = chunk.iter().map(|b| b.position).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|b| b.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|b| b.updated_at).collect();

        sqlx::query(
            "INSERT INTO boards (
                id, org_id, project_id, sprint_id, name, board_mode, custom_field_id,
                filters, options, position, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::text[],
                $6::text[], $7::bigint[], $8::jsonb[], $9::jsonb[], $10::int4[],
                $11::timestamptz[], $12::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&sids)
        .bind(&names)
        .bind(&modes)
        .bind(&cf_ids)
        .bind(&filters)
        .bind(&opts)
        .bind(&positions)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut pending_cols: Vec<PendingBoardCol> = Vec::new();
    let mut seen_action_col_mv: HashSet<(i64, String)> = HashSet::new();
    for gw in &src.board_widgets {
        let Some(&(target_board_id, board_mode, cf_id)) = board_by_grid_id.get(&gw.grid_id) else {
            continue;
        };
        let w_opts = parse_serialized_options(gw.options.as_deref());
        let l_query_id = w_opts
            .get("queryId")
            .or_else(|| w_opts.get("query_id"))
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
        let q_meta = l_query_id.and_then(|qid| queries_by_id.get(&qid).copied());
        let name = w_opts
            .get("queryName")
            .or_else(|| w_opts.get("name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| q_meta.map(|q| q.name.clone()))
            .unwrap_or_else(|| format!("Column {}", gw.start_column));
        let match_value = extract_board_column_match_value(
            board_mode,
            cf_id,
            &w_opts,
            q_meta.and_then(|q| q.filters.as_deref()),
            &q_maps,
            &option_id_to_value,
        );
        if let Some(ref mv) = match_value {
            let key = serde_json::to_string(mv).unwrap_or_default();
            if !seen_action_col_mv.insert((target_board_id, key)) {
                continue;
            }
        }
        let now = Utc::now();
        pending_cols.push(PendingBoardCol {
            board_id: target_board_id,
            legacy_query_id: l_query_id,
            name,
            match_value,
            position: (gw.start_column - 1).max(0),
            created_at: q_meta.map(|q| q.created_at).unwrap_or(now),
            updated_at: q_meta.map(|q| q.updated_at).unwrap_or(now),
        });
    }

    let new_col_ids = alloc_ids(tx, "board_columns", pending_cols.len()).await?;
    let mut col_by_query_id: HashMap<i64, (i64, i64)> = HashMap::new();
    for (idx, pc) in pending_cols.iter().enumerate() {
        let cid = new_col_ids[idx];
        if let Some(lqid) = pc.legacy_query_id {
            col_by_query_id.insert(lqid, (pc.board_id, cid));
        }
    }

    for (chunk, chunk_ids) in pending_cols
        .chunks(BATCH_SIZE)
        .zip(new_col_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let bids: Vec<i64> = chunk.iter().map(|c| c.board_id).collect();
        let names: Vec<String> = chunk.iter().map(|c| c.name.clone()).collect();
        let mv_strs: Vec<Option<String>> = chunk
            .iter()
            .map(|c| c.match_value.as_ref().and_then(|v| serde_json::to_string(v).ok()))
            .collect();
        let positions: Vec<i32> = chunk.iter().map(|c| c.position).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.updated_at).collect();

        sqlx::query(
            "INSERT INTO board_columns (
                id, org_id, board_id, name, match_value, position, created_at, updated_at
             )
             SELECT u.id, u.org_id, u.board_id, u.name, u.mv_str::jsonb, u.position, u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::text[],
                $6::int4[], $7::timestamptz[], $8::timestamptz[]
             ) AS u(id, org_id, board_id, name, mv_str, position, created_at, updated_at)",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&bids)
        .bind(&names)
        .bind(&mv_strs)
        .bind(&positions)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut pending_cards: Vec<PendingBoardCard> = Vec::new();
    let mut seen_board_wp: HashSet<(i64, i64)> = HashSet::new();
    let card_now = Utc::now();
    for owp in &src.ordered_work_packages {
        if !valid_wp_ids.contains(&owp.work_package_id) {
            continue;
        }
        let Some(&(board_id, column_id)) = col_by_query_id.get(&owp.query_id) else {
            continue;
        };
        if seen_board_wp.insert((board_id, owp.work_package_id)) {
            pending_cards.push(PendingBoardCard {
                board_id,
                column_id,
                work_package_id: owp.work_package_id,
                position: owp.position.max(0),
                created_at: card_now,
                updated_at: card_now,
            });
        }
    }
    let new_card_ids = alloc_ids(tx, "board_cards", pending_cards.len()).await?;
    for (chunk, chunk_ids) in pending_cards
        .chunks(BATCH_SIZE)
        .zip(new_card_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let bids: Vec<i64> = chunk.iter().map(|c| c.board_id).collect();
        let cids: Vec<i64> = chunk.iter().map(|c| c.column_id).collect();
        let wids: Vec<i64> = chunk.iter().map(|c| c.work_package_id).collect();
        let positions: Vec<i32> = chunk.iter().map(|c| c.position).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|c| c.updated_at).collect();

        sqlx::query(
            "INSERT INTO board_cards (
                id, org_id, board_id, column_id, work_package_id, position, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[],
                $6::int4[], $7::timestamptz[], $8::timestamptz[]
             )
             ON CONFLICT (org_id, board_id, work_package_id) DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&bids)
        .bind(&cids)
        .bind(&wids)
        .bind(&positions)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // 15c. Time & Costs (activities, project activities, cost_types, hourly_rates, cost_rates, time_entries, cost_entries)
    let existing_activities: Vec<(i64, Option<i64>, String, bool)> = sqlx::query_as(
        "SELECT id, project_id, LOWER(name), is_default
         FROM time_entry_activities WHERE org_id = $1 ORDER BY id ASC",
    )
    .bind(org_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut existing_act_lookup: HashMap<(i64, String), i64> = HashMap::new();
    let mut default_activity_id: Option<i64> = None;
    for (aid, pid, lname, is_def) in existing_activities {
        existing_act_lookup.insert((pid.unwrap_or(0), lname), aid);
        if pid.is_none() && (is_def || default_activity_id.is_none()) {
            default_activity_id = Some(aid);
        }
    }

    let mut activity_id_map: HashMap<i64, i64> = HashMap::new();
    let mut activities_to_insert: Vec<(&LegacyTimeActivityRow, Option<i64>)> = Vec::new();
    let mut tea_migrated_count = 0_i64;
    for act in &src.time_entry_activities {
        let t_pid = match act.project_id {
            Some(pid) => match project_id_map.get(&pid).copied() {
                Some(tp) => Some(tp),
                None => continue,
            },
            None => None,
        };
        let key = (t_pid.unwrap_or(0), act.name.trim().to_ascii_lowercase());
        if let Some(&eid) = existing_act_lookup.get(&key) {
            activity_id_map.insert(act.id, eid);
            tea_migrated_count += 1;
            continue;
        }
        activities_to_insert.push((act, t_pid));
    }

    let new_act_ids = alloc_ids(tx, "time_entry_activities", activities_to_insert.len()).await?;
    for (idx, (act, t_pid)) in activities_to_insert.iter().enumerate() {
        let tid = new_act_ids[idx];
        activity_id_map.insert(act.id, tid);
        existing_act_lookup.insert((t_pid.unwrap_or(0), act.name.trim().to_ascii_lowercase()), tid);
        if t_pid.is_none() && (act.is_default || default_activity_id.is_none()) {
            default_activity_id = Some(tid);
        }
        tea_migrated_count += 1;
    }
    for (chunk, chunk_ids) in activities_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_act_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<Option<i64>> = chunk.iter().map(|(_, p)| *p).collect();
        let names: Vec<String> = chunk.iter().map(|(a, _)| a.name.trim().to_string()).collect();
        let pos: Vec<i32> = chunk.iter().map(|(a, _)| a.position).collect();
        let defs: Vec<bool> = chunk.iter().map(|(a, _)| a.is_default).collect();
        let acts: Vec<bool> = chunk.iter().map(|(a, _)| a.active).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|(a, _)| a.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|(a, _)| a.updated_at).collect();
        sqlx::query(
            "INSERT INTO time_entry_activities (
                id, org_id, project_id, name, position, is_default, active, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::int4[],
                $6::bool[], $7::bool[], $8::timestamptz[], $9::timestamptz[]
             )
             ON CONFLICT DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&names)
        .bind(&pos)
        .bind(&defs)
        .bind(&acts)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let mut pending_ptea = Vec::new();
    let mut seen_ptea = HashSet::new();
    for pta in &src.project_time_entry_activities {
        let Some(&t_pid) = project_id_map.get(&pta.project_id) else {
            continue;
        };
        let Some(&t_aid) = activity_id_map.get(&pta.activity_id) else {
            continue;
        };
        if seen_ptea.insert((t_pid, t_aid)) {
            pending_ptea.push((t_pid, t_aid, pta.active));
        }
    }
    let new_ptea_ids = alloc_ids(tx, "project_time_entry_activities", pending_ptea.len()).await?;
    for (chunk, chunk_ids) in pending_ptea
        .chunks(BATCH_SIZE)
        .zip(new_ptea_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let aids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
        let actives: Vec<bool> = chunk.iter().map(|r| r.2).collect();
        sqlx::query(
            "INSERT INTO project_time_entry_activities (
                id, org_id, project_id, activity_id, active, is_default
             )
             SELECT u.id, u.org_id, u.project_id, u.activity_id, u.active, FALSE
             FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bool[])
                AS u(id, org_id, project_id, activity_id, active)
             ON CONFLICT (org_id, project_id, activity_id) DO UPDATE SET active = EXCLUDED.active",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&aids)
        .bind(&actives)
        .execute(&mut **tx)
        .await?;
    }

    // cost_types (active + soft-deleted)
    let existing_cts: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, LOWER(name) FROM cost_types WHERE org_id = $1 AND deleted_at IS NULL",
    )
    .bind(org_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut existing_ct_by_name: HashMap<String, i64> = existing_cts
        .into_iter()
        .map(|(id, n)| (n, id))
        .collect();
    let mut cost_type_id_map: HashMap<i64, i64> = HashMap::new();
    let mut cts_to_insert: Vec<&LegacyCostTypeRow> = Vec::new();
    let mut ct_migrated_count = 0_i64;
    for ct in &src.cost_types {
        let lname = ct.name.trim().to_ascii_lowercase();
        if ct.deleted_at.is_none() {
            if let Some(&eid) = existing_ct_by_name.get(&lname) {
                cost_type_id_map.insert(ct.id, eid);
                ct_migrated_count += 1;
                continue;
            }
        }
        cts_to_insert.push(ct);
    }
    let new_ct_ids = alloc_ids(tx, "cost_types", cts_to_insert.len()).await?;
    for (idx, ct) in cts_to_insert.iter().enumerate() {
        let tid = new_ct_ids[idx];
        cost_type_id_map.insert(ct.id, tid);
        if ct.deleted_at.is_none() {
            existing_ct_by_name.insert(ct.name.trim().to_ascii_lowercase(), tid);
        }
        ct_migrated_count += 1;
    }
    let ct_now = Utc::now();
    for (chunk, chunk_ids) in cts_to_insert
        .chunks(BATCH_SIZE)
        .zip(new_ct_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let names: Vec<String> = chunk.iter().map(|c| c.name.trim().to_string()).collect();
        let units: Vec<String> = chunk.iter().map(|c| c.unit.trim().to_string()).collect();
        let plurals: Vec<String> = chunk.iter().map(|c| c.unit_plural.trim().to_string()).collect();
        let defs: Vec<bool> = chunk.iter().map(|c| c.is_default).collect();
        let dels: Vec<Option<DateTime<Utc>>> = chunk.iter().map(|c| c.deleted_at).collect();
        let createds = vec![ct_now; chunk.len()];
        let updateds = vec![ct_now; chunk.len()];
        sqlx::query(
            "INSERT INTO cost_types (
                id, org_id, name, unit, unit_plural, is_default, deleted_at, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::text[],
                $6::bool[], $7::timestamptz[], $8::timestamptz[], $9::timestamptz[]
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&names)
        .bind(&units)
        .bind(&plurals)
        .bind(&defs)
        .bind(&dels)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // STI `rates` -> `hourly_rates` & `cost_rates`
    let mut pending_hr: Vec<(Option<i64>, Option<i64>, NaiveDate, String)> = Vec::new();
    let mut seen_hr: HashSet<(Option<i64>, Option<i64>, NaiveDate)> = HashSet::new();
    let mut pending_cr: Vec<(i64, NaiveDate, String)> = Vec::new();
    let mut seen_cr: HashSet<(i64, NaiveDate)> = HashSet::new();

    for r in &src.rates {
        if !r.rate.is_finite() || r.rate < 0.0 {
            continue;
        }
        let rate_str = format!("{:.4}", r.rate);
        match r.rate_type.as_str() {
            "HourlyRate" | "DefaultHourlyRate" => {
                let t_uid = match r.user_id {
                    Some(uid) => match user_id_map.get(&uid).copied() {
                        Some(u) => Some(u),
                        None => continue,
                    },
                    None => None,
                };
                let t_pid = if r.rate_type == "DefaultHourlyRate" {
                    None
                } else {
                    match r.project_id {
                        Some(pid) => match project_id_map.get(&pid).copied() {
                            Some(p) => Some(p),
                            None => continue,
                        },
                        None => None,
                    }
                };
                if seen_hr.insert((t_uid, t_pid, r.valid_from)) {
                    pending_hr.push((t_uid, t_pid, r.valid_from, rate_str));
                }
            }
            "CostRate" => {
                let Some(cid) = r.cost_type_id else {
                    continue;
                };
                let Some(&t_cid) = cost_type_id_map.get(&cid) else {
                    continue;
                };
                if seen_cr.insert((t_cid, r.valid_from)) {
                    pending_cr.push((t_cid, r.valid_from, rate_str));
                }
            }
            _ => {}
        }
    }

    let new_hr_ids = alloc_ids(tx, "hourly_rates", pending_hr.len()).await?;
    for (chunk, chunk_ids) in pending_hr
        .chunks(BATCH_SIZE)
        .zip(new_hr_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let uids: Vec<Option<i64>> = chunk.iter().map(|r| r.0).collect();
        let pids: Vec<Option<i64>> = chunk.iter().map(|r| r.1).collect();
        let vfroms: Vec<NaiveDate> = chunk.iter().map(|r| r.2).collect();
        let rates: Vec<String> = chunk.iter().map(|r| r.3.clone()).collect();
        let currs = vec![src.costs_currency.clone(); chunk.len()];
        sqlx::query(
            "INSERT INTO hourly_rates (
                id, org_id, user_id, project_id, valid_from, rate, currency
             )
             SELECT u.id, u.org_id, u.user_id, u.project_id, u.valid_from, u.rate::numeric(14,4), u.currency
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[],
                $5::date[], $6::text[], $7::text[]
             ) AS u(id, org_id, user_id, project_id, valid_from, rate, currency)
             ON CONFLICT DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&uids)
        .bind(&pids)
        .bind(&vfroms)
        .bind(&rates)
        .bind(&currs)
        .execute(&mut **tx)
        .await?;
    }

    let new_cr_ids = alloc_ids(tx, "cost_rates", pending_cr.len()).await?;
    for (chunk, chunk_ids) in pending_cr
        .chunks(BATCH_SIZE)
        .zip(new_cr_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let cids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let vfroms: Vec<NaiveDate> = chunk.iter().map(|r| r.1).collect();
        let rates: Vec<String> = chunk.iter().map(|r| r.2.clone()).collect();
        let currs = vec![src.costs_currency.clone(); chunk.len()];
        sqlx::query(
            "INSERT INTO cost_rates (
                id, org_id, cost_type_id, valid_from, rate, currency
             )
             SELECT u.id, u.org_id, u.cost_type_id, u.valid_from, u.rate::numeric(14,4), u.currency
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::date[], $5::text[], $6::text[]
             ) AS u(id, org_id, cost_type_id, valid_from, rate, currency)
             ON CONFLICT (org_id, cost_type_id, valid_from) DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&cids)
        .bind(&vfroms)
        .bind(&rates)
        .bind(&currs)
        .execute(&mut **tx)
        .await?;
    }

    // time_entries
    let wp_project_map: HashMap<i64, i64> = ordered_wps
        .iter()
        .filter_map(|w| project_id_map.get(&w.project_id).map(|&tp| (w.id, tp)))
        .collect();

    struct PendingTimeEntry {
        project_id: i64,
        work_package_id: Option<i64>,
        user_id: i64,
        logged_by_id: i64,
        activity_id: i64,
        hours: f64,
        comments: Option<String>,
        spent_on: NaiveDate,
        start_time: Option<DateTime<Utc>>,
        end_time: Option<DateTime<Utc>>,
        ongoing: bool,
        overridden_costs: Option<String>,
        custom_data: Value,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }

    let mut pending_time_entries: Vec<PendingTimeEntry> = Vec::new();
    let mut ongoing_users_seen: HashSet<i64> = HashSet::new();
    for te in src.time_entries.iter().rev() {
        // Iterate reverse so the latest ongoing entry wins per user
        let Some(&t_pid) = project_id_map.get(&te.project_id) else {
            continue;
        };
        let Some(&t_uid) = user_id_map.get(&te.user_id) else {
            continue;
        };
        let t_logged_by = te
            .logged_by_id
            .and_then(|l| user_id_map.get(&l).copied())
            .unwrap_or(t_uid);
        let t_act_id = match te
            .activity_id
            .and_then(|a| activity_id_map.get(&a).copied())
            .or(default_activity_id)
        {
            Some(a) => a,
            None => continue,
        };
        let t_wp_id = te.wp_id.filter(|wid| {
            valid_wp_ids.contains(wid) && wp_project_map.get(wid) == Some(&t_pid)
        });

        let mut ongoing = te.ongoing;
        let mut hours = te.hours.unwrap_or(0.0);
        if !hours.is_finite() || hours < 0.0 {
            hours = 0.0;
        }
        hours = hours.min(1000.0);

        if ongoing && !ongoing_users_seen.insert(t_uid) {
            ongoing = false;
            report.warnings.push(format!(
                "Demoted duplicate ongoing time_entry id={} for user {} to completed",
                te.id, t_uid
            ));
        }

        if !ongoing && hours <= 0.0 {
            if te.ongoing {
                hours = 0.25;
            } else {
                report.warnings.push(format!(
                    "Skipped non-ongoing time_entry id={} with hours={}",
                    te.id, hours
                ));
                continue;
            }
        }

        let start_time = if let Some(ts) = te.start_time_ts {
            Some(ts)
        } else if let Some(mins) = te.start_time_min {
            Some(convert_legacy_start_time_minutes(
                te.spent_on,
                mins,
                te.time_zone.as_deref(),
            ))
        } else if ongoing {
            Some(te.created_at)
        } else {
            None
        };

        let end_time = if !ongoing {
            start_time.map(|st| st + chrono::Duration::milliseconds((hours * 3_600_000.0).round() as i64))
        } else {
            None
        };

        let ovr_str = te
            .overridden_costs
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| format!("{v:.4}"));

        let te_cv_rows = te_custom_vals.get(&te.id).map(Vec::as_slice).unwrap_or(&[]);
        let custom_data = aggregate_custom_values(
            te_cv_rows,
            &cf_meta_by_legacy_id,
            &option_id_to_value,
            &user_id_map,
            &version_id_map,
        );

        pending_time_entries.push(PendingTimeEntry {
            project_id: t_pid,
            work_package_id: t_wp_id,
            user_id: t_uid,
            logged_by_id: t_logged_by,
            activity_id: t_act_id,
            hours: if ongoing { 0.0 } else { hours },
            comments: te.comments.clone(),
            spent_on: te.spent_on,
            start_time,
            end_time,
            ongoing,
            overridden_costs: ovr_str,
            custom_data,
            created_at: te.created_at,
            updated_at: te.updated_at,
        });
    }
    pending_time_entries.reverse();

    let new_te_ids = alloc_ids(tx, "time_entries", pending_time_entries.len()).await?;
    for (chunk, chunk_ids) in pending_time_entries
        .chunks(BATCH_SIZE)
        .zip(new_te_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|r| r.project_id).collect();
        let wids: Vec<Option<i64>> = chunk.iter().map(|r| r.work_package_id).collect();
        let uids: Vec<i64> = chunk.iter().map(|r| r.user_id).collect();
        let logged_bys: Vec<i64> = chunk.iter().map(|r| r.logged_by_id).collect();
        let aids: Vec<i64> = chunk.iter().map(|r| r.activity_id).collect();
        let hrs: Vec<f64> = chunk.iter().map(|r| r.hours).collect();
        let cmts: Vec<Option<String>> = chunk.iter().map(|r| r.comments.clone()).collect();
        let spents: Vec<NaiveDate> = chunk.iter().map(|r| r.spent_on).collect();
        let starts: Vec<Option<DateTime<Utc>>> = chunk.iter().map(|r| r.start_time).collect();
        let ends: Vec<Option<DateTime<Utc>>> = chunk.iter().map(|r| r.end_time).collect();
        let ongoings: Vec<bool> = chunk.iter().map(|r| r.ongoing).collect();
        let ovrs: Vec<Option<String>> = chunk.iter().map(|r| r.overridden_costs.clone()).collect();
        let cdatas: Vec<Value> = chunk.iter().map(|r| r.custom_data.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.updated_at).collect();
        sqlx::query(
            "INSERT INTO time_entries (
                id, org_id, project_id, work_package_id, user_id, logged_by_id,
                activity_id, hours, comments, spent_on, start_time, end_time,
                ongoing, overridden_costs, custom_data, created_at, updated_at
             )
             SELECT u.id, u.org_id, u.project_id, u.work_package_id, u.user_id, u.logged_by_id,
                    u.activity_id, u.hours, u.comments, u.spent_on, u.start_time, u.end_time,
                    u.ongoing, u.overridden_costs::numeric(14,4), u.custom_data, u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[], $6::bigint[],
                $7::bigint[], $8::float8[], $9::text[], $10::date[], $11::timestamptz[], $12::timestamptz[],
                $13::bool[], $14::text[], $15::jsonb[], $16::timestamptz[], $17::timestamptz[]
             ) AS u(
                id, org_id, project_id, work_package_id, user_id, logged_by_id,
                activity_id, hours, comments, spent_on, start_time, end_time,
                ongoing, overridden_costs, custom_data, created_at, updated_at
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&wids)
        .bind(&uids)
        .bind(&logged_bys)
        .bind(&aids)
        .bind(&hrs)
        .bind(&cmts)
        .bind(&spents)
        .bind(&starts)
        .bind(&ends)
        .bind(&ongoings)
        .bind(&ovrs)
        .bind(&cdatas)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // cost_entries
    struct PendingCostEntry {
        project_id: i64,
        work_package_id: Option<i64>,
        user_id: i64,
        logged_by_id: i64,
        cost_type_id: i64,
        units: f64,
        spent_on: NaiveDate,
        comments: Option<String>,
        overridden_costs: Option<String>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }
    let mut pending_cost_entries: Vec<PendingCostEntry> = Vec::new();
    for ce in &src.cost_entries {
        let Some(&t_pid) = project_id_map.get(&ce.project_id) else {
            continue;
        };
        let Some(&t_uid) = user_id_map.get(&ce.user_id) else {
            continue;
        };
        let Some(&t_ct_id) = cost_type_id_map.get(&ce.cost_type_id) else {
            continue;
        };
        if !ce.units.is_finite() || ce.units <= 0.0 || ce.units > 1_000_000.0 {
            continue;
        }
        let t_logged_by = ce
            .logged_by_id
            .and_then(|l| user_id_map.get(&l).copied())
            .unwrap_or(t_uid);
        let t_wp_id = ce.wp_id.filter(|wid| {
            valid_wp_ids.contains(wid) && wp_project_map.get(wid) == Some(&t_pid)
        });
        let ovr_str = ce
            .overridden_costs
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| format!("{v:.4}"));
        let clean_comment = ce
            .comments
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        pending_cost_entries.push(PendingCostEntry {
            project_id: t_pid,
            work_package_id: t_wp_id,
            user_id: t_uid,
            logged_by_id: t_logged_by,
            cost_type_id: t_ct_id,
            units: ce.units,
            spent_on: ce.spent_on,
            comments: clean_comment,
            overridden_costs: ovr_str,
            created_at: ce.created_at,
            updated_at: ce.updated_at,
        });
    }

    let new_ce_ids = alloc_ids(tx, "cost_entries", pending_cost_entries.len()).await?;
    for (chunk, chunk_ids) in pending_cost_entries
        .chunks(BATCH_SIZE)
        .zip(new_ce_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|r| r.project_id).collect();
        let wids: Vec<Option<i64>> = chunk.iter().map(|r| r.work_package_id).collect();
        let uids: Vec<i64> = chunk.iter().map(|r| r.user_id).collect();
        let logged_bys: Vec<i64> = chunk.iter().map(|r| r.logged_by_id).collect();
        let ctids: Vec<i64> = chunk.iter().map(|r| r.cost_type_id).collect();
        let units: Vec<f64> = chunk.iter().map(|r| r.units).collect();
        let spents: Vec<NaiveDate> = chunk.iter().map(|r| r.spent_on).collect();
        let cmts: Vec<Option<String>> = chunk.iter().map(|r| r.comments.clone()).collect();
        let ovrs: Vec<Option<String>> = chunk.iter().map(|r| r.overridden_costs.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|r| r.updated_at).collect();
        sqlx::query(
            "INSERT INTO cost_entries (
                id, org_id, project_id, work_package_id, user_id, logged_by_id,
                cost_type_id, units, spent_on, comments, overridden_costs, created_at, updated_at
             )
             SELECT u.id, u.org_id, u.project_id, u.work_package_id, u.user_id, u.logged_by_id,
                    u.cost_type_id, u.units, u.spent_on, u.comments,
                    u.overridden_costs::numeric(14,4), u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[], $6::bigint[],
                $7::bigint[], $8::float8[], $9::date[], $10::text[], $11::text[],
                $12::timestamptz[], $13::timestamptz[]
             ) AS u(
                id, org_id, project_id, work_package_id, user_id, logged_by_id,
                cost_type_id, units, spent_on, comments, overridden_costs, created_at, updated_at
             )",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&pids)
        .bind(&wids)
        .bind(&uids)
        .bind(&logged_bys)
        .bind(&ctids)
        .bind(&units)
        .bind(&spents)
        .bind(&cmts)
        .bind(&ovrs)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    // 15d. Dashboards: Grids & Grid Widgets (Grids::MyPage & Grids::Overview -> grids + grid_widgets)
    let mut widgets_by_grid: HashMap<i64, Vec<&LegacyDashboardWidgetRow>> = HashMap::new();
    for gw in &src.dashboard_widgets {
        widgets_by_grid.entry(gw.grid_id).or_default().push(gw);
    }

    struct PendingGrid {
        legacy_id: i64,
        grid_type: &'static str,
        project_id: Option<i64>,
        user_id: Option<i64>,
        name: Option<String>,
        row_count: i32,
        column_count: i32,
        options: Value,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }
    struct PendingGridWidget {
        grid_id: i64,
        widget_key: String,
        identifier: &'static str,
        title: Option<String>,
        start_row: i32,
        end_row: i32,
        start_column: i32,
        end_column: i32,
        options: Value,
    }

    let mut pending_grids: Vec<PendingGrid> = Vec::new();
    let mut seen_my_page_users: HashSet<i64> = HashSet::new();
    let mut seen_overview_projects: HashSet<i64> = HashSet::new();

    for dg in &src.dashboard_grids {
        let (grid_type, t_pid, t_uid) = match dg.grid_type.as_str() {
            "Grids::MyPage" => {
                let Some(uid) = dg.user_id.and_then(|u| user_id_map.get(&u).copied()) else {
                    continue;
                };
                if !seen_my_page_users.insert(uid) {
                    continue;
                }
                ("my_page", None, Some(uid))
            }
            "Grids::Overview" => {
                let Some(pid) = dg.project_id.and_then(|p| project_id_map.get(&p).copied()) else {
                    continue;
                };
                if !seen_overview_projects.insert(pid) {
                    continue;
                }
                ("project_overview", Some(pid), None)
            }
            _ => continue,
        };

        let mut row_count = dg.row_count.clamp(1, 50);
        let mut column_count = dg.column_count.clamp(1, 12);
        if let Some(wlist) = widgets_by_grid.get(&dg.id) {
            for w in wlist {
                if map_legacy_dashboard_widget_identifier(grid_type, &w.identifier).is_some() {
                    let sr = w.start_row.clamp(1, 49);
                    let sc = w.start_column.clamp(1, 11);
                    let er = w.end_row.max(sr + 1).min(50);
                    let ec = w.end_column.max(sc + 1).min(12);
                    row_count = row_count.max(er);
                    column_count = column_count.max(ec);
                }
            }
        }

        pending_grids.push(PendingGrid {
            legacy_id: dg.id,
            grid_type,
            project_id: t_pid,
            user_id: t_uid,
            name: dg.name.clone(),
            row_count,
            column_count,
            options: parse_serialized_options(dg.options.as_deref()),
            created_at: dg.created_at,
            updated_at: dg.updated_at,
        });
    }

    let new_grid_ids = alloc_ids(tx, "grids", pending_grids.len()).await?;
    let mut pending_grid_widgets: Vec<PendingGridWidget> = Vec::new();
    for (idx, pg) in pending_grids.iter().enumerate() {
        let t_grid_id = new_grid_ids[idx];
        let Some(wlist) = widgets_by_grid.get(&pg.legacy_id) else {
            continue;
        };
        for (w_idx, gw) in wlist.iter().enumerate() {
            let Some(mapped_ident) =
                map_legacy_dashboard_widget_identifier(pg.grid_type, &gw.identifier)
            else {
                continue;
            };
            let sr = gw.start_row.clamp(1, pg.row_count.saturating_sub(1).max(1));
            let er = gw.end_row.max(sr + 1).min(pg.row_count + 1);
            let sc = gw.start_column.clamp(1, pg.column_count.saturating_sub(1).max(1));
            let ec = gw.end_column.max(sc + 1).min(pg.column_count + 1);
            let (title, opts) =
                normalize_dashboard_widget_options(mapped_ident, gw.options.as_deref());
            pending_grid_widgets.push(PendingGridWidget {
                grid_id: t_grid_id,
                widget_key: format!("{mapped_ident}_{}", w_idx + 1),
                identifier: mapped_ident,
                title,
                start_row: sr,
                end_row: er,
                start_column: sc,
                end_column: ec,
                options: opts,
            });
        }
    }

    for (chunk, chunk_ids) in pending_grids
        .chunks(BATCH_SIZE)
        .zip(new_grid_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let gtypes: Vec<&str> = chunk.iter().map(|g| g.grid_type).collect();
        let pids: Vec<Option<i64>> = chunk.iter().map(|g| g.project_id).collect();
        let uids: Vec<Option<i64>> = chunk.iter().map(|g| g.user_id).collect();
        let names: Vec<Option<String>> = chunk.iter().map(|g| g.name.clone()).collect();
        let rcnts: Vec<i32> = chunk.iter().map(|g| g.row_count).collect();
        let ccnts: Vec<i32> = chunk.iter().map(|g| g.column_count).collect();
        let opts: Vec<Value> = chunk.iter().map(|g| g.options.clone()).collect();
        let createds: Vec<DateTime<Utc>> = chunk.iter().map(|g| g.created_at).collect();
        let updateds: Vec<DateTime<Utc>> = chunk.iter().map(|g| g.updated_at).collect();
        sqlx::query(
            "INSERT INTO grids (
                id, org_id, grid_type, project_id, user_id, name,
                row_count, column_count, options, created_at, updated_at
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::text[], $4::bigint[], $5::bigint[], $6::text[],
                $7::int4[], $8::int4[], $9::jsonb[], $10::timestamptz[], $11::timestamptz[]
             )
             ON CONFLICT DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&gtypes)
        .bind(&pids)
        .bind(&uids)
        .bind(&names)
        .bind(&rcnts)
        .bind(&ccnts)
        .bind(&opts)
        .bind(&createds)
        .bind(&updateds)
        .execute(&mut **tx)
        .await?;
    }

    let new_gw_ids = alloc_ids(tx, "grid_widgets", pending_grid_widgets.len()).await?;
    for (chunk, chunk_ids) in pending_grid_widgets
        .chunks(BATCH_SIZE)
        .zip(new_gw_ids.chunks(BATCH_SIZE))
    {
        let ids = chunk_ids.to_vec();
        let orgs = vec![org_id; chunk.len()];
        let gids: Vec<i64> = chunk.iter().map(|w| w.grid_id).collect();
        let wkeys: Vec<String> = chunk.iter().map(|w| w.widget_key.clone()).collect();
        let idents: Vec<&str> = chunk.iter().map(|w| w.identifier).collect();
        let titles: Vec<Option<String>> = chunk.iter().map(|w| w.title.clone()).collect();
        let srows: Vec<i32> = chunk.iter().map(|w| w.start_row).collect();
        let erows: Vec<i32> = chunk.iter().map(|w| w.end_row).collect();
        let scols: Vec<i32> = chunk.iter().map(|w| w.start_column).collect();
        let ecols: Vec<i32> = chunk.iter().map(|w| w.end_column).collect();
        let opts: Vec<Value> = chunk.iter().map(|w| w.options.clone()).collect();
        sqlx::query(
            "INSERT INTO grid_widgets (
                id, org_id, grid_id, widget_key, identifier, title,
                start_row, end_row, start_column, end_column, options
             )
             SELECT * FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::text[], $6::text[],
                $7::int4[], $8::int4[], $9::int4[], $10::int4[], $11::jsonb[]
             )
             ON CONFLICT (org_id, grid_id, widget_key) DO NOTHING",
        )
        .bind(&ids)
        .bind(&orgs)
        .bind(&gids)
        .bind(&wkeys)
        .bind(&idents)
        .bind(&titles)
        .bind(&srows)
        .bind(&erows)
        .bind(&scols)
        .bind(&ecols)
        .bind(&opts)
        .execute(&mut **tx)
        .await?;
    }

    // 16. Calibrate PostgreSQL sequences across ALL migrated tables (incl. organizations + 14 v3 tables)
    let seq_tables = [
        "organizations",
        "users",
        "user_credentials",
        "auth_providers",
        "external_identities",
        "groups",
        "group_members",
        "roles",
        "role_permissions",
        "projects",
        "project_memberships",
        "project_member_roles",
        "wp_types",
        "wp_statuses",
        "priorities",
        "categories",
        "versions",
        "sprints",
        "non_working_days",
        "workflows",
        "custom_fields",
        "custom_field_options",
        "work_packages",
        "work_package_relations",
        "journals",
        "journal_changes",
        "attachments",
        "watchers",
        "saved_queries",
        "boards",
        "board_columns",
        "board_cards",
        // v3 tables
        "wikis",
        "wiki_pages",
        "wiki_contents",
        "wiki_content_revisions",
        "wiki_redirects",
        "time_entry_activities",
        "project_time_entry_activities",
        "hourly_rates",
        "cost_types",
        "cost_rates",
        "time_entries",
        "cost_entries",
        "grids",
        "grid_widgets",
    ];
    let mut calibrated = Vec::with_capacity(seq_tables.len());
    for tbl in seq_tables {
        let sql = format!(
            "SELECT setval(pg_get_serial_sequence('{tbl}', 'id'), COALESCE((SELECT MAX(id) FROM {tbl}), 1), TRUE)"
        );
        let _: i64 = sqlx::query_scalar(&sql).fetch_one(&mut **tx).await?;
        calibrated.push(tbl.to_string());
    }
    report.sequences_calibrated = calibrated;

    // Update migrated/skipped counts in report so migrated + skipped == source_count
    let set_counts = |map: &mut BTreeMap<String, TableCountEntry>,
                      key: &str,
                      migrated: i64,
                      skipped_override: Option<i64>| {
        let entry = map.entry(key.to_string()).or_default();
        entry.migrated_count = migrated;
        entry.skipped_count = skipped_override.unwrap_or_else(|| (entry.source_count - migrated).max(0));
    };
    set_counts(
        &mut report.tables,
        "users",
        users_to_insert.len() as i64 + reused_existing_users,
        None,
    );
    set_counts(
        &mut report.tables,
        "role_permissions",
        mapped_source_perms,
        Some(dropped_oos_perms),
    );
    set_counts(&mut report.tables, "workflows", wf_rows.len() as i64, None);
    set_counts(
        &mut report.tables,
        "project_memberships",
        mems_to_insert.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "project_member_roles",
        pmr_rows.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "custom_field_options",
        opt_rows.len() as i64,
        None,
    );
    set_counts(&mut report.tables, "work_packages", ordered_wps.len() as i64, None);
    set_counts(
        &mut report.tables,
        "work_package_relations",
        rel_rows.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "journals",
        prepared_journals.len() as i64,
        None,
    );
    report.tables.insert(
        "journal_changes".to_string(),
        TableCountEntry {
            source_count: jc_rows.len() as i64,
            migrated_count: jc_rows.len() as i64,
            skipped_count: 0,
        },
    );
    set_counts(
        &mut report.tables,
        "attachments",
        verified_atts.len() as i64,
        None,
    );
    set_counts(&mut report.tables, "watchers", w_rows.len() as i64, None);
    set_counts(
        &mut report.tables,
        "saved_queries",
        sq_rows.len() as i64,
        None,
    );
    set_counts(&mut report.tables, "working_days", wd_migrated, None);
    set_counts(
        &mut report.tables,
        "non_working_days",
        nwd_rows.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "sprints",
        pending_sprints.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "boards",
        pending_boards.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "board_columns",
        pending_cols.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "board_cards",
        pending_cards.len() as i64,
        None,
    );
    set_counts(&mut report.tables, "wikis", pending_wikis.len() as i64, None);
    set_counts(
        &mut report.tables,
        "wiki_pages",
        prepared_wiki_pages.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "wiki_contents",
        pending_wc.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "wiki_content_revisions",
        pending_revs.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "wiki_redirects",
        pending_redirects.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "time_entry_activities",
        tea_migrated_count,
        None,
    );
    set_counts(
        &mut report.tables,
        "project_time_entry_activities",
        pending_ptea.len() as i64,
        None,
    );
    set_counts(&mut report.tables, "cost_types", ct_migrated_count, None);
    set_counts(
        &mut report.tables,
        "hourly_rates",
        pending_hr.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "cost_rates",
        pending_cr.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "time_entries",
        pending_time_entries.len() as i64,
        None,
    );
    set_counts(
        &mut report.tables,
        "cost_entries",
        pending_cost_entries.len() as i64,
        None,
    );
    set_counts(&mut report.tables, "grids", pending_grids.len() as i64, None);
    set_counts(
        &mut report.tables,
        "grid_widgets",
        pending_grid_widgets.len() as i64,
        None,
    );

    Ok(())
}
