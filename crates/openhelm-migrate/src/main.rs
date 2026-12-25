use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use openhelm_migrate::{format_report_summary, run_migration, MigrateConfig};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "openhelm-migrate",
    version,
    about = "Clean-room OpenProject PostgreSQL & files/ migrator CLI for OpenHelm"
)]
struct Cli {
    /// Source legacy OpenProject PostgreSQL connection URL
    #[arg(long, env = "OPENHELM_MIGRATE_SOURCE_PG")]
    source_pg: String,

    /// Source legacy OpenProject files/ attachment directory
    #[arg(long, env = "OPENHELM_MIGRATE_SOURCE_FILES")]
    source_files: PathBuf,

    /// Target OpenHelm PostgreSQL connection URL
    #[arg(long, env = "OPENHELM_MIGRATE_TARGET_PG")]
    target_pg: String,

    /// Target OpenHelm attachment directory
    #[arg(long, env = "OPENHELM_MIGRATE_TARGET_FILES")]
    target_files: PathBuf,

    /// Target organization ID
    #[arg(long, default_value_t = 1)]
    org_id: i64,

    /// Inspect source schema/files and output parity & skipped-table report without writing
    #[arg(long, default_value_t = false)]
    dry_run: bool,

    /// Allow live migration to proceed when attachment file byte sizes differ from legacy DB metadata
    #[arg(long, default_value_t = false)]
    allow_size_mismatch: bool,

    /// Optional path to write structured JSON migration report
    #[arg(long)]
    report_json: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "openhelm_migrate=info".into()),
        )
        .init();

    let cli = Cli::parse();

    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("{spinner:.green} [{elapsed_precise}] {msg}")
            .unwrap_or_else(|_| ProgressStyle::default_spinner()),
    );
    pb.set_message(if cli.dry_run {
        "Running openhelm-migrate --dry-run (read-only)..."
    } else {
        "Running openhelm-migrate live migration..."
    });

    let cfg = MigrateConfig {
        source_pg: cli.source_pg,
        source_files: cli.source_files,
        target_pg: cli.target_pg,
        target_files: cli.target_files,
        org_id: cli.org_id,
        dry_run: cli.dry_run,
        allow_size_mismatch: cli.allow_size_mismatch,
        report_json: cli.report_json.clone(),
    };

    let report = run_migration(cfg).await?;
    pb.finish_with_message(format!("openhelm-migrate finished ({})", report.status));

    println!("{}", format_report_summary(&report));

    if let Some(path) = cli.report_json {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(&report)?;
        std::fs::write(path, json)?;
    }

    Ok(())
}
