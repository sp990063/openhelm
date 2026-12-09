use crate::{CoreError, GroupId, OrgId, ProjectId, RoleId, UserId};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EnabledModule {
    WorkPackageTracking,
    Gantt,
    Boards,
    Backlogs,
    Calendar,
    TeamPlanner,
    Wiki,
    TimeAndCosts,
}

pub const ALL_ENABLED_MODULES: &[EnabledModule] = &[
    EnabledModule::WorkPackageTracking,
    EnabledModule::Gantt,
    EnabledModule::Boards,
    EnabledModule::Backlogs,
    EnabledModule::Calendar,
    EnabledModule::TeamPlanner,
    EnabledModule::Wiki,
    EnabledModule::TimeAndCosts,
];

impl EnabledModule {
    pub fn all() -> &'static [Self] {
        ALL_ENABLED_MODULES
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorkPackageTracking => "work_package_tracking",
            Self::Gantt => "gantt",
            Self::Boards => "boards",
            Self::Backlogs => "backlogs",
            Self::Calendar => "calendar",
            Self::TeamPlanner => "team_planner",
            Self::Wiki => "wiki",
            Self::TimeAndCosts => "time_and_costs",
        }
    }
}

impl TryFrom<&str> for EnabledModule {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        match trimmed {
            "work_package_tracking" => Ok(Self::WorkPackageTracking),
            "gantt" => Ok(Self::Gantt),
            "boards" => Ok(Self::Boards),
            "backlogs" => Ok(Self::Backlogs),
            "calendar" => Ok(Self::Calendar),
            "team_planner" => Ok(Self::TeamPlanner),
            "wiki" => Ok(Self::Wiki),
            "time_and_costs" => Ok(Self::TimeAndCosts),
            _ => Err(CoreError::validation(format!(
                "Unsupported or out-of-scope project module: {trimmed}"
            ))),
        }
    }
}

pub fn validate_enabled_modules(modules: &[String]) -> Result<Vec<String>, CoreError> {
    let mut normalized = Vec::with_capacity(modules.len());
    for m in modules {
        let parsed = EnabledModule::try_from(m.as_str())?;
        let canonical = parsed.as_str().to_string();
        if !normalized.contains(&canonical) {
            normalized.push(canonical);
        }
    }
    Ok(normalized)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatusCode {
    OnTrack,
    AtRisk,
    OffTrack,
    NotStarted,
    Finished,
    Discontinued,
}

impl ProjectStatusCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OnTrack => "on_track",
            Self::AtRisk => "at_risk",
            Self::OffTrack => "off_track",
            Self::NotStarted => "not_started",
            Self::Finished => "finished",
            Self::Discontinued => "discontinued",
        }
    }
}

impl TryFrom<&str> for ProjectStatusCode {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "on_track" => Ok(Self::OnTrack),
            "at_risk" => Ok(Self::AtRisk),
            "off_track" => Ok(Self::OffTrack),
            "not_started" => Ok(Self::NotStarted),
            "finished" => Ok(Self::Finished),
            "discontinued" => Ok(Self::Discontinued),
            other => Err(CoreError::validation(format!(
                "Invalid project status_code: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum VersionStatus {
    Open,
    Locked,
    Closed,
}

impl VersionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Locked => "locked",
            Self::Closed => "closed",
        }
    }
}

impl TryFrom<&str> for VersionStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "open" => Ok(Self::Open),
            "locked" => Ok(Self::Locked),
            "closed" => Ok(Self::Closed),
            other => Err(CoreError::validation(format!(
                "Invalid version status: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum VersionSharing {
    None,
    Descendants,
    Hierarchy,
    Tree,
    System,
}

impl VersionSharing {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Descendants => "descendants",
            Self::Hierarchy => "hierarchy",
            Self::Tree => "tree",
            Self::System => "system",
        }
    }
}

impl TryFrom<&str> for VersionSharing {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "none" => Ok(Self::None),
            "descendants" => Ok(Self::Descendants),
            "hierarchy" => Ok(Self::Hierarchy),
            "tree" => Ok(Self::Tree),
            "system" => Ok(Self::System),
            other => Err(CoreError::validation(format!(
                "Invalid version sharing: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Project {
    pub id: ProjectId,
    pub org_id: OrgId,
    pub identifier: String,
    pub name: String,
    pub description: Option<String>,
    pub public: bool,
    pub active: bool,
    pub parent_id: Option<ProjectId>,
    pub path: String,
    pub status_code: Option<ProjectStatusCode>,
    pub status_explanation: Option<String>,
    pub enabled_modules: Vec<String>,
    pub custom_data: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Role {
    pub id: RoleId,
    pub org_id: OrgId,
    pub name: String,
    pub role_type: String,
    pub builtin: i32,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ProjectMembership {
    pub id: i64,
    pub org_id: OrgId,
    pub project_id: Option<ProjectId>,
    pub user_id: Option<UserId>,
    pub group_id: Option<GroupId>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
