use crate::{CoreError, TenantActor};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum RoleScope {
    Project,
    Global,
    WorkPackage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    // Admin / Org Governance
    ManageUsers,
    ManageGroups,
    ManageOrgMemberships,
    ManageApprovalDelegations,
    ManageRoles,
    ManageWorkflows,
    ManageWorkflowApprovalGates,
    ManageAuthProviders,
    ManageCustomFields,
    ManageTypesAndStatuses,

    // Project
    ViewProject,
    EditProject,
    ManageMembers,
    ManageProjectSupervisors,
    SelectProjectModules,
    ManageVersions,
    ManageCategories,

    // Work Packages & Journals
    ViewWorkPackages,
    AddWorkPackages,
    EditWorkPackages,
    DeleteWorkPackages,
    AssignWorkPackages,
    AddWorkPackageNotes,
    EditOwnWorkPackageNotes,
    ViewInternalComments,
    AddInternalComments,
    ManageWorkPackageRelations,
    ViewWorkPackageWatchers,
    ManageWorkPackageWatchers,
    AddAttachments,
    DeleteAttachments,

    // Saved Queries
    ViewQueries,
    SaveQueries,
    ManagePublicQueries,

    // Status Gate Approvals
    ApproveWorkPackages,

    // R4 Modules (Wiki, Time & Costs, Boards, Sprints)
    ViewWikiPages,
    EditWikiPages,
    DeleteWikiPages,
    ProtectWikiPages,
    ViewTimeEntries,
    ViewOwnTimeEntries,
    LogTime,
    EditTimeEntries,
    EditOwnTimeEntries,
    ManageProjectActivities,
    ViewCostEntries,
    ViewOwnCostEntries,
    LogCosts,
    EditCostEntries,
    EditOwnCostEntries,
    ViewHourlyRates,
    ViewOwnHourlyRates,
    EditHourlyRates,
    ViewCostRates,
    ManageBoards,
    ManageSprints,
}

pub const ALL_PERMISSIONS: &[Permission] = &[
    Permission::ManageUsers,
    Permission::ManageGroups,
    Permission::ManageOrgMemberships,
    Permission::ManageApprovalDelegations,
    Permission::ManageRoles,
    Permission::ManageWorkflows,
    Permission::ManageWorkflowApprovalGates,
    Permission::ManageAuthProviders,
    Permission::ManageCustomFields,
    Permission::ManageTypesAndStatuses,
    Permission::ViewProject,
    Permission::EditProject,
    Permission::ManageMembers,
    Permission::ManageProjectSupervisors,
    Permission::SelectProjectModules,
    Permission::ManageVersions,
    Permission::ManageCategories,
    Permission::ViewWorkPackages,
    Permission::AddWorkPackages,
    Permission::EditWorkPackages,
    Permission::DeleteWorkPackages,
    Permission::AssignWorkPackages,
    Permission::AddWorkPackageNotes,
    Permission::EditOwnWorkPackageNotes,
    Permission::ViewInternalComments,
    Permission::AddInternalComments,
    Permission::ManageWorkPackageRelations,
    Permission::ViewWorkPackageWatchers,
    Permission::ManageWorkPackageWatchers,
    Permission::AddAttachments,
    Permission::DeleteAttachments,
    Permission::ViewQueries,
    Permission::SaveQueries,
    Permission::ManagePublicQueries,
    Permission::ApproveWorkPackages,
    Permission::ViewWikiPages,
    Permission::EditWikiPages,
    Permission::DeleteWikiPages,
    Permission::ProtectWikiPages,
    Permission::ViewTimeEntries,
    Permission::ViewOwnTimeEntries,
    Permission::LogTime,
    Permission::EditTimeEntries,
    Permission::EditOwnTimeEntries,
    Permission::ManageProjectActivities,
    Permission::ViewCostEntries,
    Permission::ViewOwnCostEntries,
    Permission::LogCosts,
    Permission::EditCostEntries,
    Permission::EditOwnCostEntries,
    Permission::ViewHourlyRates,
    Permission::ViewOwnHourlyRates,
    Permission::EditHourlyRates,
    Permission::ViewCostRates,
    Permission::ManageBoards,
    Permission::ManageSprints,
];

impl Permission {
    pub fn all() -> &'static [Self] {
        ALL_PERMISSIONS
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ManageUsers => "manage_users",
            Self::ManageGroups => "manage_groups",
            Self::ManageOrgMemberships => "manage_org_memberships",
            Self::ManageApprovalDelegations => "manage_approval_delegations",
            Self::ManageRoles => "manage_roles",
            Self::ManageWorkflows => "manage_workflows",
            Self::ManageWorkflowApprovalGates => "manage_workflow_approval_gates",
            Self::ManageAuthProviders => "manage_auth_providers",
            Self::ManageCustomFields => "manage_custom_fields",
            Self::ManageTypesAndStatuses => "manage_types_and_statuses",
            Self::ViewProject => "view_project",
            Self::EditProject => "edit_project",
            Self::ManageMembers => "manage_members",
            Self::ManageProjectSupervisors => "manage_project_supervisors",
            Self::SelectProjectModules => "select_project_modules",
            Self::ManageVersions => "manage_versions",
            Self::ManageCategories => "manage_categories",
            Self::ViewWorkPackages => "view_work_packages",
            Self::AddWorkPackages => "add_work_packages",
            Self::EditWorkPackages => "edit_work_packages",
            Self::DeleteWorkPackages => "delete_work_packages",
            Self::AssignWorkPackages => "assign_work_packages",
            Self::AddWorkPackageNotes => "add_work_package_notes",
            Self::EditOwnWorkPackageNotes => "edit_own_work_package_notes",
            Self::ViewInternalComments => "view_internal_comments",
            Self::AddInternalComments => "add_internal_comments",
            Self::ManageWorkPackageRelations => "manage_work_package_relations",
            Self::ViewWorkPackageWatchers => "view_work_package_watchers",
            Self::ManageWorkPackageWatchers => "manage_work_package_watchers",
            Self::AddAttachments => "add_attachments",
            Self::DeleteAttachments => "delete_attachments",
            Self::ViewQueries => "view_queries",
            Self::SaveQueries => "save_queries",
            Self::ManagePublicQueries => "manage_public_queries",
            Self::ApproveWorkPackages => "approve_work_packages",
            Self::ViewWikiPages => "view_wiki_pages",
            Self::EditWikiPages => "edit_wiki_pages",
            Self::DeleteWikiPages => "delete_wiki_pages",
            Self::ProtectWikiPages => "protect_wiki_pages",
            Self::ViewTimeEntries => "view_time_entries",
            Self::ViewOwnTimeEntries => "view_own_time_entries",
            Self::LogTime => "log_time",
            Self::EditTimeEntries => "edit_time_entries",
            Self::EditOwnTimeEntries => "edit_own_time_entries",
            Self::ManageProjectActivities => "manage_project_activities",
            Self::ViewCostEntries => "view_cost_entries",
            Self::ViewOwnCostEntries => "view_own_cost_entries",
            Self::LogCosts => "log_costs",
            Self::EditCostEntries => "edit_cost_entries",
            Self::EditOwnCostEntries => "edit_own_cost_entries",
            Self::ViewHourlyRates => "view_hourly_rates",
            Self::ViewOwnHourlyRates => "view_own_hourly_rates",
            Self::EditHourlyRates => "edit_hourly_rates",
            Self::ViewCostRates => "view_cost_rates",
            Self::ManageBoards => "manage_boards",
            Self::ManageSprints => "manage_sprints",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        ALL_PERMISSIONS.iter().copied().find(|p| p.as_str() == s)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionSet {
    permissions: HashSet<Permission>,
}

impl PermissionSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, permission: Permission) {
        self.permissions.insert(permission);
    }

    pub fn contains(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

impl std::iter::FromIterator<Permission> for PermissionSet {
    fn from_iter<T: IntoIterator<Item = Permission>>(iter: T) -> Self {
        Self {
            permissions: iter.into_iter().collect(),
        }
    }
}

pub struct RbacEvaluator;

impl RbacEvaluator {
    pub fn require_admin(actor: &TenantActor) -> Result<(), CoreError> {
        if actor.is_admin {
            Ok(())
        } else {
            Err(CoreError::Forbidden(
                "Administrator privileges required".to_string(),
            ))
        }
    }

    pub fn require_project_permission(
        actor: &TenantActor,
        granted: &PermissionSet,
        required: Permission,
    ) -> Result<(), CoreError> {
        if actor.is_admin || granted.contains(required) {
            Ok(())
        } else {
            Err(CoreError::Forbidden(format!(
                "Missing required permission: {}",
                required.as_str()
            )))
        }
    }
}
