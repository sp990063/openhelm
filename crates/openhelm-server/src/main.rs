use openhelm_db::{create_pool, ensure_admin_bootstrap, run_migrations, DbConfig};
use openhelm_server::build_router;
use openhelm_server::config::ServerConfig;
use openhelm_server::state::AppState;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,openhelm_server=debug".into()),
        )
        .init();

    // Subcommands: `openhelm-server backup <file>` / `restore <file>`
    // wrap pg_dump/pg_restore against DATABASE_URL plus a note to archive
    // OPENHELM_FILES_DIR alongside. No subcommand = run the server.
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && (args[1] == "backup" || args[1] == "restore") {
        let database_url = std::env::var("DATABASE_URL")
            .map_err(|_| anyhow::anyhow!("DATABASE_URL must be set for backup/restore"))?;
        // Keep the password out of argv (visible in `ps`): pass via
        // PGPASSWORD and hand pg_dump/pg_restore a password-free URL.
        let (safe_url, password) = split_db_password(&database_url);
        let (program, extra): (&str, Vec<&str>) = if args[1] == "backup" {
            ("pg_dump", vec!["-Fc", "-f", &args[2], &safe_url])
        } else {
            ("pg_restore", vec!["--clean", "--if-exists", "-d", &safe_url, &args[2]])
        };
        let mut cmd = std::process::Command::new(program);
        cmd.args(&extra);
        if let Some(pw) = password {
            cmd.env("PGPASSWORD", pw);
        }
        let status = cmd.status()?;
        if !status.success() {
            anyhow::bail!("{program} failed with {status}");
        }
        println!(
            "{} complete: {}. Remember to archive/restore OPENHELM_FILES_DIR (attachments) alongside the database.",
            args[1], args[2]
        );
        return Ok(());
    }

    let config = ServerConfig::from_env();
    if let Err(e) = config.validate() { anyhow::bail!(e); }
    let pool = create_pool(&DbConfig::from_url(config.database_url.clone())).await?;
    run_migrations(&pool).await?;
    ensure_admin_bootstrap(&pool).await?;

    let listen_addr = config.listen_addr.clone();
    let state = AppState::new(pool, config)?;
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(&listen_addr).await?;
    tracing::info!("OpenHelm server listening on {listen_addr}");
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await?;
    Ok(())
}

/// Split `postgres://user:password@host/db` into a password-free URL and
/// the password, so credentials never appear in process argv.
fn split_db_password(url: &str) -> (String, Option<String>) {
    if let Some(scheme_end) = url.find("://") {
        let rest = &url[scheme_end + 3..];
        if let Some(at) = rest.rfind('@') {
            let userinfo = &rest[..at];
            if let Some(colon) = userinfo.find(':') {
                let (user, password) = userinfo.split_at(colon);
                return (
                    format!("{}://{}@{}", &url[..scheme_end], user, &rest[at + 1..]),
                    Some(password[1..].to_string()),
                );
            }
        }
    }
    (url.to_string(), None)
}
