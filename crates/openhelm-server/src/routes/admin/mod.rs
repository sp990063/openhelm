pub mod custom_actions;
pub mod groups;
pub mod metadata;
pub mod org_memberships;
pub mod scim_clients;
pub mod users;
pub mod webhooks;
pub mod working_days;

use crate::state::AppState;
use utoipa_axum::router::OpenApiRouter;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(users::router())
        .merge(groups::router())
        .merge(org_memberships::router())
        .merge(metadata::router())
        .merge(custom_actions::router())
        .merge(scim_clients::router())
        .merge(webhooks::router())
        .merge(working_days::admin_router())
        .merge(crate::routes::time_costs::admin_router())
}
