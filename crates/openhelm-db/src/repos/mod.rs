pub mod approvals;
pub mod attachments;
pub mod auth_providers;
pub mod boards;
pub mod custom_actions;
pub mod dashboards;
pub mod groups;
pub mod journals;
pub mod notifications;
pub mod org_memberships;
pub mod organizations;
pub mod projects;
pub mod queries;
pub mod roles;
pub mod scheduling;
pub mod scim;
pub mod sprints;
pub mod time_costs;
pub mod users;
pub mod watchers;
pub mod wiki;
pub mod work_packages;
pub mod workflows;
pub mod working_days;
pub mod wp_meta;
pub mod wp_relations;

pub use approvals::*;
pub use attachments::*;
pub use auth_providers::*;
pub use boards::*;
pub use custom_actions::*;
pub use dashboards::*;
pub use groups::*;
pub use journals::*;
pub use notifications::*;
pub use org_memberships::*;
pub use organizations::*;
pub use projects::*;
pub use queries::*;
pub use roles::*;
pub use scheduling::*;
pub use scim::*;
pub use sprints::*;
pub use time_costs::*;
pub use users::*;
pub use watchers::*;
pub use wiki::*;
pub use work_packages::*;
pub use workflows::*;
pub use working_days::*;
pub use wp_meta::*;
pub use wp_relations::*;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PageParams {
    pub page: i64,
    pub page_size: i64,
}

impl Default for PageParams {
    fn default() -> Self {
        Self {
            page: 1,
            page_size: 50,
        }
    }
}

impl PageParams {
    pub fn normalized(self) -> (i64, i64, i64) {
        let page = self.page.max(1);
        let page_size = self.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        (page, page_size, offset)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PagedResult<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}
