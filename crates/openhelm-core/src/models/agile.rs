use crate::{validate_pg_date, CoreError, CustomFieldFormat, ValidationFieldError};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BoardMode {
    Free,
    Status,
    Assignee,
    Version,
    Subproject,
    ParentChild,
    CustomField,
}

impl BoardMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Status => "status",
            Self::Assignee => "assignee",
            Self::Version => "version",
            Self::Subproject => "subproject",
            Self::ParentChild => "parent_child",
            Self::CustomField => "custom_field",
        }
    }

    pub fn is_free(self) -> bool {
        matches!(self, Self::Free)
    }
}

impl TryFrom<&str> for BoardMode {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim().to_ascii_lowercase().as_str() {
            "free" | "basic" => Ok(Self::Free),
            "status" => Ok(Self::Status),
            "assignee" => Ok(Self::Assignee),
            "version" => Ok(Self::Version),
            "subproject" => Ok(Self::Subproject),
            "parent_child" | "parent-child" | "subtasks" => Ok(Self::ParentChild),
            "custom_field" | "custom-field" => Ok(Self::CustomField),
            other => Err(CoreError::validation_with_details(
                format!("Invalid board_mode: {other}"),
                vec![ValidationFieldError {
                    field: "board_mode".to_string(),
                    message: "Must be one of: free, status, assignee, version, subproject, parent_child, custom_field".to_string(),
                }],
            )),
        }
    }
}

pub fn is_board_compatible_cf_format(fmt: CustomFieldFormat, multi_value: bool) -> bool {
    if multi_value {
        return false;
    }
    matches!(
        fmt,
        CustomFieldFormat::List
            | CustomFieldFormat::User
            | CustomFieldFormat::Version
            | CustomFieldFormat::Bool
            | CustomFieldFormat::Int
            | CustomFieldFormat::String
    )
}

pub fn validate_board_mode_config(
    mode: BoardMode,
    custom_field_id: Option<i64>,
    custom_field_spec: Option<(CustomFieldFormat, bool)>,
) -> Result<(), CoreError> {
    if mode == BoardMode::CustomField {
        if custom_field_id.is_none() {
            return Err(CoreError::validation_with_details(
                "custom_field_id is required when board_mode is 'custom_field'",
                vec![ValidationFieldError {
                    field: "custom_field_id".to_string(),
                    message: "Custom field is required for custom_field board mode".to_string(),
                }],
            ));
        }
        if let Some((fmt, multi_value)) = custom_field_spec {
            if !is_board_compatible_cf_format(fmt, multi_value) {
                return Err(CoreError::validation_with_details(
                    "Selected custom field format is not supported for Kanban boards",
                    vec![ValidationFieldError {
                        field: "custom_field_id".to_string(),
                        message: "Multi-value or unsupported custom field format cannot be used as board columns".to_string(),
                    }],
                ));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Board {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub sprint_id: Option<i64>,
    pub name: String,
    pub board_mode: BoardMode,
    pub custom_field_id: Option<i64>,
    pub filters: Value,
    pub options: Value,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BoardColumn {
    pub id: i64,
    pub org_id: i64,
    pub board_id: i64,
    pub name: String,
    pub match_value: Option<Value>,
    pub color: Option<String>,
    pub position: i32,
    pub wip_limit: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BoardCard {
    pub id: i64,
    pub org_id: i64,
    pub board_id: i64,
    pub column_id: Option<i64>,
    pub work_package_id: i64,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum SprintStatus {
    Planned,
    Active,
    Completed,
}

impl SprintStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Active => "active",
            Self::Completed => "completed",
        }
    }
}

impl TryFrom<&str> for SprintStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim().to_ascii_lowercase().as_str() {
            "planned" | "in_planning" => Ok(Self::Planned),
            "active" => Ok(Self::Active),
            "completed" => Ok(Self::Completed),
            other => Err(CoreError::validation_with_details(
                format!("Invalid sprint status: {other}"),
                vec![ValidationFieldError {
                    field: "status".to_string(),
                    message: "Must be one of: planned, active, completed".to_string(),
                }],
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SprintLifecycleAction {
    Start,
    Complete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Sprint {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub goal: Option<String>,
    pub status: SprintStatus,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub sharing: String,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BacklogBucket {
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub name: String,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub fn validate_sprint_dates(
    start_date: Option<NaiveDate>,
    finish_date: Option<NaiveDate>,
    require_dates: bool,
) -> Result<(), CoreError> {
    if let Some(s) = start_date {
        validate_pg_date(s, "start_date")?;
    }
    if let Some(f) = finish_date {
        validate_pg_date(f, "finish_date")?;
    }
    if require_dates && (start_date.is_none() || finish_date.is_none()) {
        return Err(CoreError::validation_with_details(
            "Both start_date and finish_date are required to start a sprint",
            vec![ValidationFieldError {
                field: if start_date.is_none() {
                    "start_date".to_string()
                } else {
                    "finish_date".to_string()
                },
                message: "Sprint start and finish dates must be set before starting".to_string(),
            }],
        ));
    }
    if let (Some(s), Some(f)) = (start_date, finish_date) {
        if f < s {
            return Err(CoreError::validation_with_details(
                "finish_date must be on or after start_date",
                vec![ValidationFieldError {
                    field: "finish_date".to_string(),
                    message: "finish_date cannot precede start_date".to_string(),
                }],
            ));
        }
    }
    Ok(())
}

pub fn validate_sprint_transition(
    current: SprintStatus,
    action: SprintLifecycleAction,
    start_date: Option<NaiveDate>,
    finish_date: Option<NaiveDate>,
) -> Result<SprintStatus, CoreError> {
    match (current, action) {
        (SprintStatus::Planned, SprintLifecycleAction::Start) => {
            validate_sprint_dates(start_date, finish_date, true)?;
            Ok(SprintStatus::Active)
        }
        (SprintStatus::Active, SprintLifecycleAction::Complete) => Ok(SprintStatus::Completed),
        (SprintStatus::Active, SprintLifecycleAction::Start) => Err(CoreError::validation(
            "Sprint is already active",
        )),
        (SprintStatus::Completed, SprintLifecycleAction::Start) => Err(CoreError::validation(
            "Completed sprint cannot be started",
        )),
        (SprintStatus::Planned, SprintLifecycleAction::Complete) => Err(CoreError::validation(
            "Only active sprints can be completed",
        )),
        (SprintStatus::Completed, SprintLifecycleAction::Complete) => Err(CoreError::validation(
            "Sprint is already completed",
        )),
    }
}

pub fn validate_wp_sprint_bucket_xor(
    sprint_id: Option<i64>,
    backlog_bucket_id: Option<i64>,
) -> Result<(), CoreError> {
    if sprint_id.is_some() && backlog_bucket_id.is_some() {
        return Err(CoreError::validation_with_details(
            "Work package cannot belong to both a sprint and a backlog bucket",
            vec![ValidationFieldError {
                field: "backlog_bucket_id".to_string(),
                message: "sprint_id and backlog_bucket_id are mutually exclusive".to_string(),
            }],
        ));
    }
    Ok(())
}

pub fn validate_story_points(story_points: Option<i32>) -> Result<(), CoreError> {
    if let Some(sp) = story_points {
        if sp < 0 {
            return Err(CoreError::validation_with_details(
                "story_points must be non-negative",
                vec![ValidationFieldError {
                    field: "story_points".to_string(),
                    message: "story_points must be >= 0".to_string(),
                }],
            ));
        }
    }
    Ok(())
}
