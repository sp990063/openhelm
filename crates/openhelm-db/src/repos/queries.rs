use crate::{CustomFieldRepo, DbError, ProjectRbacRepo, ProjectRepo, WorkPackageHydratedRow};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, NaiveDate, Utc};
use openhelm_core::{validate_pg_date, validate_pg_timestamptz};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sea_query::{Alias, Condition, Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_binder::SqlxBinder;
use sqlx::{FromRow, PgPool};
use std::collections::HashMap;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct SavedQueryRow {
    pub id: i64,
    pub org_id: i64,
    pub project_id: Option<i64>,
    pub user_id: i64,
    pub name: String,
    pub is_public: bool,
    pub starred: bool,
    pub include_subprojects: bool,
    pub show_hierarchies: bool,
    pub display_sums: bool,
    pub filters: Value,
    pub columns: Value,
    pub sort_by: Value,
    pub group_by: Option<String>,
    pub timeline_visible: bool,
    pub timeline_zoom_level: Option<String>,
    pub timestamps: Value,
    pub options: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct CreateSavedQuery {
    pub project_id: Option<i64>,
    pub user_id: i64,
    pub name: String,
    pub is_public: bool,
    pub starred: bool,
    pub include_subprojects: bool,
    pub show_hierarchies: bool,
    pub display_sums: bool,
    pub filters: Value,
    pub columns: Value,
    pub sort_by: Value,
    pub group_by: Option<String>,
    pub timeline_visible: bool,
    pub timeline_zoom_level: Option<String>,
    pub timestamps: Value,
    pub options: Value,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateSavedQuery {
    pub name: Option<String>,
    pub is_public: Option<bool>,
    pub starred: Option<bool>,
    pub include_subprojects: Option<bool>,
    pub show_hierarchies: Option<bool>,
    pub display_sums: Option<bool>,
    pub filters: Option<Value>,
    pub columns: Option<Value>,
    pub sort_by: Option<Value>,
    pub group_by: Option<Option<String>>,
    pub timeline_visible: Option<bool>,
    pub timeline_zoom_level: Option<Option<String>>,
    pub timestamps: Option<Value>,
    pub options: Option<Value>,
}

pub struct SavedQueryRepo;

impl SavedQueryRepo {
    pub async fn list_visible(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        project_id: Option<i64>,
        visible_project_ids: Option<&[i64]>,
    ) -> Result<Vec<SavedQueryRow>, DbError> {
        let rows = if let Some(pid) = project_id {
            sqlx::query_as::<_, SavedQueryRow>(
                "SELECT id, org_id, project_id, user_id, name, is_public, starred,
                        include_subprojects, show_hierarchies, display_sums,
                        filters, columns, sort_by, group_by, timeline_visible,
                        timeline_zoom_level, timestamps, options, created_at, updated_at
                 FROM saved_queries
                 WHERE org_id = $1
                   AND (user_id = $2 OR is_public = TRUE)
                   AND (project_id = $3 OR project_id IS NULL)
                 ORDER BY starred DESC, name ASC, id ASC",
            )
            .bind(org_id)
            .bind(user_id)
            .bind(pid)
            .fetch_all(pool)
            .await?
        } else if let Some(visible_pids) = visible_project_ids {
            sqlx::query_as::<_, SavedQueryRow>(
                "SELECT id, org_id, project_id, user_id, name, is_public, starred,
                        include_subprojects, show_hierarchies, display_sums,
                        filters, columns, sort_by, group_by, timeline_visible,
                        timeline_zoom_level, timestamps, options, created_at, updated_at
                 FROM saved_queries
                 WHERE org_id = $1
                   AND (user_id = $2 OR is_public = TRUE)
                   AND (project_id IS NULL OR project_id = ANY($3))
                 ORDER BY starred DESC, name ASC, id ASC",
            )
            .bind(org_id)
            .bind(user_id)
            .bind(visible_pids)
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query_as::<_, SavedQueryRow>(
                "SELECT id, org_id, project_id, user_id, name, is_public, starred,
                        include_subprojects, show_hierarchies, display_sums,
                        filters, columns, sort_by, group_by, timeline_visible,
                        timeline_zoom_level, timestamps, options, created_at, updated_at
                 FROM saved_queries
                 WHERE org_id = $1
                   AND (user_id = $2 OR is_public = TRUE)
                   AND project_id IS NULL
                 ORDER BY starred DESC, name ASC, id ASC",
            )
            .bind(org_id)
            .bind(user_id)
            .fetch_all(pool)
            .await?
        };
        Ok(rows)
    }

    pub async fn get_by_id(
        pool: &PgPool,
        org_id: i64,
        query_id: i64,
    ) -> Result<Option<SavedQueryRow>, DbError> {
        let row = sqlx::query_as::<_, SavedQueryRow>(
            "SELECT id, org_id, project_id, user_id, name, is_public, starred,
                    include_subprojects, show_hierarchies, display_sums,
                    filters, columns, sort_by, group_by, timeline_visible,
                    timeline_zoom_level, timestamps, options, created_at, updated_at
             FROM saved_queries
             WHERE org_id = $1 AND id = $2",
        )
        .bind(org_id)
        .bind(query_id)
        .fetch_optional(pool)
        .await?;
        Ok(row)
    }

    pub async fn create(
        pool: &PgPool,
        org_id: i64,
        input: CreateSavedQuery,
    ) -> Result<SavedQueryRow, DbError> {
        if input.name.trim().is_empty() {
            return Err(DbError::Validation("Query name cannot be empty".into()));
        }
        if let Some(pid) = input.project_id {
            if ProjectRepo::get_by_id(pool, org_id, pid).await?.is_none() {
                return Err(DbError::NotFound("Project"));
            }
        }
        let row = sqlx::query_as::<_, SavedQueryRow>(
            "INSERT INTO saved_queries (
                org_id, project_id, user_id, name, is_public, starred,
                include_subprojects, show_hierarchies, display_sums,
                filters, columns, sort_by, group_by, timeline_visible,
                timeline_zoom_level, timestamps, options
             )
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
             RETURNING id, org_id, project_id, user_id, name, is_public, starred,
                       include_subprojects, show_hierarchies, display_sums,
                       filters, columns, sort_by, group_by, timeline_visible,
                       timeline_zoom_level, timestamps, options, created_at, updated_at",
        )
        .bind(org_id)
        .bind(input.project_id)
        .bind(input.user_id)
        .bind(input.name.trim())
        .bind(input.is_public)
        .bind(input.starred)
        .bind(input.include_subprojects)
        .bind(input.show_hierarchies)
        .bind(input.display_sums)
        .bind(input.filters)
        .bind(input.columns)
        .bind(input.sort_by)
        .bind(input.group_by)
        .bind(input.timeline_visible)
        .bind(input.timeline_zoom_level)
        .bind(input.timestamps)
        .bind(input.options)
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn update(
        pool: &PgPool,
        org_id: i64,
        query_id: i64,
        input: UpdateSavedQuery,
    ) -> Result<SavedQueryRow, DbError> {
        let existing = Self::get_by_id(pool, org_id, query_id)
            .await?
            .ok_or(DbError::NotFound("SavedQuery"))?;

        let name = match input.name {
            Some(n) => {
                if n.trim().is_empty() {
                    return Err(DbError::Validation("Query name cannot be empty".into()));
                }
                n.trim().to_string()
            }
            None => existing.name,
        };

        let row = sqlx::query_as::<_, SavedQueryRow>(
            "UPDATE saved_queries
             SET name = $3,
                 is_public = $4,
                 starred = $5,
                 include_subprojects = $6,
                 show_hierarchies = $7,
                 display_sums = $8,
                 filters = $9,
                 columns = $10,
                 sort_by = $11,
                 group_by = $12,
                 timeline_visible = $13,
                 timeline_zoom_level = $14,
                 timestamps = $15,
                 options = $16,
                 updated_at = NOW()
             WHERE org_id = $1 AND id = $2
             RETURNING id, org_id, project_id, user_id, name, is_public, starred,
                       include_subprojects, show_hierarchies, display_sums,
                       filters, columns, sort_by, group_by, timeline_visible,
                       timeline_zoom_level, timestamps, options, created_at, updated_at",
        )
        .bind(org_id)
        .bind(query_id)
        .bind(name)
        .bind(input.is_public.unwrap_or(existing.is_public))
        .bind(input.starred.unwrap_or(existing.starred))
        .bind(input.include_subprojects.unwrap_or(existing.include_subprojects))
        .bind(input.show_hierarchies.unwrap_or(existing.show_hierarchies))
        .bind(input.display_sums.unwrap_or(existing.display_sums))
        .bind(input.filters.unwrap_or(existing.filters))
        .bind(input.columns.unwrap_or(existing.columns))
        .bind(input.sort_by.unwrap_or(existing.sort_by))
        .bind(input.group_by.unwrap_or(existing.group_by))
        .bind(input.timeline_visible.unwrap_or(existing.timeline_visible))
        .bind(input.timeline_zoom_level.unwrap_or(existing.timeline_zoom_level))
        .bind(input.timestamps.unwrap_or(existing.timestamps))
        .bind(input.options.unwrap_or(existing.options))
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    pub async fn delete(pool: &PgPool, org_id: i64, query_id: i64) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM saved_queries WHERE org_id = $1 AND id = $2")
            .bind(org_id)
            .bind(query_id)
            .execute(pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::NotFound("SavedQuery"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WpFilterSpec {
    pub field: String,
    pub operator: String,
    #[serde(default)]
    pub values: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct WpQueryParams {
    pub project_id: Option<i64>,
    pub include_subprojects: bool,
    pub module: Option<String>,
    pub filters: Vec<WpFilterSpec>,
    pub sort_by: Vec<(String, String)>,
    pub group_by: Option<String>,
    pub show_hierarchies: bool,
    pub show_sums: bool,
    pub timestamps: Vec<DateTime<Utc>>,
    pub cursor: Option<String>,
    pub offset: Option<i64>,
    pub limit: i64,
}

impl Default for WpQueryParams {
    fn default() -> Self {
        Self {
            project_id: None,
            include_subprojects: true,
            module: None,
            filters: Vec::new(),
            sort_by: vec![("id".to_string(), "desc".to_string())],
            group_by: None,
            show_hierarchies: false,
            show_sums: false,
            timestamps: Vec::new(),
            cursor: None,
            offset: None,
            limit: 50,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeysetCursor {
    last_id: i64,
    last_hierarchy_path: Option<String>,
    offset_fallback: Option<i64>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WpSumsRow {
    pub count: i64,
    pub estimated_hours: f64,
    pub remaining_hours: f64,
    pub story_points: i64,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WpGroupSumRow {
    pub group_key: Option<String>,
    pub count: i64,
    pub estimated_hours: f64,
    pub remaining_hours: f64,
    pub story_points: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WpBaselineSnapshot {
    pub timestamp: DateTime<Utc>,
    pub existed: bool,
    pub status_id: Option<i64>,
    pub type_id: Option<i64>,
    pub priority_id: Option<i64>,
    pub assigned_to_id: Option<i64>,
    pub subject: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub schedule_manually: Option<bool>,
    pub done_ratio: Option<i32>,
    pub estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub custom_data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WpQueryResult {
    pub items: Vec<WorkPackageHydratedRow>,
    pub total: Option<i64>,
    pub has_more: bool,
    pub next_cursor: Option<String>,
    pub sums: Option<WpSumsRow>,
    pub group_sums: Vec<WpGroupSumRow>,
    pub baselines_by_wp: HashMap<i64, Vec<WpBaselineSnapshot>>,
}

#[derive(Debug, Clone, FromRow)]
struct BaselineJournalChangeRow {
    wp_id: i64,
    field_name: String,
    old_value: Option<Value>,
}

pub struct WorkPackageQueryEngine;

impl WorkPackageQueryEngine {
    pub async fn execute(
        pool: &PgPool,
        org_id: i64,
        user_id: i64,
        is_admin: bool,
        params: WpQueryParams,
    ) -> Result<WpQueryResult, DbError> {
        let limit = params.limit.clamp(1, 500);

        let mut required_modules = vec!["work_package_tracking"];
        if let Some(ref m) = params.module {
            let trimmed = m.trim();
            if !trimmed.is_empty() && trimmed != "work_package_tracking" {
                required_modules.push(trimmed);
            }
        }

        let visible_projects = ProjectRbacRepo::list_visible_project_ids_for_modules(
            pool,
            org_id,
            user_id,
            is_admin,
            "view_work_packages",
            &required_modules,
        )
        .await?;

        if visible_projects.is_empty() {
            return Ok(WpQueryResult {
                items: Vec::new(),
                total: Some(0),
                has_more: false,
                next_cursor: None,
                sums: params.show_sums.then_some(WpSumsRow {
                    count: 0,
                    estimated_hours: 0.0,
                    remaining_hours: 0.0,
                    story_points: 0,
                }),
                group_sums: Vec::new(),
                baselines_by_wp: HashMap::new(),
            });
        }

        let mut cond = Condition::all();
        cond = cond.add(Expr::cust_with_values("wp.org_id = $1", [org_id]));
        cond = cond.add(Expr::cust("wp.project_id").is_in(visible_projects));

        if let Some(pid) = params.project_id {
            let proj = ProjectRepo::get_by_id(pool, org_id, pid)
                .await?
                .ok_or(DbError::NotFound("Project"))?;
            if params.include_subprojects {
                cond = cond.add(Expr::cust_with_values(
                    "p.path <@ $1::text::ltree",
                    [proj.path],
                ));
            } else {
                cond = cond.add(Expr::cust_with_values("wp.project_id = $1", [pid]));
            }
        }

        // Load filterable custom fields if any custom_field_<id> filter is present
        let has_cf_filters = params
            .filters
            .iter()
            .any(|f| f.field.starts_with("custom_field_"));
        let cf_map: HashMap<i64, crate::CustomFieldWithOptions> = if has_cf_filters {
            CustomFieldRepo::list(pool, org_id, Some("WorkPackage"))
                .await?
                .into_iter()
                .filter(|c| c.field.is_filter)
                .map(|c| (c.field.id, c))
                .collect()
        } else {
            HashMap::new()
        };

        for f in &params.filters {
            cond = Self::apply_filter(cond, f, user_id, &cf_map)?;
        }

        let decoded_cursor: Option<KeysetCursor> = match &params.cursor {
            Some(raw) if !raw.trim().is_empty() => {
                let bytes = URL_SAFE_NO_PAD
                    .decode(raw.trim())
                    .map_err(|_| DbError::Validation("Invalid cursor".into()))?;
                let c: KeysetCursor = serde_json::from_slice(&bytes)
                    .map_err(|_| DbError::Validation("Invalid cursor payload".into()))?;
                Some(c)
            }
            _ => None,
        };

        // Build base SeaQuery SELECT
        let mut select = Query::select();
        select
            .expr(Expr::cust("wp.id"))
            .expr(Expr::cust("wp.org_id"))
            .expr(Expr::cust("wp.project_id"))
            .expr(Expr::cust("p.identifier AS project_identifier"))
            .expr(Expr::cust("p.name AS project_name"))
            .expr(Expr::cust("wp.type_id"))
            .expr(Expr::cust("t.name AS type_name"))
            .expr(Expr::cust("t.color AS type_color"))
            .expr(Expr::cust("wp.status_id"))
            .expr(Expr::cust("s.name AS status_name"))
            .expr(Expr::cust("s.color AS status_color"))
            .expr(Expr::cust("s.is_closed AS status_is_closed"))
            .expr(Expr::cust("s.is_readonly AS status_is_readonly"))
            .expr(Expr::cust("wp.priority_id"))
            .expr(Expr::cust("pr.name AS priority_name"))
            .expr(Expr::cust("pr.color AS priority_color"))
            .expr(Expr::cust("wp.category_id"))
            .expr(Expr::cust("c.name AS category_name"))
            .expr(Expr::cust("wp.version_id"))
            .expr(Expr::cust("v.name AS version_name"))
            .expr(Expr::cust("wp.author_id"))
            .expr(Expr::cust("ua.login AS author_login"))
            .expr(Expr::cust(
                "TRIM(CONCAT(ua.firstname, ' ', ua.lastname)) AS author_name",
            ))
            .expr(Expr::cust("wp.assigned_to_id"))
            .expr(Expr::cust("uas.login AS assigned_to_login"))
            .expr(Expr::cust(
                "CASE WHEN uas.id IS NOT NULL THEN TRIM(CONCAT(uas.firstname, ' ', uas.lastname)) ELSE NULL END AS assigned_to_name",
            ))
            .expr(Expr::cust("wp.responsible_id"))
            .expr(Expr::cust("wp.parent_id"))
            .expr(Expr::cust("wp.hierarchy_path::text AS hierarchy_path"))
            .expr(Expr::cust("(nlevel(wp.hierarchy_path) - 1)::int4 AS depth"))
            .expr(Expr::cust("wp.subject"))
            .expr(Expr::cust("wp.description"))
            .expr(Expr::cust("wp.start_date"))
            .expr(Expr::cust("wp.due_date"))
            .expr(Expr::cust("wp.duration"))
            .expr(Expr::cust("wp.done_ratio"))
            .expr(Expr::cust("wp.derived_done_ratio"))
            .expr(Expr::cust("wp.estimated_hours"))
            .expr(Expr::cust("wp.derived_estimated_hours"))
            .expr(Expr::cust("wp.remaining_hours"))
            .expr(Expr::cust("wp.schedule_manually"))
            .expr(Expr::cust("wp.ignore_non_working_days"))
            .expr(Expr::cust("wp.story_points"))
            .expr(Expr::cust("wp.sprint_id"))
            .expr(Expr::cust("wp.backlog_bucket_id"))
            .expr(Expr::cust("wp.position"))
            .expr(Expr::cust("wp.lock_version"))
            .expr(Expr::cust("wp.custom_data"))
            .expr(Expr::cust("wp.created_at"))
            .expr(Expr::cust("wp.updated_at"))
            .from_as(Alias::new("work_packages"), Alias::new("wp"))
            .join_as(
                sea_query::JoinType::InnerJoin,
                Alias::new("projects"),
                Alias::new("p"),
                Expr::cust("p.org_id = wp.org_id AND p.id = wp.project_id"),
            )
            .join_as(
                sea_query::JoinType::InnerJoin,
                Alias::new("wp_types"),
                Alias::new("t"),
                Expr::cust("t.org_id = wp.org_id AND t.id = wp.type_id"),
            )
            .join_as(
                sea_query::JoinType::InnerJoin,
                Alias::new("wp_statuses"),
                Alias::new("s"),
                Expr::cust("s.org_id = wp.org_id AND s.id = wp.status_id"),
            )
            .join_as(
                sea_query::JoinType::LeftJoin,
                Alias::new("priorities"),
                Alias::new("pr"),
                Expr::cust("pr.org_id = wp.org_id AND pr.id = wp.priority_id"),
            )
            .join_as(
                sea_query::JoinType::LeftJoin,
                Alias::new("categories"),
                Alias::new("c"),
                Expr::cust("c.org_id = wp.org_id AND c.id = wp.category_id"),
            )
            .join_as(
                sea_query::JoinType::LeftJoin,
                Alias::new("versions"),
                Alias::new("v"),
                Expr::cust("v.org_id = wp.org_id AND v.id = wp.version_id"),
            )
            .join_as(
                sea_query::JoinType::InnerJoin,
                Alias::new("users"),
                Alias::new("ua"),
                Expr::cust("ua.org_id = wp.org_id AND ua.id = wp.author_id"),
            )
            .join_as(
                sea_query::JoinType::LeftJoin,
                Alias::new("users"),
                Alias::new("uas"),
                Expr::cust("uas.org_id = wp.org_id AND uas.id = wp.assigned_to_id"),
            );

        let mut list_cond = cond.clone();
        let mut used_offset: Option<i64> = params.offset.map(|o| o.max(0));

        // Apply sorting and cursor
        let is_simple_id_sort = !params.show_hierarchies
            && params.sort_by.len() == 1
            && params.sort_by[0].0 == "id";

        if let Some(ref cur) = decoded_cursor {
            if params.show_hierarchies {
                if let Some(ref lp) = cur.last_hierarchy_path {
                    list_cond = list_cond.add(Expr::cust_with_values(
                        "(string_to_array(wp.hierarchy_path::text, '.')::bigint[], wp.id) > (string_to_array($1, '.')::bigint[], $2)",
                        [sea_query::Value::from(lp.clone()), sea_query::Value::from(cur.last_id)],
                    ));
                }
            } else if is_simple_id_sort {
                if params.sort_by[0].1.eq_ignore_ascii_case("asc") {
                    list_cond = list_cond.add(Expr::cust_with_values(
                        "wp.id > $1",
                        [cur.last_id],
                    ));
                } else {
                    list_cond = list_cond.add(Expr::cust_with_values(
                        "wp.id < $1",
                        [cur.last_id],
                    ));
                }
            } else if let Some(off) = cur.offset_fallback {
                used_offset = Some(off.max(0));
            }
        }

        select.cond_where(list_cond);

        if params.show_hierarchies {
            select.order_by_expr(
                Expr::cust("string_to_array(wp.hierarchy_path::text, '.')::bigint[]"),
                Order::Asc,
            );
            select.order_by_expr(Expr::cust("wp.id"), Order::Asc);
        } else {
            let mut has_id_tiebreak = false;
            for (col, dir) in &params.sort_by {
                let order = if dir.eq_ignore_ascii_case("asc") {
                    Order::Asc
                } else {
                    Order::Desc
                };
                let sql_col = allowlist_sort_col(col)?;
                if col == "id" {
                    has_id_tiebreak = true;
                }
                select.order_by_expr(Expr::cust(sql_col), order);
            }
            if !has_id_tiebreak {
                select.order_by_expr(Expr::cust("wp.id"), Order::Asc);
            }
        }

        select.limit((limit + 1) as u64);
        if let Some(off) = used_offset {
            select.offset(off as u64);
        }

        let (sql, values) = select.build_sqlx(PostgresQueryBuilder);
        tracing::debug!("WP list SQL: {sql}");
        let mut rows = sqlx::query_as_with::<_, WorkPackageHydratedRow, _>(&sql, values)
            .fetch_all(pool)
            .await?;

        let has_more = rows.len() as i64 > limit;
        if has_more {
            rows.truncate(limit as usize);
        }

        let next_cursor = if has_more {
            rows.last().map(|last| {
                let next_offset = if !params.show_hierarchies && !is_simple_id_sort {
                    Some(used_offset.unwrap_or(0) + limit)
                } else {
                    None
                };
                let payload = KeysetCursor {
                    last_id: last.id,
                    last_hierarchy_path: Some(last.hierarchy_path.clone()),
                    offset_fallback: next_offset,
                };
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap_or_default())
            })
        } else {
            None
        };

        // Total count (useful for offset/pagination UI)
        let mut count_q = Query::select();
        count_q
            .expr(Expr::cust("COUNT(*)::bigint"))
            .from_as(Alias::new("work_packages"), Alias::new("wp"))
            .join_as(
                sea_query::JoinType::InnerJoin,
                Alias::new("projects"),
                Alias::new("p"),
                Expr::cust("p.org_id = wp.org_id AND p.id = wp.project_id"),
            )
            .join_as(
                sea_query::JoinType::InnerJoin,
                Alias::new("wp_statuses"),
                Alias::new("s"),
                Expr::cust("s.org_id = wp.org_id AND s.id = wp.status_id"),
            )
            .cond_where(cond.clone());
        let (count_sql, count_vals) = count_q.build_sqlx(PostgresQueryBuilder);
        let total: i64 = sqlx::query_scalar_with(&count_sql, count_vals)
            .fetch_one(pool)
            .await?;

        // Sums (respecting NOT s.excluded_from_totals)
        let sums = if params.show_sums {
            let mut sum_q = Query::select();
            sum_q
                .expr(Expr::cust("COUNT(*)::bigint AS count"))
                .expr(Expr::cust(
                    "COALESCE(SUM(CASE WHEN NOT s.excluded_from_totals THEN wp.estimated_hours ELSE 0 END), 0)::double precision AS estimated_hours",
                ))
                .expr(Expr::cust(
                    "COALESCE(SUM(CASE WHEN NOT s.excluded_from_totals THEN wp.remaining_hours ELSE 0 END), 0)::double precision AS remaining_hours",
                ))
                .expr(Expr::cust(
                    "COALESCE(SUM(CASE WHEN NOT s.excluded_from_totals THEN wp.story_points ELSE 0 END), 0)::bigint AS story_points",
                ))
                .from_as(Alias::new("work_packages"), Alias::new("wp"))
                .join_as(
                    sea_query::JoinType::InnerJoin,
                    Alias::new("projects"),
                    Alias::new("p"),
                    Expr::cust("p.org_id = wp.org_id AND p.id = wp.project_id"),
                )
                .join_as(
                    sea_query::JoinType::InnerJoin,
                    Alias::new("wp_statuses"),
                    Alias::new("s"),
                    Expr::cust("s.org_id = wp.org_id AND s.id = wp.status_id"),
                )
                .cond_where(cond.clone());
            let (sum_sql, sum_vals) = sum_q.build_sqlx(PostgresQueryBuilder);
            tracing::debug!("WP sum SQL: {sum_sql}");
            Some(
                sqlx::query_as_with::<_, WpSumsRow, _>(&sum_sql, sum_vals)
                    .fetch_one(pool)
                    .await?,
            )
        } else {
            None
        };

        // Group sums
        let group_sums = if let Some(ref gb) = params.group_by {
            let group_expr = allowlist_group_col(gb)?;
            let mut g_q = Query::select();
            g_q.expr(Expr::cust(format!("{group_expr} AS group_key")))
                .expr(Expr::cust("COUNT(*)::bigint AS count"))
                .expr(Expr::cust(
                    "COALESCE(SUM(CASE WHEN NOT s.excluded_from_totals THEN wp.estimated_hours ELSE 0 END), 0)::double precision AS estimated_hours",
                ))
                .expr(Expr::cust(
                    "COALESCE(SUM(CASE WHEN NOT s.excluded_from_totals THEN wp.remaining_hours ELSE 0 END), 0)::double precision AS remaining_hours",
                ))
                .expr(Expr::cust(
                    "COALESCE(SUM(CASE WHEN NOT s.excluded_from_totals THEN wp.story_points ELSE 0 END), 0)::bigint AS story_points",
                ))
                .from_as(Alias::new("work_packages"), Alias::new("wp"))
                .join_as(
                    sea_query::JoinType::InnerJoin,
                    Alias::new("projects"),
                    Alias::new("p"),
                    Expr::cust("p.org_id = wp.org_id AND p.id = wp.project_id"),
                )
                .join_as(
                    sea_query::JoinType::InnerJoin,
                    Alias::new("wp_statuses"),
                    Alias::new("s"),
                    Expr::cust("s.org_id = wp.org_id AND s.id = wp.status_id"),
                )
                .cond_where(cond)
                .add_group_by([Expr::cust(group_expr)])
                .order_by_expr(Expr::cust(group_expr), Order::Asc);
            let (g_sql, g_vals) = g_q.build_sqlx(PostgresQueryBuilder);
            tracing::debug!("WP group SQL: {g_sql}");
            sqlx::query_as_with::<_, WpGroupSumRow, _>(&g_sql, g_vals)
                .fetch_all(pool)
                .await?
        } else {
            Vec::new()
        };

        // Baseline historical replay for requested timestamps
        let baselines_by_wp = if !params.timestamps.is_empty() && !rows.is_empty() {
            Self::compute_baselines(pool, org_id, &rows, &params.timestamps).await?
        } else {
            HashMap::new()
        };

        Ok(WpQueryResult {
            items: rows,
            total: Some(total),
            has_more,
            next_cursor,
            sums,
            group_sums,
            baselines_by_wp,
        })
    }

    async fn compute_baselines(
        pool: &PgPool,
        org_id: i64,
        rows: &[WorkPackageHydratedRow],
        timestamps: &[DateTime<Utc>],
    ) -> Result<HashMap<i64, Vec<WpBaselineSnapshot>>, DbError> {
        let wp_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        let mut out: HashMap<i64, Vec<WpBaselineSnapshot>> = HashMap::new();

        for &ts in timestamps {
            let existed_ids: Vec<i64> = sqlx::query_scalar(
                "SELECT DISTINCT wp.id
                 FROM work_packages wp
                 WHERE wp.org_id = $1 AND wp.id = ANY($2)
                   AND (
                       wp.created_at <= $3
                       OR EXISTS (
                           SELECT 1 FROM journals j
                           WHERE j.org_id = wp.org_id
                             AND j.journable_type = 'WorkPackage'
                             AND j.journable_id = wp.id
                             AND j.validity_period @> $3
                       )
                   )",
            )
            .bind(org_id)
            .bind(&wp_ids)
            .bind(ts)
            .fetch_all(pool)
            .await?;

            let changes = sqlx::query_as::<_, BaselineJournalChangeRow>(
                "SELECT j.journable_id AS wp_id, jc.field_name, jc.old_value
                 FROM journals j
                 INNER JOIN journal_changes jc ON jc.org_id = j.org_id AND jc.journal_id = j.id
                 WHERE j.org_id = $1
                   AND j.journable_type = 'WorkPackage'
                   AND j.journable_id = ANY($2)
                   AND j.version > 1
                   AND lower(j.validity_period) > $3
                 ORDER BY j.journable_id ASC, j.version DESC, jc.id DESC",
            )
            .bind(org_id)
            .bind(&wp_ids)
            .bind(ts)
            .fetch_all(pool)
            .await?;

            let mut changes_by_wp: HashMap<i64, Vec<BaselineJournalChangeRow>> = HashMap::new();
            for ch in changes {
                changes_by_wp.entry(ch.wp_id).or_default().push(ch);
            }

            for r in rows {
                let existed = existed_ids.contains(&r.id);
                if !existed {
                    out.entry(r.id).or_default().push(WpBaselineSnapshot {
                        timestamp: ts,
                        existed: false,
                        status_id: None,
                        type_id: None,
                        priority_id: None,
                        assigned_to_id: None,
                        subject: None,
                        start_date: None,
                        due_date: None,
                        duration: None,
                        schedule_manually: None,
                        done_ratio: None,
                        estimated_hours: None,
                        remaining_hours: None,
                        story_points: None,
                        sprint_id: None,
                        custom_data: None,
                    });
                    continue;
                }

                let mut snap = WpBaselineSnapshot {
                    timestamp: ts,
                    existed: true,
                    status_id: Some(r.status_id),
                    type_id: Some(r.type_id),
                    priority_id: r.priority_id,
                    assigned_to_id: r.assigned_to_id,
                    subject: Some(r.subject.clone()),
                    start_date: r.start_date,
                    due_date: r.due_date,
                    duration: r.duration,
                    schedule_manually: Some(r.schedule_manually),
                    done_ratio: Some(r.done_ratio),
                    estimated_hours: r.estimated_hours,
                    remaining_hours: r.remaining_hours,
                    story_points: r.story_points,
                    sprint_id: r.sprint_id,
                    custom_data: Some(r.custom_data.clone()),
                };

                if let Some(wp_changes) = changes_by_wp.get(&r.id) {
                    for ch in wp_changes {
                        let ov = ch.old_value.as_ref();
                        match ch.field_name.as_str() {
                            "status_id" => {
                                if let Some(v) = ov.and_then(|v| v.as_i64()) {
                                    snap.status_id = Some(v);
                                }
                            }
                            "type_id" => {
                                if let Some(v) = ov.and_then(|v| v.as_i64()) {
                                    snap.type_id = Some(v);
                                }
                            }
                            "priority_id" => {
                                snap.priority_id = ov.and_then(|v| v.as_i64());
                            }
                            "assigned_to_id" => {
                                snap.assigned_to_id = ov.and_then(|v| v.as_i64());
                            }
                            "subject" => {
                                if let Some(s) = ov.and_then(|v| v.as_str()) {
                                    snap.subject = Some(s.to_string());
                                }
                            }
                            "start_date" => {
                                snap.start_date = ov
                                    .and_then(|v| v.as_str())
                                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
                            }
                            "due_date" => {
                                snap.due_date = ov
                                    .and_then(|v| v.as_str())
                                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
                            }
                            "duration" => {
                                snap.duration = ov.and_then(|v| v.as_i64()).map(|n| n as i32);
                            }
                            "schedule_manually" => {
                                snap.schedule_manually = ov.and_then(|v| v.as_bool());
                            }
                            "done_ratio" => {
                                if let Some(v) = ov.and_then(|v| v.as_i64()) {
                                    snap.done_ratio = Some(v as i32);
                                }
                            }
                            "estimated_hours" => {
                                snap.estimated_hours = ov.and_then(|v| v.as_f64());
                            }
                            "remaining_hours" => {
                                snap.remaining_hours = ov.and_then(|v| v.as_f64());
                            }
                            "story_points" => {
                                snap.story_points = ov.and_then(|v| v.as_i64()).map(|n| n as i32);
                            }
                            "sprint_id" => {
                                snap.sprint_id = ov.and_then(|v| v.as_i64());
                            }
                            other if other.starts_with("custom_field:") => {
                                let key = &other["custom_field:".len()..];
                                if let Some(Value::Object(ref mut map)) = snap.custom_data {
                                    match ov {
                                        Some(v) if !v.is_null() => {
                                            map.insert(key.to_string(), v.clone());
                                        }
                                        _ => {
                                            map.remove(key);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                out.entry(r.id).or_default().push(snap);
            }
        }
        Ok(out)
    }

    fn apply_filter(
        mut cond: Condition,
        f: &WpFilterSpec,
        current_user_id: i64,
        cf_map: &HashMap<i64, crate::CustomFieldWithOptions>,
    ) -> Result<Condition, DbError> {
        let field = f.field.trim();
        let op = f.operator.trim();

        if let Some(cf_id_str) = field.strip_prefix("custom_field_") {
            let cf_id: i64 = cf_id_str.parse().map_err(|_| {
                DbError::Validation(format!("Invalid custom field filter: {field}"))
            })?;
            let cf = cf_map.get(&cf_id).ok_or_else(|| {
                DbError::Validation(format!("Custom field {cf_id} is not filterable"))
            })?;
            let key = &cf.field.field_key;
            let fmt = cf.field.field_format.as_str();

            match op {
                "*" => {
                    cond = cond.add(Expr::cust_with_values(
                        "jsonb_exists(wp.custom_data, $1)",
                        [key.clone()],
                    ));
                }
                "!*" => {
                    cond = cond.add(Expr::cust_with_values(
                        "NOT jsonb_exists(wp.custom_data, $1)",
                        [key.clone()],
                    ));
                }
                "=" | "!" => {
                    if f.values.is_empty() {
                        if op == "=" {
                            cond = cond.add(Expr::cust("FALSE"));
                        }
                    } else {
                        let mut or_cond = if op == "=" {
                            Condition::any()
                        } else {
                            Condition::all()
                        };
                        for v in &f.values {
                            let typed = coerce_cf_filter_json(fmt, v)?;
                            let mut obj = Map::new();
                            obj.insert(key.clone(), typed);
                            let json_str = Value::Object(obj).to_string();
                            if op == "=" {
                                or_cond = or_cond.add(Expr::cust_with_values(
                                    "wp.custom_data @> $1::jsonb",
                                    [json_str],
                                ));
                            } else {
                                or_cond = or_cond.add(Expr::cust_with_values(
                                    "NOT (wp.custom_data @> $1::jsonb)",
                                    [json_str],
                                ));
                            }
                        }
                        cond = cond.add(or_cond);
                    }
                }
                "~" => {
                    let q = f
                        .values
                        .first()
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let pat = format!("%{q}%");
                    cond = cond.add(Expr::cust_with_values(
                        "(wp.custom_data ->> $1) ILIKE $2",
                        [key.clone(), pat],
                    ));
                }
                ">=" | "<=" => {
                    let val_str = value_as_string(f.values.first())
                        .ok_or_else(|| DbError::Validation("Missing filter value".into()))?;
                    let sql_op = if op == ">=" { ">=" } else { "<=" };
                    if matches!(fmt, "int" | "float" | "user" | "version") {
                        let num: f64 = val_str.parse().map_err(|_| {
                            DbError::Validation("Numeric filter value required".into())
                        })?;
                        cond = cond.add(Expr::cust_with_values(
                            format!("(wp.custom_data ->> $1)::double precision {sql_op} $2"),
                            [sea_query::Value::from(key.clone()), sea_query::Value::from(num)],
                        ));
                    } else {
                        cond = cond.add(Expr::cust_with_values(
                            format!("(wp.custom_data ->> $1) {sql_op} $2"),
                            [key.clone(), val_str],
                        ));
                    }
                }
                _ => {
                    return Err(DbError::Validation(format!(
                        "Unsupported operator '{op}' for custom field"
                    )));
                }
            }
            return Ok(cond);
        }

        // Standard fields
        match field {
            "status" | "status_id" => match op {
                "o" => {
                    cond = cond.add(Expr::cust("s.is_closed = FALSE"));
                }
                "c" => {
                    cond = cond.add(Expr::cust("s.is_closed = TRUE"));
                }
                "=" => {
                    let ids = parse_i64_values(&f.values, current_user_id)?;
                    if ids.is_empty() {
                        cond = cond.add(Expr::cust("FALSE"));
                    } else {
                        cond = cond.add(Expr::cust("wp.status_id").is_in(ids));
                    }
                }
                "!" => {
                    let ids = parse_i64_values(&f.values, current_user_id)?;
                    if !ids.is_empty() {
                        cond = cond.add(Expr::cust("wp.status_id").is_not_in(ids));
                    }
                }
                _ => return Err(DbError::Validation(format!("Unsupported status operator: {op}"))),
            },
            "type" | "type_id" => cond = apply_i64_col_filter(cond, "wp.type_id", op, &f.values, current_user_id)?,
            "priority" | "priority_id" => cond = apply_nullable_i64_col_filter(cond, "wp.priority_id", op, &f.values, current_user_id)?,
            "assigned_to" | "assigned_to_id" => cond = apply_nullable_i64_col_filter(cond, "wp.assigned_to_id", op, &f.values, current_user_id)?,
            "author" | "author_id" => cond = apply_i64_col_filter(cond, "wp.author_id", op, &f.values, current_user_id)?,
            "responsible" | "responsible_id" => cond = apply_nullable_i64_col_filter(cond, "wp.responsible_id", op, &f.values, current_user_id)?,
            "version" | "version_id" => cond = apply_nullable_i64_col_filter(cond, "wp.version_id", op, &f.values, current_user_id)?,
            "sprint" | "sprint_id" => cond = apply_nullable_i64_col_filter(cond, "wp.sprint_id", op, &f.values, current_user_id)?,
            "backlog_bucket" | "backlog_bucket_id" => cond = apply_nullable_i64_col_filter(cond, "wp.backlog_bucket_id", op, &f.values, current_user_id)?,
            "category" | "category_id" => cond = apply_nullable_i64_col_filter(cond, "wp.category_id", op, &f.values, current_user_id)?,
            "project" | "project_id" => cond = apply_i64_col_filter(cond, "wp.project_id", op, &f.values, current_user_id)?,
            "parent" | "parent_id" => cond = apply_nullable_i64_col_filter(cond, "wp.parent_id", op, &f.values, current_user_id)?,
            "id" => cond = apply_i64_col_filter(cond, "wp.id", op, &f.values, current_user_id)?,
            "subject" => {
                let raw = value_as_string(f.values.first()).unwrap_or_default();
                let pat = format!("%{}%", raw.trim());
                match op {
                    "~" => cond = cond.add(Expr::cust_with_values("wp.subject ILIKE $1", [pat])),
                    "!~" => cond = cond.add(Expr::cust_with_values("NOT (wp.subject ILIKE $1)", [pat])),
                    "=" => cond = cond.add(Expr::cust_with_values("wp.subject = $1", [raw])),
                    _ => return Err(DbError::Validation(format!("Unsupported subject operator: {op}"))),
                }
            }
            "description" => {
                let raw = value_as_string(f.values.first()).unwrap_or_default();
                let pat = format!("%{}%", raw.trim());
                match op {
                    "~" => cond = cond.add(Expr::cust_with_values("COALESCE(wp.description, '') ILIKE $1", [pat])),
                    "!~" => cond = cond.add(Expr::cust_with_values("COALESCE(wp.description, '') NOT ILIKE $1", [pat])),
                    "*" => cond = cond.add(Expr::cust("wp.description IS NOT NULL AND wp.description <> ''")),
                    "!*" => cond = cond.add(Expr::cust("(wp.description IS NULL OR wp.description = '')")),
                    _ => return Err(DbError::Validation(format!("Unsupported description operator: {op}"))),
                }
            }
            "id_or_subject" | "search" => {
                let raw = value_as_string(f.values.first()).unwrap_or_default();
                let trimmed = raw.trim();
                let id_candidate = trimmed.strip_prefix('#').unwrap_or(trimmed).parse::<i64>().ok();
                let pat = format!("%{trimmed}%");
                if let Some(id_val) = id_candidate {
                    cond = cond.add(Expr::cust_with_values(
                        "(wp.id = $1 OR wp.subject ILIKE $2 OR COALESCE(wp.description, '') ILIKE $3)",
                        [sea_query::Value::from(id_val), sea_query::Value::from(pat.clone()), sea_query::Value::from(pat)],
                    ));
                } else {
                    cond = cond.add(Expr::cust_with_values(
                        "(wp.subject ILIKE $1 OR COALESCE(wp.description, '') ILIKE $2)",
                        [pat.clone(), pat],
                    ));
                }
            }
            "start_date" | "due_date" => {
                let col = if field == "start_date" { "wp.start_date" } else { "wp.due_date" };
                cond = apply_date_col_filter(cond, col, op, &f.values)?;
            }
            "dates_interval" => {
                if op != "<>d" {
                    return Err(DbError::Validation(format!(
                        "Unsupported dates_interval operator: {op}"
                    )));
                }
                let s1 = value_as_string(f.values.first())
                    .ok_or_else(|| DbError::Validation("Missing interval start date".into()))?;
                let s2 = value_as_string(f.values.get(1))
                    .ok_or_else(|| DbError::Validation("Missing interval end date".into()))?;
                let d1 = parse_pg_date_filter(&s1, "dates_interval")?;
                let d2 = parse_pg_date_filter(&s2, "dates_interval")?;
                let (range_start, range_end) = if d1 <= d2 { (d1, d2) } else { (d2, d1) };
                cond = cond.add(Expr::cust_with_values(
                    "((wp.start_date IS NOT NULL AND wp.due_date IS NOT NULL AND daterange(wp.start_date, wp.due_date, '[]') && daterange($1, $2, '[]')) OR (wp.start_date IS NOT NULL AND wp.due_date IS NULL AND wp.start_date BETWEEN $1 AND $2) OR (wp.start_date IS NULL AND wp.due_date IS NOT NULL AND wp.due_date BETWEEN $1 AND $2))",
                    [range_start, range_end],
                ));
            }
            "created_at" | "updated_at" => {
                let col = if field == "created_at" { "wp.created_at" } else { "wp.updated_at" };
                cond = apply_timestamptz_col_filter(cond, col, op, &f.values)?;
            }
            "done_ratio" | "story_points" => {
                let col = if field == "done_ratio" { "wp.done_ratio" } else { "wp.story_points" };
                cond = apply_numeric_col_filter(cond, col, op, &f.values)?;
            }
            "estimated_hours" => {
                cond = apply_float_col_filter(cond, "wp.estimated_hours", op, &f.values)?;
            }
            _ => {
                return Err(DbError::Validation(format!("Unsupported filter field: {field}")));
            }
        }
        Ok(cond)
    }
}

fn allowlist_sort_col(col: &str) -> Result<&'static str, DbError> {
    match col.trim() {
        "id" => Ok("wp.id"),
        "subject" => Ok("wp.subject"),
        "status" | "status_id" => Ok("wp.status_id"),
        "type" | "type_id" => Ok("wp.type_id"),
        "priority" | "priority_id" => Ok("wp.priority_id"),
        "assigned_to" | "assigned_to_id" => Ok("wp.assigned_to_id"),
        "author" | "author_id" => Ok("wp.author_id"),
        "version" | "version_id" => Ok("wp.version_id"),
        "category" | "category_id" => Ok("wp.category_id"),
        "start_date" => Ok("wp.start_date"),
        "due_date" => Ok("wp.due_date"),
        "done_ratio" => Ok("wp.done_ratio"),
        "estimated_hours" => Ok("wp.estimated_hours"),
        "story_points" => Ok("wp.story_points"),
        "position" => Ok("wp.position"),
        "created_at" => Ok("wp.created_at"),
        "updated_at" => Ok("wp.updated_at"),
        other => Err(DbError::Validation(format!("Unsupported sort column: {other}"))),
    }
}

fn allowlist_group_col(col: &str) -> Result<&'static str, DbError> {
    match col.trim() {
        "status" | "status_id" => Ok("wp.status_id::text"),
        "type" | "type_id" => Ok("wp.type_id::text"),
        "priority" | "priority_id" => Ok("wp.priority_id::text"),
        "assigned_to" | "assigned_to_id" => Ok("wp.assigned_to_id::text"),
        "author" | "author_id" => Ok("wp.author_id::text"),
        "version" | "version_id" => Ok("wp.version_id::text"),
        "sprint" | "sprint_id" => Ok("wp.sprint_id::text"),
        "category" | "category_id" => Ok("wp.category_id::text"),
        "project" | "project_id" => Ok("wp.project_id::text"),
        other => Err(DbError::Validation(format!("Unsupported group_by field: {other}"))),
    }
}

fn value_as_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn parse_i64_values(values: &[Value], current_user_id: i64) -> Result<Vec<i64>, DbError> {
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        if let Some(n) = v.as_i64() {
            out.push(n);
        } else if let Some(s) = v.as_str() {
            if s.eq_ignore_ascii_case("me") {
                out.push(current_user_id);
            } else {
                let parsed: i64 = s.trim().parse().map_err(|_| {
                    DbError::Validation(format!("Expected integer filter value, got '{s}'"))
                })?;
                out.push(parsed);
            }
        } else {
            return Err(DbError::Validation("Expected integer filter value".into()));
        }
    }
    Ok(out)
}

fn apply_i64_col_filter(
    mut cond: Condition,
    col: &str,
    op: &str,
    values: &[Value],
    current_user_id: i64,
) -> Result<Condition, DbError> {
    match op {
        "=" => {
            let ids = parse_i64_values(values, current_user_id)?;
            if ids.is_empty() {
                cond = cond.add(Expr::cust("FALSE"));
            } else {
                cond = cond.add(Expr::cust(col).is_in(ids));
            }
        }
        "!" => {
            let ids = parse_i64_values(values, current_user_id)?;
            if !ids.is_empty() {
                cond = cond.add(Expr::cust(col).is_not_in(ids));
            }
        }
        _ => return Err(DbError::Validation(format!("Unsupported operator '{op}' for {col}"))),
    }
    Ok(cond)
}

fn apply_nullable_i64_col_filter(
    mut cond: Condition,
    col: &str,
    op: &str,
    values: &[Value],
    current_user_id: i64,
) -> Result<Condition, DbError> {
    match op {
        "*" => cond = cond.add(Expr::cust(format!("{col} IS NOT NULL"))),
        "!*" => cond = cond.add(Expr::cust(format!("{col} IS NULL"))),
        "=" => {
            let ids = parse_i64_values(values, current_user_id)?;
            if ids.is_empty() {
                cond = cond.add(Expr::cust("FALSE"));
            } else {
                cond = cond.add(Expr::cust(col).is_in(ids));
            }
        }
        "!" => {
            let ids = parse_i64_values(values, current_user_id)?;
            if !ids.is_empty() {
                cond = cond.add(
                    Condition::any()
                        .add(Expr::cust(format!("{col} IS NULL")))
                        .add(Expr::cust(col).is_not_in(ids)),
                );
            }
        }
        _ => return Err(DbError::Validation(format!("Unsupported operator '{op}' for {col}"))),
    }
    Ok(cond)
}

fn parse_pg_date_filter(raw: &str, field: &str) -> Result<NaiveDate, DbError> {
    let d = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|_| DbError::Validation("Date filter must be YYYY-MM-DD".into()))?;
    validate_pg_date(d, field)?;
    Ok(d)
}

fn parse_pg_timestamptz_filter(raw: &str, field: &str) -> Result<DateTime<Utc>, DbError> {
    let dt = DateTime::parse_from_rfc3339(raw.trim())
        .map_err(|_| DbError::Validation("Timestamp filter must be RFC 3339".into()))?
        .with_timezone(&Utc);
    validate_pg_timestamptz(dt, field)?;
    Ok(dt)
}

fn apply_date_col_filter(
    mut cond: Condition,
    col: &str,
    op: &str,
    values: &[Value],
) -> Result<Condition, DbError> {
    let field = col.strip_prefix("wp.").unwrap_or(col);
    match op {
        "*" => cond = cond.add(Expr::cust(format!("{col} IS NOT NULL"))),
        "!*" => cond = cond.add(Expr::cust(format!("{col} IS NULL"))),
        "t" => cond = cond.add(Expr::cust(format!("{col} = CURRENT_DATE"))),
        "w" => cond = cond.add(Expr::cust(format!("{col} >= date_trunc('week', CURRENT_DATE)::date AND {col} < (date_trunc('week', CURRENT_DATE) + interval '7 days')::date"))),
        "=" | "!" | ">=" | "<=" => {
            let s = value_as_string(values.first())
                .ok_or_else(|| DbError::Validation("Missing date filter value".into()))?;
            let d = parse_pg_date_filter(&s, field)?;
            let sql_op = match op {
                "!" => "<>",
                other => other,
            };
            cond = cond.add(Expr::cust_with_values(format!("{col} {sql_op} $1"), [d]));
        }
        "<>d" => {
            let s1 = value_as_string(values.first())
                .ok_or_else(|| DbError::Validation("Missing range start date".into()))?;
            let s2 = value_as_string(values.get(1))
                .ok_or_else(|| DbError::Validation("Missing range end date".into()))?;
            let d1 = parse_pg_date_filter(&s1, field)?;
            let d2 = parse_pg_date_filter(&s2, field)?;
            cond = cond.add(Expr::cust_with_values(
                format!("{col} BETWEEN $1 AND $2"),
                [d1, d2],
            ));
        }
        _ => return Err(DbError::Validation(format!("Unsupported date operator: {op}"))),
    }
    Ok(cond)
}

fn apply_timestamptz_col_filter(
    mut cond: Condition,
    col: &str,
    op: &str,
    values: &[Value],
) -> Result<Condition, DbError> {
    let field = col.strip_prefix("wp.").unwrap_or(col);
    match op {
        "t" => cond = cond.add(Expr::cust(format!("{col}::date = CURRENT_DATE"))),
        "w" => cond = cond.add(Expr::cust(format!("{col} >= date_trunc('week', NOW()) AND {col} < date_trunc('week', NOW()) + interval '7 days'"))),
        ">=" | "<=" => {
            let s = value_as_string(values.first())
                .ok_or_else(|| DbError::Validation("Missing timestamp filter value".into()))?;
            let dt = parse_pg_timestamptz_filter(&s, field)?;
            cond = cond.add(Expr::cust_with_values(format!("{col} {op} $1"), [dt]));
        }
        "<>d" => {
            let s1 = value_as_string(values.first())
                .ok_or_else(|| DbError::Validation("Missing start timestamp".into()))?;
            let s2 = value_as_string(values.get(1))
                .ok_or_else(|| DbError::Validation("Missing end timestamp".into()))?;
            let dt1 = parse_pg_timestamptz_filter(&s1, field)?;
            let dt2 = parse_pg_timestamptz_filter(&s2, field)?;
            cond = cond.add(Expr::cust_with_values(
                format!("{col} BETWEEN $1 AND $2"),
                [dt1, dt2],
            ));
        }
        _ => return Err(DbError::Validation(format!("Unsupported timestamp operator: {op}"))),
    }
    Ok(cond)
}

fn apply_numeric_col_filter(
    mut cond: Condition,
    col: &str,
    op: &str,
    values: &[Value],
) -> Result<Condition, DbError> {
    match op {
        "*" => cond = cond.add(Expr::cust(format!("{col} IS NOT NULL"))),
        "!*" => cond = cond.add(Expr::cust(format!("{col} IS NULL"))),
        "=" | "!" | ">=" | "<=" => {
            let s = value_as_string(values.first())
                .ok_or_else(|| DbError::Validation("Missing numeric filter value".into()))?;
            let n: i32 = s.trim().parse().map_err(|_| {
                DbError::Validation("Expected integer filter value".into())
            })?;
            let sql_op = if op == "!" { "<>" } else { op };
            cond = cond.add(Expr::cust_with_values(format!("{col} {sql_op} $1"), [n]));
        }
        _ => return Err(DbError::Validation(format!("Unsupported numeric operator: {op}"))),
    }
    Ok(cond)
}

fn apply_float_col_filter(
    mut cond: Condition,
    col: &str,
    op: &str,
    values: &[Value],
) -> Result<Condition, DbError> {
    match op {
        "*" => cond = cond.add(Expr::cust(format!("{col} IS NOT NULL"))),
        "!*" => cond = cond.add(Expr::cust(format!("{col} IS NULL"))),
        "=" | "!" | ">=" | "<=" => {
            let s = value_as_string(values.first())
                .ok_or_else(|| DbError::Validation("Missing numeric filter value".into()))?;
            let n: f64 = s.trim().parse().map_err(|_| {
                DbError::Validation("Expected numeric filter value".into())
            })?;
            let sql_op = if op == "!" { "<>" } else { op };
            cond = cond.add(Expr::cust_with_values(format!("{col} {sql_op} $1"), [n]));
        }
        _ => return Err(DbError::Validation(format!("Unsupported float operator: {op}"))),
    }
    Ok(cond)
}

fn coerce_cf_filter_json(fmt: &str, v: &Value) -> Result<Value, DbError> {
    match fmt {
        "int" | "user" | "version" => {
            if let Some(n) = v.as_i64() {
                Ok(Value::Number(n.into()))
            } else if let Some(s) = v.as_str() {
                let n: i64 = s.trim().parse().map_err(|_| {
                    DbError::Validation("Expected integer custom field filter value".into())
                })?;
                Ok(Value::Number(n.into()))
            } else {
                Err(DbError::Validation("Expected integer custom field filter value".into()))
            }
        }
        "float" => {
            if let Some(n) = v.as_f64() {
                serde_json::Number::from_f64(n)
                    .map(Value::Number)
                    .ok_or_else(|| DbError::Validation("Invalid float value".into()))
            } else if let Some(s) = v.as_str() {
                let n: f64 = s.trim().parse().map_err(|_| {
                    DbError::Validation("Expected float custom field filter value".into())
                })?;
                serde_json::Number::from_f64(n)
                    .map(Value::Number)
                    .ok_or_else(|| DbError::Validation("Invalid float value".into()))
            } else {
                Err(DbError::Validation("Expected float custom field filter value".into()))
            }
        }
        "bool" => {
            if let Some(b) = v.as_bool() {
                Ok(Value::Bool(b))
            } else if let Some(s) = v.as_str() {
                match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" => Ok(Value::Bool(true)),
                    "false" | "0" => Ok(Value::Bool(false)),
                    _ => Err(DbError::Validation("Expected boolean custom field filter value".into())),
                }
            } else {
                Err(DbError::Validation("Expected boolean custom field filter value".into()))
            }
        }
        _ => Ok(v.clone()),
    }
}
