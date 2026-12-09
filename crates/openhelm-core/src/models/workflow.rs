use crate::{
    CoreError, CustomFieldId, CustomFieldOptionId, OrgId, PriorityId, RoleId, StatusId, TypeId,
    WorkflowId,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum StatusCategory {
    ToDo,
    InProgress,
    Closed,
}

impl StatusCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ToDo => "to_do",
            Self::InProgress => "in_progress",
            Self::Closed => "closed",
        }
    }
}

impl TryFrom<&str> for StatusCategory {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "to_do" => Ok(Self::ToDo),
            "in_progress" => Ok(Self::InProgress),
            "closed" => Ok(Self::Closed),
            _ => Err(CoreError::validation(format!(
                "Invalid status category: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum CustomFieldFormat {
    String,
    Text,
    Link,
    Int,
    Float,
    List,
    Date,
    Datetime,
    Bool,
    User,
    Version,
}

impl CustomFieldFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Text => "text",
            Self::Link => "link",
            Self::Int => "int",
            Self::Float => "float",
            Self::List => "list",
            Self::Date => "date",
            Self::Datetime => "datetime",
            Self::Bool => "bool",
            Self::User => "user",
            Self::Version => "version",
        }
    }
}

impl TryFrom<&str> for CustomFieldFormat {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "string" => Ok(Self::String),
            "text" => Ok(Self::Text),
            "link" => Ok(Self::Link),
            "int" => Ok(Self::Int),
            "float" => Ok(Self::Float),
            "list" => Ok(Self::List),
            "date" => Ok(Self::Date),
            "datetime" => Ok(Self::Datetime),
            "bool" => Ok(Self::Bool),
            "user" => Ok(Self::User),
            "version" => Ok(Self::Version),
            _ => Err(CoreError::validation(format!(
                "Invalid custom field format: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum CustomFieldTarget {
    WorkPackage,
    Project,
    User,
    Group,
    Version,
    TimeEntry,
}

impl CustomFieldTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorkPackage => "WorkPackage",
            Self::Project => "Project",
            Self::User => "User",
            Self::Group => "Group",
            Self::Version => "Version",
            Self::TimeEntry => "TimeEntry",
        }
    }
}

impl TryFrom<&str> for CustomFieldTarget {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "WorkPackage" => Ok(Self::WorkPackage),
            "Project" => Ok(Self::Project),
            "User" => Ok(Self::User),
            "Group" => Ok(Self::Group),
            "Version" => Ok(Self::Version),
            "TimeEntry" => Ok(Self::TimeEntry),
            _ => Err(CoreError::validation(format!(
                "Invalid customized_type: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WpType {
    pub id: TypeId,
    pub org_id: OrgId,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_milestone: bool,
    pub is_in_roadmap: bool,
    pub is_standard: bool,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WpStatus {
    pub id: StatusId,
    pub org_id: OrgId,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub is_closed: bool,
    pub is_readonly: bool,
    pub excluded_from_totals: bool,
    pub default_done_ratio: i32,
    pub category: StatusCategory,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Priority {
    pub id: PriorityId,
    pub org_id: OrgId,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub is_default: bool,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomField {
    pub id: CustomFieldId,
    pub org_id: OrgId,
    pub customized_type: String,
    pub name: String,
    pub field_key: String,
    pub field_format: CustomFieldFormat,
    pub is_required: bool,
    pub is_for_all: bool,
    pub is_filter: bool,
    pub searchable: bool,
    pub editable: bool,
    pub multi_value: bool,
    pub admin_only: bool,
    pub default_value: Option<String>,
    pub position: i32,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustomFieldOption {
    pub id: CustomFieldOptionId,
    pub org_id: OrgId,
    pub custom_field_id: CustomFieldId,
    pub value: String,
    pub position: i32,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkflowRule {
    pub id: WorkflowId,
    pub org_id: OrgId,
    pub type_id: TypeId,
    pub role_id: RoleId,
    pub old_status_id: StatusId,
    pub new_status_id: StatusId,
    pub assignee: bool,
    pub author: bool,
    pub created_at: DateTime<Utc>,
}
