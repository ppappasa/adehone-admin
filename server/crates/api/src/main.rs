use std::net::SocketAddr;
use std::path::PathBuf;

use adehone_api::{bootstrap_system_admin, build_router, keystore, AppState};
use adehone_domain::{Clock, SystemClock};
use adehone_storage::{init_sqlite_pool, LocalFsBlobStore};
use anyhow::{bail, Context};
use sqlx::SqlitePool;
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;

const MASTER_KEY_FILE_ENV: &str = "ADEHONE_MASTER_KEY_FILE";
const USAGE: &str = "Usage: adehone-admin [init | show-lease-public-key | bootstrap-admin <loginId> <name> <password> [department]]";

async fn open_database() -> anyhow::Result<SqlitePool> {
    let db_url = std::env::var("ADEHONE_DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://adehone-admin.sqlite".into());
    init_sqlite_pool(&db_url)
        .await
        .context("failed to initialize SQLite WAL pool")
}

fn blob_dir() -> PathBuf {
    std::env::var_os("ADEHONE_BLOB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "./data/blobs".into())
}

// There is no default: where the master key lives must be an explicit operator decision.
fn master_key_file() -> anyhow::Result<PathBuf> {
    std::env::var_os(MASTER_KEY_FILE_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .with_context(|| {
            format!("set {MASTER_KEY_FILE_ENV} to a key file path outside the blob directory")
        })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => serve().await,
        Some("init") if args.len() == 1 => init().await,
        Some("show-lease-public-key") if args.len() == 1 => {
            let key = keystore::lease_public_key(&open_database().await?).await?;
            println!("{}", serde_json::to_string_pretty(&key)?);
            Ok(())
        }
        Some("bootstrap-admin") if args.len() >= 4 => {
            let db = open_database().await?;
            let dept = args.get(4).map(String::as_str).unwrap_or("Platform");
            let user_id =
                bootstrap_system_admin(&db, &SystemClock, &args[1], &args[2], &args[3], dept)
                    .await?;
            println!("Bootstrapped initial SYSTEM_ADMIN: {user_id}");
            Ok(())
        }
        _ => bail!(USAGE),
    }
}

async fn init() -> anyhow::Result<()> {
    let key_file = master_key_file()?;
    let report = keystore::initialize(
        &open_database().await?,
        &key_file,
        &blob_dir(),
        SystemClock.now_unix(),
    )
    .await?;
    let source = if report.created_key_file {
        "Created"
    } else {
        "Reused existing"
    };
    println!("{source} master key file: {}", key_file.display());
    println!("Back it up separately from the database and blob directory. Without it, stored skills cannot be decrypted.");
    println!("{}", serde_json::to_string_pretty(&report.lease)?);
    Ok(())
}

async fn serve() -> anyhow::Result<()> {
    let bind_addr: SocketAddr = std::env::var("ADEHONE_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .context("invalid ADEHONE_BIND socket address")?;
    let key_file = master_key_file()?;

    let db = open_database().await?;
    let blob_dir = blob_dir();
    let blobs = LocalFsBlobStore::new(blob_dir.clone())
        .await
        .context("failed to initialize local blob store")?;
    let keys = keystore::load(&db, &key_file, &blob_dir)
        .await
        .context("refusing to start without the installation's keys")?;
    let state = AppState::new(db, blobs, keys, 4);
    let app = build_router(state);

    let listener = TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "adehone-admin listening");
    axum::serve(listener, app).await?;
    Ok(())
}
