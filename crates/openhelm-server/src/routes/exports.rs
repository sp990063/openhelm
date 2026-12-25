use crate::error::{ApiError, ApiResult};
use crate::exports::gantt_pdf::{
    effective_wp_dates, render_gantt_pdf, GanttPdfInput, GanttZoomMode,
};
use crate::exports::{format_clean_float, render_csv, render_xlsx, ExportCell, ExportTable};
use crate::extractors::auth::AuthUser;
use crate::extractors::rbac::{authorize_project_by_id, require_module_enabled};
use crate::routes::time_costs::load_project_perms_map;
use crate::routes::work_packages::{parse_filters_json, parse_sort_by, parse_timestamps};
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::NaiveDate;
use openhelm_core::{CoreError, EnabledModule, Permission};
use openhelm_db::{
    CustomFieldRepo, CustomFieldWithOptions, TimeCostReportQuery, TimeCostReportRepo,
    WorkPackageHydratedRow, WorkPackageQueryEngine, WorkPackageRelationRepo, WpBaselineSnapshot,
    WpQueryParams, WpTypeRepo,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

const MAX_EXPORT_WP_ROWS: usize = 20_000;
const MAX_GANTT_PDF_ROWS: usize = 2_000;
const MAX_GANTT_PDF_SCAN_ROWS: usize = 25_000;
const MAX_XLSX_COLUMNS: usize = 16_384;

#[derive(Debug, Deserialize, IntoParams)]
pub struct WorkPackageExportQuery {
    pub format: Option<String>,
    pub project_id: Option<i64>,
    pub include_subprojects: Option<bool>,
    pub filters: Option<String>,
    pub sort_by: Option<String>,
    pub group_by: Option<String>,
    pub show_hierarchies: Option<bool>,
    pub show_sums: Option<bool>,
    pub columns: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct TimeCostExportQuery {
    pub format: Option<String>,
    pub project_id: Option<i64>,
    pub include_subprojects: Option<bool>,
    pub user_id: Option<i64>,
    pub work_package_id: Option<i64>,
    pub activity_id: Option<i64>,
    pub cost_type_id: Option<i64>,
    #[serde(alias = "date_from")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "date_to")]
    pub to: Option<NaiveDate>,
    pub group_by: Option<String>,
    pub entry_type: Option<String>,
    pub columns: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct GanttExportQuery {
    pub format: Option<String>,
    pub mode: Option<String>,
    pub gantt_mode: Option<String>,
    pub width: Option<String>,
    pub gantt_width: Option<String>,
    pub project_id: Option<i64>,
    pub include_subprojects: Option<bool>,
    pub filters: Option<String>,
    pub sort_by: Option<String>,
    pub show_hierarchies: Option<bool>,
    #[serde(alias = "date_from")]
    pub from: Option<NaiveDate>,
    #[serde(alias = "date_to")]
    pub to: Option<NaiveDate>,
    pub show_baselines: Option<bool>,
    pub baseline: Option<bool>,
    pub timestamps: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabularFormat {
    Csv,
    Xlsx,
}

impl TabularFormat {
    fn parse(raw: Option<&str>) -> ApiResult<Self> {
        let s = raw
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("csv")
            .to_ascii_lowercase();
        match s.as_str() {
            "csv" => Ok(Self::Csv),
            "xlsx" => Ok(Self::Xlsx),
            _ => Err(ApiError(CoreError::validation(format!(
                "Unsupported export format '{s}'. Allowed formats: csv, xlsx"
            )))),
        }
    }
}

fn parse_columns_list(raw: Option<&str>) -> ApiResult<Option<Vec<String>>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let cols: Vec<String> = if s.starts_with('[') {
        serde_json::from_str(s)
            .map_err(|_| ApiError(CoreError::validation("columns must be a valid JSON array")))?
    } else {
        s.split(',')
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect()
    };
    if cols.is_empty() {
        Ok(None)
    } else if cols.len() > MAX_XLSX_COLUMNS {
        Err(ApiError(CoreError::validation(format!(
            "Export column count {} exceeds maximum supported limit ({MAX_XLSX_COLUMNS})",
            cols.len()
        ))))
    } else {
        Ok(Some(cols))
    }
}

fn attachment_response(
    content_type: &'static str,
    filename: &'static str,
    bytes: Vec<u8>,
) -> ApiResult<Response> {
    let mut resp = (StatusCode::OK, bytes).into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type),
    );
    let disp = format!("attachment; filename=\"{filename}\"");
    if let Ok(val) = HeaderValue::from_str(&disp) {
        headers.insert(header::CONTENT_DISPOSITION, val);
    }
    Ok(resp)
}

#[utoipa::path(
    get,
    path = "/work-packages",
    tag = "exports",
    security(("bearer_auth" = [])),
    params(WorkPackageExportQuery),
    responses(
        (status = 200, description = "Work Packages CSV or XLSX export"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn export_work_packages(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<WorkPackageExportQuery>,
) -> ApiResult<Response> {
    let format = TabularFormat::parse(q.format.as_deref())?;

    if let Some(pid) = q.project_id {
        let (proj, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewWorkPackages)
                .await?;
        require_module_enabled(&proj, EnabledModule::WorkPackageTracking)?;
    }

    let filters = parse_filters_json(q.filters.as_deref())?;
    let sort_by = parse_sort_by(q.sort_by.as_deref())?;
    let group_by = q.group_by.clone().filter(|s| !s.trim().is_empty());
    let requested_cols = parse_columns_list(q.columns.as_deref())?;

    let mut all_items: Vec<WorkPackageHydratedRow> = Vec::new();
    let mut cursor: Option<String> = None;

    loop {
        let params = WpQueryParams {
            project_id: q.project_id,
            include_subprojects: q.include_subprojects.unwrap_or(true),
            module: None,
            filters: filters.clone(),
            sort_by: sort_by.clone(),
            group_by: group_by.clone(),
            show_hierarchies: q.show_hierarchies.unwrap_or(false),
            show_sums: false,
            timestamps: Vec::new(),
            cursor: cursor.clone(),
            offset: None,
            limit: 500,
        };
        let page = WorkPackageQueryEngine::execute(
            &state.0.pool,
            auth.org_id,
            auth.user_id,
            auth.is_admin,
            params,
        )
        .await?;

        let has_more = page.has_more;
        let next = page.next_cursor;
        all_items.extend(page.items);

        if !has_more || next.is_none() || all_items.len() >= MAX_EXPORT_WP_ROWS {
            if all_items.len() > MAX_EXPORT_WP_ROWS {
                all_items.truncate(MAX_EXPORT_WP_ROWS);
            }
            break;
        }
        cursor = next;
    }

    let custom_fields = CustomFieldRepo::list(&state.0.pool, auth.org_id, Some("WorkPackage"))
        .await?;

    let table = build_wp_export_table(&all_items, &custom_fields, requested_cols.as_deref());

    match format {
        TabularFormat::Csv => {
            let bytes = render_csv(&table).map_err(ApiError)?;
            attachment_response("text/csv; charset=utf-8", "work-packages.csv", bytes)
        }
        TabularFormat::Xlsx => {
            let bytes = render_xlsx(&table, None).map_err(ApiError)?;
            attachment_response(
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "work-packages.xlsx",
                bytes,
            )
        }
    }
}

fn build_wp_export_table(
    items: &[WorkPackageHydratedRow],
    custom_fields: &[CustomFieldWithOptions],
    requested_cols: Option<&[String]>,
) -> ExportTable {
    let default_cols: Vec<String> = vec![
        "id".into(),
        "project".into(),
        "type".into(),
        "status".into(),
        "priority".into(),
        "subject".into(),
        "description".into(),
        "assigned_to".into(),
        "author".into(),
        "version".into(),
        "category".into(),
        "start_date".into(),
        "due_date".into(),
        "duration".into(),
        "done_ratio".into(),
        "estimated_hours".into(),
        "remaining_hours".into(),
        "story_points".into(),
        "parent_id".into(),
        "updated_at".into(),
    ];

    let mut active_cols: Vec<String> = match requested_cols {
        Some(cols) => cols
            .iter()
            .map(|c| normalize_wp_col_key(c))
            .collect(),
        None => {
            let mut cols = default_cols;
            for cf in custom_fields {
                cols.push(format!("cf_{}", cf.field.id));
            }
            cols
        }
    };

    if active_cols.is_empty() {
        active_cols = vec!["id".into(), "subject".into(), "status".into()];
    }

    let cf_by_id: HashMap<i64, &CustomFieldWithOptions> = custom_fields
        .iter()
        .map(|cf| (cf.field.id, cf))
        .collect();
    let cf_by_key: HashMap<&str, &CustomFieldWithOptions> = custom_fields
        .iter()
        .map(|cf| (cf.field.field_key.as_str(), cf))
        .collect();

    let headers: Vec<String> = active_cols
        .iter()
        .map(|col| wp_column_header(col, &cf_by_id, &cf_by_key))
        .collect();

    let rows: Vec<Vec<ExportCell>> = items
        .iter()
        .map(|wp| {
            active_cols
                .iter()
                .map(|col| wp_column_cell(wp, col, &cf_by_id, &cf_by_key))
                .collect()
        })
        .collect();

    ExportTable {
        sheet_name: "Work Packages".to_string(),
        headers,
        rows,
    }
}

fn normalize_wp_col_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("custom_field_") {
        return format!("cf_{rest}");
    }
    trimmed.to_ascii_lowercase()
}

fn wp_column_header(
    col: &str,
    cf_by_id: &HashMap<i64, &CustomFieldWithOptions>,
    cf_by_key: &HashMap<&str, &CustomFieldWithOptions>,
) -> String {
    match col {
        "id" => "ID".into(),
        "project" | "project_id" => "Project".into(),
        "type" | "type_id" => "Type".into(),
        "status" | "status_id" => "Status".into(),
        "priority" | "priority_id" => "Priority".into(),
        "subject" => "Subject".into(),
        "description" => "Description".into(),
        "assigned_to" | "assigned_to_id" | "assignee" => "Assignee".into(),
        "author" | "author_id" => "Author".into(),
        "version" | "version_id" => "Version".into(),
        "category" | "category_id" => "Category".into(),
        "start_date" => "Start Date".into(),
        "due_date" => "Due Date".into(),
        "duration" => "Duration".into(),
        "done_ratio" => "Done (%)".into(),
        "estimated_hours" => "Estimated Hours".into(),
        "remaining_hours" => "Remaining Hours".into(),
        "story_points" => "Story Points".into(),
        "parent_id" | "parent" => "Parent ID".into(),
        "updated_at" => "Updated At".into(),
        "created_at" => "Created At".into(),
        other => {
            if let Some(id_str) = other.strip_prefix("cf_") {
                if let Ok(id) = id_str.parse::<i64>() {
                    if let Some(cf) = cf_by_id.get(&id) {
                        return format!("{} (cf_{})", cf.field.name, id);
                    }
                }
            }
            if let Some(cf) = cf_by_key.get(other) {
                return cf.field.name.clone();
            }
            other.to_string()
        }
    }
}

fn wp_column_cell(
    wp: &WorkPackageHydratedRow,
    col: &str,
    cf_by_id: &HashMap<i64, &CustomFieldWithOptions>,
    cf_by_key: &HashMap<&str, &CustomFieldWithOptions>,
) -> ExportCell {
    match col {
        "id" => ExportCell::Integer(wp.id),
        "project" | "project_id" => ExportCell::Text(wp.project_name.clone()),
        "type" | "type_id" => ExportCell::Text(wp.type_name.clone()),
        "status" | "status_id" => ExportCell::Text(wp.status_name.clone()),
        "priority" | "priority_id" => wp
            .priority_name
            .clone()
            .map(ExportCell::Text)
            .unwrap_or(ExportCell::Empty),
        "subject" => ExportCell::Text(wp.subject.clone()),
        "description" => wp
            .description
            .clone()
            .map(ExportCell::Text)
            .unwrap_or(ExportCell::Empty),
        "assigned_to" | "assigned_to_id" | "assignee" => wp
            .assigned_to_name
            .clone()
            .map(ExportCell::Text)
            .unwrap_or(ExportCell::Empty),
        "author" | "author_id" => ExportCell::Text(wp.author_name.clone()),
        "version" | "version_id" => wp
            .version_name
            .clone()
            .map(ExportCell::Text)
            .unwrap_or(ExportCell::Empty),
        "category" | "category_id" => wp
            .category_name
            .clone()
            .map(ExportCell::Text)
            .unwrap_or(ExportCell::Empty),
        "start_date" => wp
            .start_date
            .map(|d| ExportCell::Text(d.format("%Y-%m-%d").to_string()))
            .unwrap_or(ExportCell::Empty),
        "due_date" => wp
            .due_date
            .map(|d| ExportCell::Text(d.format("%Y-%m-%d").to_string()))
            .unwrap_or(ExportCell::Empty),
        "duration" => wp
            .duration
            .map(|d| ExportCell::Integer(i64::from(d)))
            .unwrap_or(ExportCell::Empty),
        "done_ratio" => ExportCell::Integer(i64::from(wp.done_ratio)),
        "estimated_hours" => wp
            .estimated_hours
            .map(ExportCell::Number)
            .unwrap_or(ExportCell::Empty),
        "remaining_hours" => wp
            .remaining_hours
            .map(ExportCell::Number)
            .unwrap_or(ExportCell::Empty),
        "story_points" => wp
            .story_points
            .map(|sp| ExportCell::Integer(i64::from(sp)))
            .unwrap_or(ExportCell::Empty),
        "parent_id" | "parent" => wp
            .parent_id
            .map(ExportCell::Integer)
            .unwrap_or(ExportCell::Empty),
        "updated_at" => ExportCell::Text(wp.updated_at.to_rfc3339()),
        "created_at" => ExportCell::Text(wp.created_at.to_rfc3339()),
        other => {
            let mut val = wp.custom_data.get(other);
            if val.is_none() {
                if let Some(id_str) = other.strip_prefix("cf_") {
                    if let Ok(id) = id_str.parse::<i64>() {
                        if let Some(cf) = cf_by_id.get(&id) {
                            val = wp.custom_data.get(&cf.field.field_key);
                        }
                    }
                } else if let Some(cf) = cf_by_key.get(other) {
                    val = wp.custom_data.get(format!("cf_{}", cf.field.id));
                }
            }
            json_value_to_cell(val)
        }
    }
}

fn json_value_to_cell(val: Option<&serde_json::Value>) -> ExportCell {
    let Some(v) = val else {
        return ExportCell::Empty;
    };
    match v {
        serde_json::Value::Null => ExportCell::Empty,
        serde_json::Value::Bool(b) => ExportCell::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                ExportCell::Integer(i)
            } else if let Some(f) = n.as_f64() {
                ExportCell::Number(f)
            } else {
                ExportCell::Text(n.to_string())
            }
        }
        serde_json::Value::String(s) => ExportCell::Text(s.clone()),
        serde_json::Value::Array(arr) => {
            let joined: Vec<String> = arr
                .iter()
                .map(|x| match x {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();
            ExportCell::Text(joined.join(", "))
        }
        serde_json::Value::Object(_) => ExportCell::Text(v.to_string()),
    }
}

#[utoipa::path(
    get,
    path = "/time-costs",
    tag = "exports",
    security(("bearer_auth" = [])),
    params(TimeCostExportQuery),
    responses(
        (status = 200, description = "Time & Costs CSV or XLSX export"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn export_time_costs(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<TimeCostExportQuery>,
) -> ApiResult<Response> {
    let format = TabularFormat::parse(query.format.as_deref())?;

    if let Some(pid) = query.project_id {
        let (proj, perms) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewProject).await?;
        require_module_enabled(&proj, EnabledModule::TimeAndCosts)?;
        if !auth.is_admin
            && !perms.contains(Permission::ViewTimeEntries)
            && !perms.contains(Permission::ViewOwnTimeEntries)
            && !perms.contains(Permission::ViewCostEntries)
            && !perms.contains(Permission::ViewOwnCostEntries)
        {
            return Err(ApiError(CoreError::Forbidden(
                "Missing required permission to export time & costs report".into(),
            )));
        }
    }

    let proj_perms = load_project_perms_map(&state, &auth).await?;
    let mut time_all = Vec::new();
    let mut time_own = Vec::new();
    let mut cost_all = Vec::new();
    let mut cost_own = Vec::new();
    let mut hr_all = HashSet::new();
    let mut hr_own = HashSet::new();
    let mut cr_all = HashSet::new();

    for (p, perms) in proj_perms {
        if auth.is_admin || perms.contains(Permission::ViewTimeEntries) {
            time_all.push(p.id);
        } else if perms.contains(Permission::ViewOwnTimeEntries) {
            time_own.push(p.id);
        }

        if auth.is_admin || perms.contains(Permission::ViewCostEntries) {
            cost_all.push(p.id);
        } else if perms.contains(Permission::ViewOwnCostEntries) {
            cost_own.push(p.id);
        }

        if auth.is_admin || perms.contains(Permission::ViewHourlyRates) {
            hr_all.insert(p.id);
        } else if perms.contains(Permission::ViewOwnHourlyRates) {
            hr_own.insert(p.id);
        }

        if auth.is_admin || perms.contains(Permission::ViewCostRates) {
            cr_all.insert(p.id);
        }
    }

    let report = TimeCostReportRepo::query_report(
        &state.0.pool,
        auth.org_id,
        &time_all,
        &time_own,
        &cost_all,
        &cost_own,
        &hr_all,
        &hr_own,
        &cr_all,
        auth.user_id,
        auth.is_admin,
        TimeCostReportQuery {
            project_id: query.project_id,
            include_subprojects: query.include_subprojects.unwrap_or(false),
            user_id: query.user_id,
            work_package_id: query.work_package_id,
            activity_id: query.activity_id,
            cost_type_id: query.cost_type_id,
            from_date: query.from,
            to_date: query.to,
            group_by: query.group_by,
            entry_type: query.entry_type,
        },
    )
    .await?;

    let requested_cols = parse_columns_list(query.columns.as_deref())?;
    let active_cols: Vec<String> = requested_cols.unwrap_or_else(|| {
        vec![
            "entry_kind".into(),
            "id".into(),
            "project".into(),
            "work_package_id".into(),
            "work_package_subject".into(),
            "user".into(),
            "activity".into(),
            "cost_type".into(),
            "cost_unit".into(),
            "hours".into(),
            "units".into(),
            "effective_rate".into(),
            "labor_cost".into(),
            "material_cost".into(),
            "total_cost".into(),
            "currency".into(),
            "spent_on".into(),
            "comments".into(),
        ]
    });

    let headers: Vec<String> = active_cols
        .iter()
        .map(|c| match c.as_str() {
            "entry_kind" => "Entry Kind".into(),
            "id" => "ID".into(),
            "project" | "project_name" => "Project".into(),
            "work_package_id" => "Work Package ID".into(),
            "work_package_subject" => "Work Package".into(),
            "user" | "user_name" => "User".into(),
            "activity" | "activity_name" => "Activity".into(),
            "cost_type" | "cost_type_name" => "Cost Type".into(),
            "cost_unit" => "Unit".into(),
            "hours" => "Hours".into(),
            "units" => "Units".into(),
            "effective_rate" => "Effective Rate".into(),
            "labor_cost" => "Labor Cost".into(),
            "material_cost" => "Material Cost".into(),
            "total_cost" => "Total Cost".into(),
            "currency" => "Currency".into(),
            "spent_on" => "Spent On".into(),
            "comments" => "Comments".into(),
            other => other.to_string(),
        })
        .collect();

    let rows: Vec<Vec<ExportCell>> = report
        .entries
        .iter()
        .map(|item| {
            active_cols
                .iter()
                .map(|col| match col.as_str() {
                    "entry_kind" => ExportCell::Text(item.entry_kind.clone()),
                    "id" => ExportCell::Integer(item.id),
                    "project" | "project_name" => ExportCell::Text(item.project_name.clone()),
                    "work_package_id" => item
                        .work_package_id
                        .map(ExportCell::Integer)
                        .unwrap_or(ExportCell::Empty),
                    "work_package_subject" => item
                        .work_package_subject
                        .clone()
                        .map(ExportCell::Text)
                        .unwrap_or(ExportCell::Empty),
                    "user" | "user_name" => ExportCell::Text(item.user_name.clone()),
                    "activity" | "activity_name" => item
                        .activity_name
                        .clone()
                        .map(ExportCell::Text)
                        .unwrap_or(ExportCell::Empty),
                    "cost_type" | "cost_type_name" => item
                        .cost_type_name
                        .clone()
                        .map(ExportCell::Text)
                        .unwrap_or(ExportCell::Empty),
                    "cost_unit" => item
                        .cost_unit
                        .clone()
                        .map(ExportCell::Text)
                        .unwrap_or(ExportCell::Empty),
                    "hours" => {
                        if item.entry_kind == "time" {
                            ExportCell::Number(item.hours)
                        } else {
                            ExportCell::Empty
                        }
                    }
                    "units" => {
                        if item.entry_kind == "cost" {
                            ExportCell::Number(item.units)
                        } else {
                            ExportCell::Empty
                        }
                    }
                    "effective_rate" => item
                        .effective_rate
                        .map(ExportCell::Number)
                        .unwrap_or(ExportCell::Empty),
                    "labor_cost" => item
                        .labor_cost
                        .map(ExportCell::Number)
                        .unwrap_or(ExportCell::Empty),
                    "material_cost" => item
                        .material_cost
                        .map(ExportCell::Number)
                        .unwrap_or(ExportCell::Empty),
                    "total_cost" => item
                        .total_cost
                        .map(ExportCell::Number)
                        .unwrap_or(ExportCell::Empty),
                    "currency" => item
                        .currency
                        .clone()
                        .map(ExportCell::Text)
                        .unwrap_or(ExportCell::Empty),
                    "spent_on" => ExportCell::Text(item.spent_on.format("%Y-%m-%d").to_string()),
                    "comments" => item
                        .comments
                        .clone()
                        .map(ExportCell::Text)
                        .unwrap_or(ExportCell::Empty),
                    _ => ExportCell::Empty,
                })
                .collect()
        })
        .collect();

    let table = ExportTable {
        sheet_name: "Time & Costs".to_string(),
        headers,
        rows,
    };

    match format {
        TabularFormat::Csv => {
            let bytes = render_csv(&table).map_err(ApiError)?;
            attachment_response("text/csv; charset=utf-8", "time-costs.csv", bytes)
        }
        TabularFormat::Xlsx => {
            let summary = vec![
                ("Total Hours", format_clean_float(report.totals.total_hours)),
                ("Total Units", format_clean_float(report.totals.total_units)),
                (
                    "Total Labor Cost",
                    report
                        .totals
                        .total_labor_cost
                        .map(format_clean_float)
                        .unwrap_or_default(),
                ),
                (
                    "Total Material Cost",
                    report
                        .totals
                        .total_material_cost
                        .map(format_clean_float)
                        .unwrap_or_default(),
                ),
                (
                    "Total Cost",
                    report
                        .totals
                        .total_cost
                        .map(format_clean_float)
                        .unwrap_or_default(),
                ),
            ];
            let bytes = render_xlsx(&table, Some(&summary)).map_err(ApiError)?;
            attachment_response(
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "time-costs.xlsx",
                bytes,
            )
        }
    }
}

#[utoipa::path(
    get,
    path = "/gantt",
    tag = "exports",
    security(("bearer_auth" = [])),
    params(GanttExportQuery),
    responses(
        (status = 200, description = "Gantt vector PDF export"),
        (status = 403, description = "Forbidden"),
        (status = 422, description = "Validation error")
    )
)]
pub async fn export_gantt(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<GanttExportQuery>,
) -> ApiResult<Response> {
    let format = q
        .format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("pdf")
        .to_ascii_lowercase();
    if format != "pdf" {
        return Err(ApiError(CoreError::validation(format!(
            "Unsupported Gantt export format '{format}'. Allowed format: pdf"
        ))));
    }

    let mode = match (
        q.mode.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        q.gantt_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    ) {
        (Some(m1), Some(m2)) => {
            let p1 = GanttZoomMode::parse(m1).ok_or_else(|| {
                ApiError(CoreError::validation(format!(
                    "Invalid Gantt mode '{m1}'. Must be day, week, month, or quarter"
                )))
            })?;
            let p2 = GanttZoomMode::parse(m2).ok_or_else(|| {
                ApiError(CoreError::validation(format!(
                    "Invalid Gantt mode '{m2}'. Must be day, week, month, or quarter"
                )))
            })?;
            if p1 != p2 {
                return Err(ApiError(CoreError::validation(
                    "Conflicting mode and gantt_mode values",
                )));
            }
            p1
        }
        (Some(m), None) | (None, Some(m)) => GanttZoomMode::parse(m).ok_or_else(|| {
            ApiError(CoreError::validation(format!(
                "Invalid Gantt mode '{m}'. Must be day, week, month, or quarter"
            )))
        })?,
        (None, None) => GanttZoomMode::Week,
    };

    let page_width_pt = parse_gantt_width(q.width.as_deref(), q.gantt_width.as_deref())?;

    if let (Some(f), Some(t)) = (q.from, q.to) {
        if f > t {
            return Err(ApiError(CoreError::validation(
                "'from' date must be on or before 'to' date",
            )));
        }
    }

    let mut title = "OpenHelm Gantt Chart".to_string();
    if let Some(pid) = q.project_id {
        let (proj, _) =
            authorize_project_by_id(&state.0.pool, &auth, pid, Permission::ViewWorkPackages)
                .await?;
        require_module_enabled(&proj, EnabledModule::WorkPackageTracking)?;
        require_module_enabled(&proj, EnabledModule::Gantt)?;
        title = format!("{} — Gantt Chart", proj.name);
    }

    let filters = parse_filters_json(q.filters.as_deref())?;
    let sort_by = parse_sort_by(q.sort_by.as_deref())?;
    let show_baselines = q.show_baselines.unwrap_or(false)
        || q.baseline.unwrap_or(false)
        || q.timestamps
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    let effective_ts_raw = if show_baselines
        && q.timestamps
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
    {
        Some("[\"oneDayAgo@00:00+00:00\"]")
    } else {
        q.timestamps.as_deref()
    };
    let parsed_timestamps = parse_timestamps(&state, auth.org_id, effective_ts_raw).await?;

    let mut dated_items: Vec<WorkPackageHydratedRow> = Vec::new();
    let mut all_baselines: HashMap<i64, Vec<WpBaselineSnapshot>> = HashMap::new();
    let mut cursor: Option<String> = None;
    let mut scanned_rows: usize = 0;

    loop {
        let params = WpQueryParams {
            project_id: q.project_id,
            include_subprojects: q.include_subprojects.unwrap_or(true),
            module: Some("gantt".to_string()),
            filters: filters.clone(),
            sort_by: sort_by.clone(),
            group_by: None,
            show_hierarchies: q.show_hierarchies.unwrap_or(true),
            show_sums: false,
            timestamps: parsed_timestamps.clone(),
            cursor: cursor.clone(),
            offset: None,
            limit: 500,
        };
        let page = WorkPackageQueryEngine::execute(
            &state.0.pool,
            auth.org_id,
            auth.user_id,
            auth.is_admin,
            params,
        )
        .await?;

        let has_more = page.has_more;
        let next = page.next_cursor;
        scanned_rows += page.items.len();

        for wp in page.items {
            let Some((s, d)) = effective_wp_dates(&wp) else {
                continue;
            };
            if let Some(f) = q.from {
                if d < f {
                    continue;
                }
            }
            if let Some(t) = q.to {
                if s > t {
                    continue;
                }
            }
            if let Some(bl) = page.baselines_by_wp.get(&wp.id) {
                all_baselines.insert(wp.id, bl.clone());
            }
            dated_items.push(wp);
            if dated_items.len() >= MAX_GANTT_PDF_ROWS {
                break;
            }
        }

        if !has_more
            || next.is_none()
            || dated_items.len() >= MAX_GANTT_PDF_ROWS
            || scanned_rows >= MAX_GANTT_PDF_SCAN_ROWS
        {
            break;
        }
        cursor = next;
    }

    if dated_items.is_empty() {
        return Err(ApiError(CoreError::validation(
            "No dated work packages found in the specified range for Gantt PDF export",
        )));
    }

    let wp_ids: Vec<i64> = dated_items.iter().map(|w| w.id).collect();
    let relations =
        WorkPackageRelationRepo::list_for_wps(&state.0.pool, auth.org_id, &wp_ids).await?;
    let types = WpTypeRepo::list(&state.0.pool, auth.org_id).await?;
    let milestone_type_ids: HashSet<i64> = types
        .into_iter()
        .filter(|t| t.is_milestone)
        .map(|t| t.id)
        .collect();

    let pdf_bytes = render_gantt_pdf(&GanttPdfInput {
        title: &title,
        mode,
        page_width_pt,
        show_baselines,
        items: &dated_items,
        relations: &relations,
        baselines_by_wp: &all_baselines,
        milestone_type_ids: &milestone_type_ids,
        range_from: q.from,
        range_to: q.to,
    })
    .map_err(ApiError)?;

    attachment_response("application/pdf", "gantt-chart.pdf", pdf_bytes)
}

fn parse_gantt_width(width: Option<&str>, gantt_width: Option<&str>) -> ApiResult<f32> {
    let parse_one = |raw: &str| -> ApiResult<f32> {
        let val: f32 = raw.trim().parse().map_err(|_| {
            ApiError(CoreError::validation(format!(
                "Invalid Gantt width '{raw}': must be a positive number"
            )))
        })?;
        if !val.is_finite() || val <= 0.0 || val > 20_000.0 {
            return Err(ApiError(CoreError::validation(format!(
                "Invalid Gantt width '{raw}': must be > 0 and <= 20000"
            ))));
        }
        Ok(val)
    };

    let w1 = width.map(str::trim).filter(|s| !s.is_empty());
    let w2 = gantt_width.map(str::trim).filter(|s| !s.is_empty());
    match (w1, w2) {
        (Some(a), Some(b)) => {
            let va = parse_one(a)?;
            let _vb = parse_one(b)?;
            Ok(va)
        }
        (Some(a), None) | (None, Some(a)) => parse_one(a),
        (None, None) => Ok(960.0),
    }
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(export_work_packages))
        .routes(routes!(export_time_costs))
        .routes(routes!(export_gantt))
}
