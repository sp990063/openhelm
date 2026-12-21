pub mod bootstrap;
pub mod error;
pub mod migrations;
pub mod pool;
pub mod repos;

pub const LOCK_NS_ORG_MEMBERSHIPS: i32 = 1;
pub const LOCK_NS_PROJECTS: i32 = 2;
pub const LOCK_NS_WORK_PACKAGES: i32 = 1003;
pub const LOCK_NS_WP_RELATIONS: i32 = 1004;
pub const LOCK_NS_APPROVALS: i32 = 1005;
pub const LOCK_NS_BOARDS: i32 = 1006;
pub const LOCK_NS_SPRINTS_BACKLOG: i32 = 1007;
pub const LOCK_NS_WIKI: i32 = 1008;
pub const LOCK_NS_TIME_ENTRIES: i32 = 1009;
pub const LOCK_NS_GRIDS: i32 = 1010;

pub use bootstrap::ensure_admin_bootstrap;
pub use error::DbError;
pub use migrations::{run_migrations, run_migrations_from_dir, MIGRATOR};
pub use pool::{create_pool, health_check, DbConfig};
pub use repos::*;
