use crate::{OrgId, UserId};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Organization {
    pub id: OrgId,
    pub slug: String,
    pub name: String,
    pub is_default: bool,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgMembership {
    pub id: i64,
    pub org_id: OrgId,
    pub user_id: UserId,
    pub supervisor_user_id: Option<UserId>,
    pub department: Option<String>,
    pub job_title: Option<String>,
    pub employee_code: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgMembershipCsvRow {
    pub user_login_or_email: String,
    pub department: Option<String>,
    pub job_title: Option<String>,
    pub supervisor_login_or_email: Option<String>,
}
