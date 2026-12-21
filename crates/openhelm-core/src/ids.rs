use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! define_id {
    ($name:ident) => {
        #[repr(transparent)]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        pub struct $name(pub i64);

        impl $name {
            pub const fn new(id: i64) -> Self {
                Self(id)
            }

            pub const fn get(self) -> i64 {
                self.0
            }
        }

        impl From<i64> for $name {
            fn from(value: i64) -> Self {
                Self(value)
            }
        }

        impl From<$name> for i64 {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

define_id!(OrgId);
define_id!(UserId);
define_id!(GroupId);
define_id!(RoleId);
define_id!(ProjectId);
define_id!(WorkPackageId);
define_id!(TypeId);
define_id!(StatusId);
define_id!(PriorityId);
define_id!(CategoryId);
define_id!(VersionId);
define_id!(CustomFieldId);
define_id!(CustomFieldOptionId);
define_id!(WorkflowId);
define_id!(ApprovalGateId);
define_id!(ApprovalStepId);
define_id!(ApprovalRequestId);
define_id!(ApprovalDecisionId);
define_id!(DelegationId);
define_id!(AuthProviderId);
define_id!(ScimClientId);
define_id!(CustomActionId);
define_id!(PersonalAccessTokenId);
define_id!(TotpDeviceId);
define_id!(JournalId);
define_id!(AttachmentId);
define_id!(QueryId);
define_id!(BoardId);
define_id!(BoardColumnId);
define_id!(BoardCardId);
define_id!(SprintId);
define_id!(BacklogBucketId);
define_id!(WikiId);
define_id!(WikiPageId);
define_id!(WikiContentId);
define_id!(WikiRevisionId);
define_id!(WikiRedirectId);
define_id!(TimeEntryActivityId);
define_id!(TimeEntryId);
define_id!(CostTypeId);
define_id!(CostRateId);
define_id!(CostEntryId);
define_id!(HourlyRateId);
define_id!(GridId);
define_id!(GridWidgetId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TenantActor {
    pub org_id: OrgId,
    pub user_id: UserId,
    pub is_admin: bool,
}
