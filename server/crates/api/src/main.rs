use std::net::SocketAddr;

use adehone_api::{build_router, AppState};
use adehone_crypto::{generate_content_key, MasterKeyRing};
use adehone_storage::{init_sqlite_pool, LocalFsBlobStore};
use anyhow::Context;
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let bind_addr: SocketAddr = std::env::var("ADEHONE_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .context("invalid ADEHONE_BIND socket address")?;
    let db_url = std::env::var("ADEHONE_DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://adehone-admin.sqlite".into());
    let blob_dir = std::env::var("ADEHONE_BLOB_DIR").unwrap_or_else(|_| "./data/blobs".into());

    let db = init_sqlite_pool(&db_url)
        .await
        .context("failed to initialize SQLite WAL pool")?;
    let blobs = LocalFsBlobStore::new(blob_dir)
        .await
        .context("failed to initialize local blob store")?;

    // Stage 0 placeholder key; Stage 2/5 will load separated KEK from external key file/KMS.
    let master_keys = MasterKeyRing::new("dev-mk-1", generate_content_key());
    let state = AppState::new(db, blobs, master_keys, 4);
    let app = build_router(state);

    let listener = TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "adehone-admin listening");
    axum::serve(listener, app).await?;
    Ok(())
}
