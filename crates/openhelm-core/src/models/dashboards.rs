use crate::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum GridType {
    MyPage,
    ProjectOverview,
}

impl GridType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MyPage => "my_page",
            Self::ProjectOverview => "project_overview",
        }
    }
}

impl TryFrom<&str> for GridType {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "my_page" => Ok(Self::MyPage),
            "project_overview" => Ok(Self::ProjectOverview),
            other => Err(CoreError::validation(format!("Unknown grid_type: {other}"))),
        }
    }
}

pub const MY_PAGE_ALLOWED_WIDGETS: &[&str] = &[
    "pending_my_approval",
    "my_work_packages",
    "reported_work_packages",
    "watched_work_packages",
    "time_entries_summary",
    "time_entries_current_user",
    "recent_notifications",
    "custom_text",
    "work_packages_table",
    "calendar",
];

pub const PROJECT_OVERVIEW_ALLOWED_WIDGETS: &[&str] = &[
    "project_description",
    "project_status",
    "subprojects",
    "work_packages_overview",
    "project_members",
    "members",
    "time_costs_summary",
    "wiki_page",
    "pending_my_approval",
    "my_work_packages",
    "work_packages_table",
    "custom_text",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WidgetCatalogItem {
    pub identifier: String,
    pub default_title: String,
    pub default_row_span: i32,
    pub default_col_span: i32,
    pub default_options: Value,
}

pub fn widget_catalog_for(grid_type: GridType) -> Vec<WidgetCatalogItem> {
    match grid_type {
        GridType::MyPage => vec![
            WidgetCatalogItem {
                identifier: "pending_my_approval".into(),
                default_title: "Pending My Approval".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "my_work_packages".into(),
                default_title: "My Work Packages".into(),
                default_row_span: 3,
                default_col_span: 2,
                default_options: json!({ "filter": "assigned_to_me" }),
            },
            WidgetCatalogItem {
                identifier: "reported_work_packages".into(),
                default_title: "Reported Work Packages".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "watched_work_packages".into(),
                default_title: "Watched Work Packages".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "time_entries_summary".into(),
                default_title: "My Spent Time".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "recent_notifications".into(),
                default_title: "Recent Notifications".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "work_packages_table".into(),
                default_title: "Work Packages Table".into(),
                default_row_span: 3,
                default_col_span: 4,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "calendar".into(),
                default_title: "Calendar".into(),
                default_row_span: 3,
                default_col_span: 4,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "custom_text".into(),
                default_title: "Custom Text".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({ "markdown": "" }),
            },
        ],
        GridType::ProjectOverview => vec![
            WidgetCatalogItem {
                identifier: "project_description".into(),
                default_title: "Project Description".into(),
                default_row_span: 1,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "project_status".into(),
                default_title: "Project Status".into(),
                default_row_span: 1,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "subprojects".into(),
                default_title: "Subprojects".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "work_packages_overview".into(),
                default_title: "Work Packages Overview".into(),
                default_row_span: 2,
                default_col_span: 4,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "project_members".into(),
                default_title: "Members".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "time_costs_summary".into(),
                default_title: "Time & Costs Summary".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "wiki_page".into(),
                default_title: "Wiki Page".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({ "slug": "wiki" }),
            },
            WidgetCatalogItem {
                identifier: "pending_my_approval".into(),
                default_title: "Pending My Approval".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "my_work_packages".into(),
                default_title: "My Work Packages".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "work_packages_table".into(),
                default_title: "Work Packages Table".into(),
                default_row_span: 3,
                default_col_span: 4,
                default_options: json!({}),
            },
            WidgetCatalogItem {
                identifier: "custom_text".into(),
                default_title: "Custom Text".into(),
                default_row_span: 2,
                default_col_span: 2,
                default_options: json!({ "markdown": "" }),
            },
        ],
    }
}

pub fn is_widget_allowed(grid_type: GridType, identifier: &str) -> bool {
    let allowlist = match grid_type {
        GridType::MyPage => MY_PAGE_ALLOWED_WIDGETS,
        GridType::ProjectOverview => PROJECT_OVERVIEW_ALLOWED_WIDGETS,
    };
    allowlist.contains(&identifier)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizedWidget {
    pub widget_key: String,
    pub identifier: String,
    pub title: Option<String>,
    pub start_row: i32,
    pub end_row: i32,
    pub start_column: i32,
    pub end_column: i32,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizedGrid {
    pub row_count: i32,
    pub column_count: i32,
    pub widgets: Vec<NormalizedWidget>,
}

pub fn validate_and_normalize_grid(
    grid_type: GridType,
    row_count: Option<i32>,
    column_count: Option<i32>,
    raw_widgets: &Value,
) -> Result<NormalizedGrid, CoreError> {
    let col_count = column_count.unwrap_or(4);
    if !(1..=12).contains(&col_count) {
        return Err(CoreError::validation(
            "Dashboard column_count must be between 1 and 12",
        ));
    }

    let arr = raw_widgets
        .as_array()
        .ok_or_else(|| CoreError::validation("Dashboard widgets must be a JSON array"))?;

    let mut max_needed_row = row_count.unwrap_or(6);
    if !(1..=50).contains(&max_needed_row) {
        return Err(CoreError::validation(
            "Dashboard row_count must be between 1 and 50",
        ));
    }

    let mut seen_keys = HashSet::new();
    let mut normalized = Vec::with_capacity(arr.len());

    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| CoreError::validation("Each dashboard widget must be an object"))?;

        let raw_id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let raw_ident = obj
            .get("identifier")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let identifier = raw_ident
            .or(raw_id)
            .ok_or_else(|| CoreError::validation("Widget identifier is required"))?
            .to_string();

        if !is_widget_allowed(grid_type, &identifier) {
            return Err(CoreError::validation(format!(
                "Widget identifier '{identifier}' is not allowed on {}",
                grid_type.as_str()
            )));
        }

        let widget_key = raw_id
            .map(str::to_string)
            .unwrap_or_else(|| format!("{identifier}_{}", idx + 1));
        if !seen_keys.insert(widget_key.clone()) {
            return Err(CoreError::validation(format!(
                "Duplicate widget id '{widget_key}'"
            )));
        }

        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let has_coords = obj.contains_key("start_row")
            || obj.contains_key("end_row")
            || obj.contains_key("start_column")
            || obj.contains_key("end_column");

        let (start_row, end_row, start_column, end_column) = if has_coords {
            let parse_coord = |field: &str| -> Result<i32, CoreError> {
                let v = obj
                    .get(field)
                    .and_then(Value::as_i64)
                    .ok_or_else(|| CoreError::validation(format!("Widget {field} must be an integer")))?;
                i32::try_from(v)
                    .map_err(|_| CoreError::validation(format!("Widget {field} is out of range")))
            };
            let sr = parse_coord("start_row")?;
            let er = parse_coord("end_row")?;
            let sc = parse_coord("start_column")?;
            let ec = parse_coord("end_column")?;
            (sr, er, sc, ec)
        } else {
            let sr = (idx as i32) * 2 + 1;
            let er = sr + 2;
            let sc = 1;
            let ec = (col_count + 1).min(3);
            if er - 1 > max_needed_row {
                max_needed_row = (er - 1).min(50);
            }
            (sr, er, sc, ec)
        };

        if start_row < 1 || end_row <= start_row || end_row > max_needed_row + 1 {
            return Err(CoreError::validation(format!(
                "Widget '{widget_key}' row span ({start_row}..{end_row}) out of bounds for row_count={max_needed_row}"
            )));
        }
        if start_column < 1 || end_column <= start_column || end_column > col_count + 1 {
            return Err(CoreError::validation(format!(
                "Widget '{widget_key}' column span ({start_column}..{end_column}) out of bounds for column_count={col_count}"
            )));
        }

        let options = match obj.get("options") {
            Some(Value::Object(_)) => obj.get("options").cloned().unwrap(),
            None | Some(Value::Null) => json!({}),
            Some(_) => {
                return Err(CoreError::validation(
                    "Widget options must be a JSON object",
                ))
            }
        };

        normalized.push(NormalizedWidget {
            widget_key,
            identifier,
            title,
            start_row,
            end_row,
            start_column,
            end_column,
            options,
        });
    }

    for i in 0..normalized.len() {
        for j in (i + 1)..normalized.len() {
            let a = &normalized[i];
            let b = &normalized[j];
            if a.start_row < b.end_row
                && b.start_row < a.end_row
                && a.start_column < b.end_column
                && b.start_column < a.end_column
            {
                return Err(CoreError::validation(
                    "Dashboard widgets must not overlap",
                ));
            }
        }
    }

    Ok(NormalizedGrid {
        row_count: max_needed_row,
        column_count: col_count,
        widgets: normalized,
    })
}
