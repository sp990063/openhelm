use crate::{CoreError, GroupId, OrgId, UserId};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum UserStatus {
    Active,
    Registered,
    Locked,
    Invited,
    Deleted,
}

impl UserStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Registered => "registered",
            Self::Locked => "locked",
            Self::Invited => "invited",
            Self::Deleted => "deleted",
        }
    }

    pub fn is_login_allowed(self) -> bool {
        matches!(self, Self::Active)
    }
}

impl TryFrom<&str> for UserStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "active" => Ok(Self::Active),
            "registered" => Ok(Self::Registered),
            "locked" => Ok(Self::Locked),
            "invited" => Ok(Self::Invited),
            "deleted" => Ok(Self::Deleted),
            _ => Err(CoreError::validation(format!("Invalid user status: {value}"))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct User {
    pub id: UserId,
    pub org_id: OrgId,
    pub login: String,
    pub email: String,
    pub firstname: String,
    pub lastname: String,
    pub admin: bool,
    pub status: UserStatus,
    pub language: String,
    pub last_login_on: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Group {
    pub id: GroupId,
    pub org_id: OrgId,
    pub name: String,
    pub description: Option<String>,
    pub organizational_unit: bool,
    pub parent_id: Option<GroupId>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupMember {
    pub id: i64,
    pub org_id: OrgId,
    pub group_id: GroupId,
    pub user_id: UserId,
    pub created_at: DateTime<Utc>,
}
