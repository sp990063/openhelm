use crate::DbError;
use sqlx::PgPool;
use std::path::Path;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

pub async fn run_migrations(pool: &PgPool) -> Result<(), DbError> {
    MIGRATOR.run(pool).await?;
    Ok(())
}

pub async fn run_migrations_from_dir(pool: &PgPool, path: &Path) -> Result<(), DbError> {
    let migrator = sqlx::migrate::Migrator::new(path).await?;
    migrator.run(pool).await?;
    Ok(())
}
