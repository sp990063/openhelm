use crate::dry_run::run_dry_run_probe;
use crate::files::{
    resolve_source_attachment_path, stream_copy_and_verify_attachment, SourceAttachmentSpec,
};
use crate::report::{MigrateConfig, MigrationReport, MissingAttachment, TableCountEntry};
use crate::schema_probe::SchemaProfile;
use crate::transforms::{
    aggregate_custom_values, build_ltree_paths, classify_legacy_module, compute_wp_journal_diffs,
    convert_legacy_query, derive_field_key, html_or_textile_to_markdown, map_field_format,
    map_legacy_permission, map_project_status_code, map_role_type, map_user_status,
    normalize_journal_validity_periods, normalize_legacy_relation, sanitize_attachment_filename,
    CustomFieldMeta, ModuleDisposition, QueryIdMaps, WpJournalSnapshot,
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
}

#[derive(Debug, FromRow)]
struct LegacyAttachmentRow {
    id: i64,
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
    project_id: Option<i64>,
    name: String,
    filters: Option<String>,
    user_id: i64,
    public: bool,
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
    watchers: Vec<(i64, i64)>,
    queries: Vec<LegacyQueryRow>,
}

async fn load_source_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    profile: &SchemaProfile,
) -> anyhow::Result<SourceSnapshot> {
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
    let force_pw_expr = if profile.has_col("users", "force_password_change") {
        "COALESCE(u.force_password_change, FALSE)"
    } else {
        "FALSE"
    };

    let users_sql = format!(
        "SELECT u.id, COALESCE(u.login, '') AS login, COALESCE(u.firstname, '') AS firstname,
                COALESCE(u.lastname, '') AS lastname, COALESCE(u.mail, '') AS mail,
                u.admin, u.status, COALESCE(NULLIF(TRIM(u.language), ''), 'en') AS language,
                u.type AS user_type, {identity_expr} AS identity_url,
                {ldap_expr} AS ldap_auth_source_id,
                u.last_login_on::timestamptz AS last_login_on,
                COALESCE(u.failed_login_count, 0) AS failed_login_count,
                u.last_failed_login_on::timestamptz AS last_failed_login_on,
                COALESCE(u.first_login, TRUE) AS first_login,
                {force_pw_expr} AS force_password_change,
                u.created_at::timestamptz AS created_at,
                u.updated_at::timestamptz AS updated_at
         FROM users u
         WHERE u.type = 'User'
            OR (u.type IN ('DeletedUser', 'SystemUser', 'AnonymousUser') AND (
                 EXISTS (SELECT 1 FROM work_packages wp WHERE wp.author_id = u.id OR wp.assigned_to_id = u.id OR wp.responsible_id = u.id)
                 OR EXISTS (SELECT 1 FROM journals j WHERE j.user_id = u.id)
                 OR EXISTS (SELECT 1 FROM attachments a WHERE a.author_id = u.id)
                 OR EXISTS (SELECT 1 FROM queries q WHERE q.user_id = u.id)
            ))
         ORDER BY u.id ASC"
    );

    let users: Vec<LegacyUserRow> = sqlx::query_as(&users_sql).fetch_all(&mut **tx).await?;

    let groups_sql = format!(
        "SELECT u.id, COALESCE(u.login, '') AS login, COALESCE(u.firstname, '') AS firstname,
                COALESCE(u.lastname, '') AS lastname, COALESCE(u.mail, '') AS mail,
                u.admin, u.status, COALESCE(NULLIF(TRIM(u.language), ''), 'en') AS language,
                u.type AS user_type, {identity_expr} AS identity_url,
                {ldap_expr} AS ldap_auth_source_id,
                u.last_login_on::timestamptz AS last_login_on,
                COALESCE(u.failed_login_count, 0) AS failed_login_count,
                u.last_failed_login_on::timestamptz AS last_failed_login_on,
                COALESCE(u.first_login, TRUE) AS first_login,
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

    let roles: Vec<LegacyRoleRow> = sqlx::query_as(
        "SELECT id, name, type AS role_type, builtin, position,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM roles ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let role_permissions = sqlx::query_as("SELECT role_id, permission FROM role_permissions")
        .fetch_all(&mut **tx)
        .await?;

    let projects: Vec<LegacyProjectRow> = sqlx::query_as(
        "SELECT id, name, description, public, parent_id, identifier, active,
                status_code, status_explanation,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM projects ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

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

    let members: Vec<LegacyMemberRow> = sqlx::query_as(
        "SELECT id, user_id, project_id, entity_type, entity_id,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM members ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let member_roles = sqlx::query_as(
        "SELECT id, member_id, role_id, inherited_from FROM member_roles ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    // Types
    let types: Vec<LegacyTypeRow> = sqlx::query_as(
        "SELECT t.id, t.name, COALESCE(c.hexcode, '#1A67A3') AS color, t.position, t.is_default,
                t.is_milestone, t.is_in_roadmap, t.is_standard, t.description,
                t.attribute_groups, t.created_at::timestamptz AS created_at,
                t.updated_at::timestamptz AS updated_at
         FROM types t
         LEFT JOIN colors c ON c.id = t.color_id
         ORDER BY t.id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    // Statuses (handle category vs is_closed drift)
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
    let statuses_sql = format!(
        "SELECT s.id, s.name, COALESCE(c.hexcode, '#1A67A3') AS color, s.position, s.is_default,
                {is_closed_expr} AS is_closed, COALESCE(s.is_readonly, FALSE) AS is_readonly,
                COALESCE(s.excluded_from_totals, FALSE) AS excluded_from_totals,
                COALESCE(s.default_done_ratio, 0) AS default_done_ratio, {cat_expr} AS category,
                s.created_at::timestamptz AS created_at, s.updated_at::timestamptz AS updated_at
         FROM statuses s
         LEFT JOIN colors c ON c.id = s.color_id
         ORDER BY s.id ASC"
    );
    let statuses: Vec<LegacyStatusRow> = sqlx::query_as(&statuses_sql).fetch_all(&mut **tx).await?;

    let priorities: Vec<LegacyPriorityRow> = sqlx::query_as(
        "SELECT e.id, e.name, COALESCE(c.hexcode, '#737373') AS color, e.position, e.is_default,
                e.active, e.created_at::timestamptz AS created_at, e.updated_at::timestamptz AS updated_at
         FROM enumerations e
         LEFT JOIN colors c ON c.id = e.color_id
         WHERE e.type = 'IssuePriority'
         ORDER BY e.id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let categories: Vec<LegacyCategoryRow> = sqlx::query_as(
        "SELECT id, project_id, name, assigned_to_id,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM categories ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let versions: Vec<LegacyVersionRow> = sqlx::query_as(
        "SELECT id, project_id, name, description, start_date, effective_date,
                status, sharing, wiki_page_title,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM versions ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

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

    // Custom fields (handle settings JSONB vs direct cols drift)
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
    let cf_sql = format!(
        "SELECT id, type AS raw_type, name, field_format, is_required, is_for_all, is_filter,
                searchable, editable, multi_value, admin_only, default_value, position,
                {cf_settings_expr} AS settings_json, {cf_regexp_expr} AS regexp,
                {cf_min_expr} AS min_length, {cf_max_expr} AS max_length,
                {cf_rtl_expr} AS content_right_to_left,
                {cf_non_open_expr} AS allow_non_open_versions,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM custom_fields ORDER BY id ASC"
    );
    let custom_fields: Vec<LegacyCustomFieldRow> =
        sqlx::query_as(&cf_sql).fetch_all(&mut **tx).await?;

    let custom_options = sqlx::query_as(
        "SELECT id, custom_field_id, value, position, COALESCE(default_value, FALSE), created_at::timestamptz
         FROM custom_options ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let custom_fields_projects =
        sqlx::query_as("SELECT custom_field_id, project_id FROM custom_fields_projects")
            .fetch_all(&mut **tx)
            .await?;

    let custom_fields_types =
        sqlx::query_as("SELECT custom_field_id, type_id FROM custom_fields_types")
            .fetch_all(&mut **tx)
            .await?;

    let custom_values = sqlx::query_as(
        "SELECT customized_type, customized_id, custom_field_id, value
         FROM custom_values
         WHERE customized_type IN ('WorkPackage', 'Project') AND value IS NOT NULL
         ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    // Work Packages
    let work_packages: Vec<LegacyWpRow> = sqlx::query_as(
        "SELECT id, type_id, project_id, subject, description, start_date, due_date, duration,
                category_id, status_id, assigned_to_id, priority_id, version_id, author_id,
                lock_version, COALESCE(done_ratio, 0) AS done_ratio, derived_done_ratio,
                estimated_hours::double precision AS estimated_hours,
                derived_estimated_hours::double precision AS derived_estimated_hours,
                derived_remaining_hours::double precision AS remaining_hours,
                parent_id, responsible_id, schedule_manually, ignore_non_working_days,
                created_at::timestamptz AS created_at, updated_at::timestamptz AS updated_at
         FROM work_packages ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let relations: Vec<LegacyRelationRow> = sqlx::query_as(
        "SELECT from_id, to_id, relation_type, lag, description,
                created_at::timestamptz AS created_at
         FROM relations ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    // Journals
    let journals: Vec<LegacyJournalRow> = sqlx::query_as(
        "SELECT j.id, j.journable_id, j.user_id, j.notes, COALESCE(j.restricted, FALSE) AS restricted,
                j.version, COALESCE(j.cause, '{}'::jsonb) AS cause,
                j.created_at::timestamptz AS created_at, j.updated_at::timestamptz AS updated_at,
                wj.type_id AS wp_type_id, wj.status_id AS wp_status_id, wj.priority_id AS wp_priority_id,
                wj.category_id AS wp_category_id, wj.version_id AS wp_version_id,
                wj.assigned_to_id AS wp_assigned_to_id, wj.responsible_id AS wp_responsible_id,
                wj.parent_id AS wp_parent_id, wj.subject AS wp_subject, wj.description AS wp_description,
                wj.start_date AS wp_start_date, wj.due_date AS wp_due_date, wj.duration AS wp_duration,
                wj.done_ratio AS wp_done_ratio, wj.estimated_hours::double precision AS wp_estimated_hours
         FROM journals j
         LEFT JOIN work_package_journals wj ON j.data_type = 'WorkPackageJournal' AND wj.id = j.data_id
         WHERE j.journable_type = 'WorkPackage'
         ORDER BY j.journable_id ASC, j.version ASC, j.id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let mut customizable_journals: HashMap<i64, Vec<(i64, Option<String>)>> = HashMap::new();
    if profile.has_table("customizable_journals") {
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
    if profile.has_table("attachable_journals") {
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

    let file_col_expr = if profile.has_col("attachments", "file") {
        "file"
    } else {
        "NULL::text"
    };
    let att_sql = format!(
        "SELECT id, COALESCE(container_id, 0) AS container_id, filename,
                COALESCE(disk_filename, '') AS disk_filename,
                COALESCE(filesize, 0)::bigint AS filesize,
                COALESCE(content_type, 'application/octet-stream') AS content_type,
                COALESCE(downloads, 0) AS downloads, author_id, description,
                {file_col_expr} AS file_col, created_at::timestamptz AS created_at
         FROM attachments
         WHERE container_type = 'WorkPackage'
         ORDER BY id ASC"
    );
    let attachments: Vec<LegacyAttachmentRow> =
        sqlx::query_as(&att_sql).fetch_all(&mut **tx).await?;

    let watchers = sqlx::query_as(
        "SELECT watchable_id, user_id FROM watchers
         WHERE watchable_type = 'WorkPackage'
         ORDER BY id ASC",
    )
    .fetch_all(&mut **tx)
    .await?;

    let has_views = profile.has_table("views");
    let queries_sql = if has_views {
        "SELECT q.project_id, q.name, q.filters, q.user_id, q.public,
                q.column_names, q.sort_criteria, q.group_by, q.display_sums,
                q.timeline_visible, q.show_hierarchies, q.include_subprojects,
                q.starred, q.timeline_zoom_level, v.options AS view_options,
                q.created_at::timestamptz AS created_at, q.updated_at::timestamptz AS updated_at
         FROM queries q
         LEFT JOIN LATERAL (
             SELECT options FROM views WHERE query_id = q.id ORDER BY id ASC LIMIT 1
         ) v ON TRUE
         ORDER BY q.id ASC"
    } else {
        "SELECT q.project_id, q.name, q.filters, q.user_id, q.public,
                q.column_names, q.sort_criteria, q.group_by, q.display_sums,
                q.timeline_visible, q.show_hierarchies, q.include_subprojects,
                q.starred, q.timeline_zoom_level, NULL::jsonb AS view_options,
                q.created_at::timestamptz AS created_at, q.updated_at::timestamptz AS updated_at
         FROM queries q
         ORDER BY q.id ASC"
    };
    let queries: Vec<LegacyQueryRow> = sqlx::query_as(queries_sql).fetch_all(&mut **tx).await?;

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
    let mut existing_user_by_login: HashMap<String, i64> =
        existing_users.into_iter().map(|(id, l)| (l, id)).collect();

    let mut user_id_map: HashMap<i64, i64> = HashMap::new();
    let mut user_login_by_legacy_id: HashMap<i64, String> = HashMap::new();
    let mut users_to_insert = Vec::new();
    for u in &src.users {
        let mut login = if u.user_type == "User" && !u.login.trim().is_empty() {
            u.login.trim().to_ascii_lowercase()
        } else {
            format!("deleted_user_{}", u.id)
        };
        if let Some(&existing_id) = existing_user_by_login.get(&login) {
            user_id_map.insert(u.id, existing_id);
            user_login_by_legacy_id.insert(u.id, login);
            continue;
        }
        if existing_user_by_login.contains_key(&login) {
            login = format!("{login}_{}", u.id);
        }
        existing_user_by_login.insert(login.clone(), -1);
        user_login_by_legacy_id.insert(u.id, login.clone());
        users_to_insert.push((u, login));
    }

    let new_user_ids = alloc_ids(tx, "users", users_to_insert.len()).await?;
    for (idx, (u, login)) in users_to_insert.iter().enumerate() {
        let tid = new_user_ids[idx];
        user_id_map.insert(u.id, tid);
        existing_user_by_login.insert(login.clone(), tid);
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
        if (r.builtin == 1 || r.builtin == 2) && role_by_builtin.contains_key(&r.builtin) {
            role_id_map.insert(r.id, role_by_builtin[&r.builtin]);
            continue;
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
    let mut dropped_oos_perms = 0_i64;
    for (rid, perm) in &src.role_permissions {
        let Some(&t_rid) = role_id_map.get(rid) else {
            continue;
        };
        if let Some(mapped) = map_legacy_permission(perm) {
            perms_by_role.entry(t_rid).or_default().insert(mapped);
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
            .map(|t| {
                t.attribute_groups
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or_else(|| json!([]))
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
            let tid = project_id_map[&p.id];
            let tparent = p.parent_id.and_then(|pid| project_id_map.get(&pid).copied());
            (tid, tparent)
        })
        .collect();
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
        let ids: Vec<i64> = chunk.iter().map(|p| project_id_map[&p.id]).collect();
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
        let ids: Vec<i64> = chunk.iter().map(|w| w.id).collect();
        let orgs = vec![org_id; chunk.len()];
        let pids: Vec<i64> = chunk.iter().map(|w| project_id_map[&w.project_id]).collect();
        let tids: Vec<i64> = chunk.iter().map(|w| type_id_map[&w.type_id]).collect();
        let sids: Vec<i64> = chunk.iter().map(|w| status_id_map[&w.status_id]).collect();
        let prios: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| w.priority_id.and_then(|p| priority_id_map.get(&p).copied()))
            .collect();
        let cats: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| w.category_id.and_then(|c| category_id_map.get(&c).copied()))
            .collect();
        let vers: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| w.version_id.and_then(|v| version_id_map.get(&v).copied()))
            .collect();
        let authors: Vec<i64> = chunk.iter().map(|w| user_id_map[&w.author_id]).collect();
        let assignees: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| w.assigned_to_id.and_then(|u| user_id_map.get(&u).copied()))
            .collect();
        let responsibles: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| w.responsible_id.and_then(|u| user_id_map.get(&u).copied()))
            .collect();
        let parents: Vec<Option<i64>> = chunk
            .iter()
            .map(|w| w.parent_id.filter(|p| valid_wp_ids.contains(p)))
            .collect();
        let paths: Vec<String> = chunk.iter().map(|w| wp_paths[&w.id].clone()).collect();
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
                schedule_manually, ignore_non_working_days, lock_version, custom_data,
                created_at, updated_at
             )
             SELECT u.id, u.org_id, u.project_id, u.type_id, u.status_id, u.priority_id,
                    u.category_id, u.version_id, u.author_id, u.assigned_to_id, u.responsible_id,
                    u.parent_id, u.hierarchy_path::ltree, u.subject, u.description, u.start_date,
                    u.due_date, u.duration, u.done_ratio, u.derived_done_ratio, u.estimated_hours,
                    u.derived_estimated_hours, u.remaining_hours, u.schedule_manually,
                    u.ignore_non_working_days, u.lock_version, u.custom_data, u.created_at, u.updated_at
             FROM UNNEST(
                $1::bigint[], $2::bigint[], $3::bigint[], $4::bigint[], $5::bigint[], $6::bigint[],
                $7::bigint[], $8::bigint[], $9::bigint[], $10::bigint[], $11::bigint[], $12::bigint[],
                $13::text[], $14::text[], $15::text[], $16::date[], $17::date[], $18::int4[],
                $19::int4[], $20::int4[], $21::float8[], $22::float8[], $23::float8[],
                $24::boolean[], $25::boolean[], $26::int4[], $27::jsonb[],
                $28::timestamptz[], $29::timestamptz[]
             ) AS u(
                id, org_id, project_id, type_id, status_id, priority_id, category_id, version_id,
                author_id, assigned_to_id, responsible_id, parent_id, hierarchy_path, subject,
                description, start_date, due_date, duration, done_ratio, derived_done_ratio,
                estimated_hours, derived_estimated_hours, remaining_hours, schedule_manually,
                ignore_non_working_days, lock_version, custom_data, created_at, updated_at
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

    // 12. Attachments (streaming 64 KiB copy + SHA-256 verification before DB insert)
    let mut att_audit = crate::report::AttachmentsAudit::default();
    struct VerifiedAttachment {
        target_id: i64,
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
    let mut att_candidates = Vec::new();
    for att in &src.attachments {
        if !valid_wp_ids.contains(&att.container_id) {
            continue;
        }
        let Some(&t_author) = user_id_map.get(&att.author_id) else {
            continue;
        };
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
        let Some(src_path) = found_path else {
            att_audit.missing_on_disk += 1;
            att_audit.missing_files.push(MissingAttachment {
                id: att.id,
                container_id: att.container_id,
                filename: att.filename.clone(),
                expected_path,
                reason: "source file not found on disk".to_string(),
            });
            continue;
        };
        let safe_name = sanitize_attachment_filename(&att.filename);
        let rel_path = format!("{org_id}/wp/{}/{}_{}", att.container_id, att.id, safe_name);
        let (written_bytes, sha256, final_path) =
            stream_copy_and_verify_attachment(&src_path, &cfg.target_files, &rel_path).await?;
        created_files.push(final_path);
        if att.filesize > 0 && written_bytes != att.filesize {
            att_audit.size_mismatches += 1;
        }
        att_audit.copied_and_verified += 1;
        att_audit.bytes_copied += written_bytes as u64;
        att_candidates.push((att, rel_path, written_bytes, sha256, t_author));
    }

    let new_att_ids = alloc_ids(tx, "attachments", att_candidates.len()).await?;
    let mut att_id_map: HashMap<i64, i64> = HashMap::new();
    let mut verified_atts = Vec::with_capacity(att_candidates.len());
    for (idx, (att, rel_path, written_bytes, sha256, t_author)) in
        att_candidates.into_iter().enumerate()
    {
        let tid = new_att_ids[idx];
        att_id_map.insert(att.id, tid);
        verified_atts.push(VerifiedAttachment {
            target_id: tid,
            container_id: att.container_id,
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
        let ctypes = vec!["WorkPackage"; chunk.len()];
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
            let tid = j_id_iter.next().unwrap();
            let (lower, upper) = periods[idx];
            let t_uid = user_id_map[&j.user_id];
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
                Some(WpJournalSnapshot {
                    type_id: type_id_map[&raw_type],
                    status_id: status_id_map[&raw_status],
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

    // 14. Watchers
    let mut w_rows = Vec::new();
    let mut seen_w = HashSet::new();
    for (wp_id, uid) in &src.watchers {
        if valid_wp_ids.contains(wp_id) {
            if let Some(&t_uid) = user_id_map.get(uid) {
                if seen_w.insert((*wp_id, t_uid)) {
                    w_rows.push((*wp_id, t_uid));
                }
            }
        }
    }
    for chunk in w_rows.chunks(BATCH_SIZE) {
        let orgs = vec![org_id; chunk.len()];
        let wtypes = vec!["WorkPackage"; chunk.len()];
        let wids: Vec<i64> = chunk.iter().map(|r| r.0).collect();
        let uids: Vec<i64> = chunk.iter().map(|r| r.1).collect();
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
    for q in &src.queries {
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

    // 16. Calibrate PostgreSQL sequences across ALL migrated tables
    let seq_tables = [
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

    // Update migrated counts in report
    let set_counts = |map: &mut BTreeMap<String, TableCountEntry>,
                      key: &str,
                      migrated: i64,
                      skipped_override: Option<i64>| {
        let entry = map.entry(key.to_string()).or_default();
        entry.migrated_count = migrated;
        if let Some(sk) = skipped_override {
            entry.skipped_count = sk;
        }
    };
    set_counts(
        &mut report.tables,
        "role_permissions",
        rp_rows.len() as i64,
        Some(dropped_oos_perms),
    );
    set_counts(&mut report.tables, "work_packages", ordered_wps.len() as i64, Some(0));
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
    set_counts(
        &mut report.tables,
        "journal_changes",
        jc_rows.len() as i64,
        Some(0),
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
        Some(0),
    );

    Ok(())
}
