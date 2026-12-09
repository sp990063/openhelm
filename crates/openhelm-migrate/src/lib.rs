pub mod dry_run;
pub mod files;
pub mod pipeline;
pub mod report;
pub mod schema_probe;
pub mod transforms;

pub use report::{
    format_report_summary, AttachmentsAudit, MigrateConfig, MigrationReport, MissingAttachment,
    OosSkippedTable, PolymorphicBreakdown, SchemaDriftSummary, TableCountEntry,
};

use anyhow::Context;
use sqlx::PgPool;

pub async fn run_migration(cfg: MigrateConfig) -> anyhow::Result<MigrationReport> {
    files::validate_source_files_dir(&cfg.source_files)?;
    if cfg.dry_run {
        let source_pool = PgPool::connect(&cfg.source_pg)
            .await
            .context("connecting to source legacy PostgreSQL")?;
        let target_pool = PgPool::connect(&cfg.target_pg).await.ok();
        let (_profile, report) =
            dry_run::run_dry_run_probe(&source_pool, target_pool.as_ref(), &cfg, false).await?;
        Ok(report)
    } else {
        pipeline::run_live_migration(&cfg).await
    }
}
