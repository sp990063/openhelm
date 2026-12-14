use crate::{
    validate_pg_date, AttachmentId, CategoryId, CoreError, CustomFieldFormat, JournalId, OrgId,
    PriorityId, ProjectId, QueryId, StatusId, TypeId, UserId, ValidationFieldError, VersionId,
    WorkPackageId,
};
use chrono::{DateTime, NaiveDate, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum RelationType {
    Blocks,
    Precedes,
    Follows,
    Relates,
    Duplicates,
    Includes,
    Requires,
    Partof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationDagGroup {
    Dependency,
    Containment,
    Requirement,
    None,
}

impl RelationType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::Precedes => "precedes",
            Self::Follows => "follows",
            Self::Relates => "relates",
            Self::Duplicates => "duplicates",
            Self::Includes => "includes",
            Self::Requires => "requires",
            Self::Partof => "partof",
        }
    }

    pub fn inverse_conflict_type(self) -> Option<Self> {
        match self {
            Self::Precedes => Some(Self::Follows),
            Self::Follows => Some(Self::Precedes),
            Self::Includes => Some(Self::Partof),
            Self::Partof => Some(Self::Includes),
            Self::Relates => Some(Self::Relates),
            Self::Duplicates => Some(Self::Duplicates),
            Self::Blocks | Self::Requires => None,
        }
    }

    pub fn dag_group(self) -> RelationDagGroup {
        match self {
            Self::Blocks | Self::Precedes | Self::Follows => RelationDagGroup::Dependency,
            Self::Includes | Self::Partof => RelationDagGroup::Containment,
            Self::Requires => RelationDagGroup::Requirement,
            Self::Relates | Self::Duplicates => RelationDagGroup::None,
        }
    }

    pub fn supports_lag(self) -> bool {
        matches!(self, Self::Precedes | Self::Follows)
    }

    pub fn validate_lag(self, lag: Option<i32>) -> Result<(), CoreError> {
        if let Some(l) = lag {
            if !(-2000..=2000).contains(&l) {
                return Err(CoreError::validation(
                    "Relation lag must be between -2000 and 2000",
                ));
            }
        }
        Ok(())
    }
}

impl TryFrom<&str> for RelationType {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "blocks" => Ok(Self::Blocks),
            "precedes" => Ok(Self::Precedes),
            "follows" => Ok(Self::Follows),
            "relates" => Ok(Self::Relates),
            "duplicates" => Ok(Self::Duplicates),
            "includes" => Ok(Self::Includes),
            "requires" => Ok(Self::Requires),
            "partof" => Ok(Self::Partof),
            other => Err(CoreError::validation(format!(
                "Invalid relation_type: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkPackage {
    pub id: WorkPackageId,
    pub org_id: OrgId,
    pub project_id: ProjectId,
    pub type_id: TypeId,
    pub status_id: StatusId,
    pub priority_id: Option<PriorityId>,
    pub category_id: Option<CategoryId>,
    pub version_id: Option<VersionId>,
    pub author_id: UserId,
    pub assigned_to_id: Option<UserId>,
    pub responsible_id: Option<UserId>,
    pub parent_id: Option<WorkPackageId>,
    pub hierarchy_path: String,
    pub subject: String,
    pub description: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub done_ratio: i32,
    pub estimated_hours: Option<f64>,
    pub remaining_hours: Option<f64>,
    pub schedule_manually: bool,
    pub ignore_non_working_days: bool,
    pub story_points: Option<i32>,
    pub sprint_id: Option<i64>,
    pub backlog_bucket_id: Option<i64>,
    pub position: i32,
    pub lock_version: i32,
    pub custom_data: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Journal {
    pub id: JournalId,
    pub org_id: OrgId,
    pub journable_type: String,
    pub journable_id: i64,
    pub user_id: UserId,
    pub version: i32,
    pub notes: Option<String>,
    pub restricted: bool,
    pub cause: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct JournalChange {
    pub id: i64,
    pub field_name: String,
    pub old_value: Option<Value>,
    pub new_value: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttachmentSummary {
    pub id: AttachmentId,
    pub org_id: OrgId,
    pub container_type: String,
    pub container_id: i64,
    pub filename: String,
    pub content_type: String,
    pub filesize: i64,
    pub sha256: String,
    pub description: Option<String>,
    pub author_id: UserId,
    pub downloads: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Watcher {
    pub id: i64,
    pub org_id: OrgId,
    pub watchable_type: String,
    pub watchable_id: i64,
    pub user_id: UserId,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SavedQuery {
    pub id: QueryId,
    pub org_id: OrgId,
    pub project_id: Option<ProjectId>,
    pub user_id: UserId,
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
pub struct CustomFieldValidationSpec {
    pub field_key: String,
    pub name: String,
    pub field_format: CustomFieldFormat,
    pub is_required: bool,
    pub editable: bool,
    pub multi_value: bool,
    pub admin_only: bool,
    pub default_value: Option<String>,
    pub settings: Value,
    pub options: Vec<String>,
}

pub fn validate_wp_dates_and_metrics(
    start_date: Option<NaiveDate>,
    due_date: Option<NaiveDate>,
    duration: Option<i32>,
    done_ratio: i32,
) -> Result<(), CoreError> {
    if let Some(s) = start_date {
        validate_pg_date(s, "start_date")?;
    }
    if let Some(d) = due_date {
        validate_pg_date(d, "due_date")?;
    }
    if let (Some(s), Some(d)) = (start_date, due_date) {
        if d < s {
            return Err(CoreError::validation_with_details(
                "due_date must be on or after start_date",
                vec![ValidationFieldError {
                    field: "due_date".to_string(),
                    message: "due_date cannot precede start_date".to_string(),
                }],
            ));
        }
    }
    if let Some(dur) = duration {
        if dur < 0 {
            return Err(CoreError::validation_with_details(
                "duration must be non-negative",
                vec![ValidationFieldError {
                    field: "duration".to_string(),
                    message: "duration must be >= 0".to_string(),
                }],
            ));
        }
    }
    if !(0..=100).contains(&done_ratio) {
        return Err(CoreError::validation_with_details(
            "done_ratio must be between 0 and 100",
            vec![ValidationFieldError {
                field: "done_ratio".to_string(),
                message: "done_ratio must be in 0..=100".to_string(),
            }],
        ));
    }
    Ok(())
}

pub fn parse_default_custom_value(spec: &CustomFieldValidationSpec) -> Option<Value> {
    let raw = spec.default_value.as_deref()?.trim();
    if raw.is_empty() {
        return None;
    }
    if spec.multi_value && spec.field_format == CustomFieldFormat::List {
        return Some(Value::Array(
            raw.split(',')
                .map(|s| Value::String(s.trim().to_string()))
                .collect(),
        ));
    }
    match spec.field_format {
        CustomFieldFormat::Int | CustomFieldFormat::User | CustomFieldFormat::Version => raw
            .parse::<i64>()
            .ok()
            .map(|n| Value::Number(n.into()))
            .or_else(|| Some(Value::String(raw.to_string()))),
        CustomFieldFormat::Float => raw
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        CustomFieldFormat::Bool => match raw.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(Value::Bool(true)),
            "false" | "0" | "no" => Some(Value::Bool(false)),
            _ => None,
        },
        _ => Some(Value::String(raw.to_string())),
    }
}

pub fn validate_and_normalize_custom_data(
    specs: &[CustomFieldValidationSpec],
    existing: Option<&Value>,
    incoming: Option<&Value>,
    is_create: bool,
    is_admin: bool,
) -> Result<Value, CoreError> {
    let spec_map: HashMap<&str, &CustomFieldValidationSpec> =
        specs.iter().map(|s| (s.field_key.as_str(), s)).collect();

    let mut result_map: Map<String, Value> = match existing {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    };

    if is_create {
        for spec in specs {
            if !result_map.contains_key(&spec.field_key) {
                if let Some(default_val) = parse_default_custom_value(spec) {
                    result_map.insert(spec.field_key.clone(), default_val);
                }
            }
        }
    }

    let mut errors: Vec<ValidationFieldError> = Vec::new();
    let mut touched_keys: HashSet<String> = HashSet::new();

    if let Some(val) = incoming {
        let Some(incoming_obj) = val.as_object() else {
            return Err(CoreError::validation(
                "custom_data must be a JSON object",
            ));
        };

        for (key, v) in incoming_obj {
            let Some(spec) = spec_map.get(key.as_str()) else {
                errors.push(ValidationFieldError {
                    field: format!("custom_data.{key}"),
                    message: format!("Custom field '{key}' is not enabled for this project/type"),
                });
                continue;
            };
            if !is_admin && spec.admin_only {
                errors.push(ValidationFieldError {
                    field: format!("custom_data.{key}"),
                    message: format!("Custom field '{key}' is restricted to administrators"),
                });
                continue;
            }
            if !is_create && !is_admin && !spec.editable {
                let prev = result_map.get(key);
                if prev != Some(v) {
                    errors.push(ValidationFieldError {
                        field: format!("custom_data.{key}"),
                        message: format!("Custom field '{key}' is read-only"),
                    });
                    continue;
                }
            }

            touched_keys.insert(key.clone());
            if v.is_null() {
                result_map.remove(key);
            } else {
                result_map.insert(key.clone(), v.clone());
            }
        }
    }

    for spec in specs {
        let current_val = result_map.get(&spec.field_key);
        let is_missing_or_empty = match current_val {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            Some(Value::Array(arr)) => arr.is_empty(),
            _ => false,
        };

        if spec.is_required && is_missing_or_empty && (is_create || touched_keys.contains(&spec.field_key) || current_val.is_some()) {
            // On create, required fields must always be present.
            // On update, if already present/touched and cleared to empty/null, reject; if existing WP already had it missing before field was added, allow non-CF edits unless touched.
            if is_create || touched_keys.contains(&spec.field_key) {
                errors.push(ValidationFieldError {
                    field: format!("custom_data.{}", spec.field_key),
                    message: format!("Custom field '{}' is required", spec.name),
                });
                continue;
            }
        }

        if let Some(val) = current_val {
            if !val.is_null() {
                validate_single_cf_value(spec, val, &mut errors);
            }
        }
    }

    if !errors.is_empty() {
        return Err(CoreError::validation_with_details(
            "Custom field validation failed",
            errors,
        ));
    }

    Ok(Value::Object(result_map))
}

fn validate_single_cf_value(
    spec: &CustomFieldValidationSpec,
    val: &Value,
    errors: &mut Vec<ValidationFieldError>,
) {
    let field_path = format!("custom_data.{}", spec.field_key);

    if spec.multi_value && spec.field_format == CustomFieldFormat::List {
        let Some(arr) = val.as_array() else {
            errors.push(ValidationFieldError {
                field: field_path,
                message: "Expected an array of option values".to_string(),
            });
            return;
        };
        for item in arr {
            let Some(s) = item.as_str() else {
                errors.push(ValidationFieldError {
                    field: field_path.clone(),
                    message: "Each list option must be a string".to_string(),
                });
                return;
            };
            if !spec.options.is_empty() && !spec.options.iter().any(|o| o == s) {
                errors.push(ValidationFieldError {
                    field: field_path.clone(),
                    message: format!("Invalid option '{s}'"),
                });
            }
        }
        return;
    }

    match spec.field_format {
        CustomFieldFormat::String | CustomFieldFormat::Text => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected a string".to_string(),
                });
                return;
            };
            check_string_settings(spec, s, &field_path, errors);
        }
        CustomFieldFormat::Link => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected a URL string".to_string(),
                });
                return;
            };
            if !(s.starts_with("http://") || s.starts_with("https://")) {
                errors.push(ValidationFieldError {
                    field: field_path.clone(),
                    message: "Link must start with http:// or https://".to_string(),
                });
            }
            check_string_settings(spec, s, &field_path, errors);
        }
        CustomFieldFormat::Int | CustomFieldFormat::User | CustomFieldFormat::Version => {
            let valid = val.as_i64().is_some();
            if !valid {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected an integer".to_string(),
                });
            }
        }
        CustomFieldFormat::Float => {
            let valid = val.as_f64().is_some_and(f64::is_finite);
            if !valid {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected a finite number".to_string(),
                });
            }
        }
        CustomFieldFormat::Bool => {
            if !val.is_boolean() {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected a boolean".to_string(),
                });
            }
        }
        CustomFieldFormat::Date => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected a YYYY-MM-DD date string".to_string(),
                });
                return;
            };
            if NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err() {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Date must follow YYYY-MM-DD format".to_string(),
                });
            }
        }
        CustomFieldFormat::Datetime => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected an RFC 3339 datetime string".to_string(),
                });
                return;
            };
            if DateTime::parse_from_rfc3339(s).is_err() {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Datetime must follow RFC 3339 format".to_string(),
                });
            }
        }
        CustomFieldFormat::List => {
            let Some(s) = val.as_str() else {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: "Expected a string option value".to_string(),
                });
                return;
            };
            if !spec.options.is_empty() && !spec.options.iter().any(|o| o == s) {
                errors.push(ValidationFieldError {
                    field: field_path,
                    message: format!("Invalid option '{s}'"),
                });
            }
        }
    }
}

fn check_string_settings(
    spec: &CustomFieldValidationSpec,
    s: &str,
    field_path: &str,
    errors: &mut Vec<ValidationFieldError>,
) {
    let char_len = s.chars().count();
    if let Some(min_len) = spec.settings.get("min_length").and_then(|v| v.as_u64()) {
        if (char_len as u64) < min_len {
            errors.push(ValidationFieldError {
                field: field_path.to_string(),
                message: format!("Length must be at least {min_len} characters"),
            });
        }
    }
    if let Some(max_len) = spec.settings.get("max_length").and_then(|v| v.as_u64()) {
        if (char_len as u64) > max_len {
            errors.push(ValidationFieldError {
                field: field_path.to_string(),
                message: format!("Length must be at most {max_len} characters"),
            });
        }
    }
    if let Some(pattern) = spec.settings.get("regexp").and_then(|v| v.as_str()) {
        if !pattern.trim().is_empty() {
            match Regex::new(pattern) {
                Ok(re) => {
                    if !re.is_match(s) {
                        errors.push(ValidationFieldError {
                            field: field_path.to_string(),
                            message: "Value does not match required pattern".to_string(),
                        });
                    }
                }
                Err(_) => {
                    errors.push(ValidationFieldError {
                        field: field_path.to_string(),
                        message: "Custom field has an invalid regexp rule".to_string(),
                    });
                }
            }
        }
    }
}
