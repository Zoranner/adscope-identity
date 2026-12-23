use std::time::Duration;

use adscope_core::{AppState, CoreConfig, build_router, load_env_file};
use adscope_store::{Repository, oidc::OidcStore, session::SessionStore};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();
    load_env_file(".env")?;
    let config = CoreConfig::from_env()?;
    let repository = Repository::connect(&config.database_url).await?;
    let connection = repository.connection();
    let session_store = SessionStore::from_connection(connection.clone());
    let oidc_store = OidcStore::from_connection(connection);
    repository.initialize_schema().await?;
    repository
        .ensure_bootstrap_identity_admins(&config.bootstrap_identity_admin_person_ids)
        .await?;
    let state = AppState::from_config(repository, session_store, oidc_store, &config)?;
    state.initialize_keys().await?;
    let maintenance = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            if let Err(error) = maintenance.maintenance_once().await {
                tracing::warn!(%error, "center maintenance failed");
            }
        }
    });
    let listener = TcpListener::bind(&config.bind_addr).await?;
    tracing::info!(bind_addr = %config.bind_addr, "starting Adscope center service");
    axum::serve(listener, build_router(state)).await?;
    Ok(())
}
