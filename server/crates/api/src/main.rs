use std::net::SocketAddr;

use adehone_api::{bootstrap_system_admin, build_router, AppState};
use adehone_crypto::{generate_content_key, MasterKeyRing};
use adehone_domain::SystemClock;
use adehone_storage::{init_sqlite_pool, LocalFsBlobStore};
use anyhow::{bail, Context};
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

    let db_url = std::env::var("ADEHONE_DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://adehone-admin.sqlite".into());

    // CLI subcommand: `adehone-admin bootstrap-admin <loginId> <name> <password> [department]`
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("bootstrap-admin") {
        if args.len() < 4 {
            bail!("Usage: adehone-admin bootstrap-admin <loginId> <name> <password> [department]");
        }
        let db = init_sqlite_pool(&db_url)
            .await
            .context("failed to initialize SQLite WAL pool")?;
        let dept = args.get(4).map(String::as_str).unwrap_or("Platform");
        let user_id =
            bootstrap_system_admin(&db, &SystemClock, &args[1], &args[2], &args[3], dept).await?;
        println!("Bootstrapped initial SYSTEM_ADMIN: {user_id}");
        return Ok(());
    }

    let bind_addr: SocketAddr = std::env::var("ADEHONE_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .context("invalid ADEHONE_BIND socket address")?;
    let blob_dir = std::env::var("ADEHONE_BLOB_DIR").unwrap_or_else(|_| "./data/blobs".into());

    let db = init_sqlite_pool(&db_url)
        .await
        .context("failed to initialize SQLite WAL pool")?;
    let blobs = LocalFsBlobStore::new(blob_dir)
        .await
        .context("failed to initialize local blob store")?;

    let master_keys = MasterKeyRing::new("dev-mk-1", generate_content_key());
    let state = AppState::new(db, blobs, master_keys, 4);
    let app = build_router(state);

    let listener = TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "adehone-admin listening");
    axum::serve(listener, app).await?;
    Ok(())
}
