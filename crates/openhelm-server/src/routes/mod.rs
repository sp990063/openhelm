use serde::Deserialize;

pub mod admin;
pub mod approvals;
pub mod auth;
pub mod backlogs;
pub mod boards;
pub mod custom_actions;
pub mod dashboards;
pub mod exports;
pub mod health;
pub mod metadata;
pub mod notifications;
pub mod projects;
pub mod queries;
pub mod scim;
pub mod time_costs;
pub mod wiki;
pub mod work_packages;

pub fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}
