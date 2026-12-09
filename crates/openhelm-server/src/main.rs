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

    let config = ServerConfig::from_env();
    let pool = create_pool(&DbConfig::from_url(config.database_url.clone())).await?;
    run_migrations(&pool).await?;
    ensure_admin_bootstrap(&pool).await?;

    let listen_addr = config.listen_addr.clone();
    let state = AppState::new(pool, config)?;
    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind(&listen_addr).await?;
    tracing::info!("OpenHelm server listening on {listen_addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
