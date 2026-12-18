use std::io::Read;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use sqlx::SqlitePool;
use synapse_lab_api::{
    backup, bootstrap_system_admin, build_router, keystore, mail_outbox, retention, AppState,
};
use synapse_lab_domain::{Clock, SystemClock};
use synapse_lab_storage::{init_sqlite_pool, LocalFsBlobStore};
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;

const MASTER_KEY_FILE_ENV: &str = "SYNAPSE_LAB_MASTER_KEY_FILE";
const PUBLIC_URL_ENV: &str = "SYNAPSE_LAB_PUBLIC_URL";
const TRUSTED_PROXIES_ENV: &str = "SYNAPSE_LAB_TRUSTED_PROXIES";
const USAGE: &str = "Usage: synapse-lab-console [init | bootstrap-admin <loginId> <name> <password|-> [department] | backup <dir> | verify-backup <dir> | restore <dir> | version]\n  A password of `-` is read from standard input.";

fn database_url() -> String {
    std::env::var("SYNAPSE_LAB_DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://synapse-lab-console.sqlite".into())
}

async fn open_database() -> anyhow::Result<SqlitePool> {
    init_sqlite_pool(&database_url())
        .await
        .context("failed to initialize SQLite WAL pool")
}

fn blob_dir() -> PathBuf {
    std::env::var_os("SYNAPSE_LAB_BLOB_DIR")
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
        Some("version") if args.len() == 1 => {
            println!("synapse-lab-console {}", synapse_lab_api::SERVER_VERSION);
            Ok(())
        }
        Some("backup") if args.len() == 2 => backup_to(Path::new(&args[1])).await,
        Some("verify-backup") if args.len() == 2 => {
            let manifest = backup::verify_backup(Path::new(&args[1]))?;
            println!(
                "Backup is intact: {} blobs, created {} by server {}",
                manifest.blobs.len(),
                manifest.created_at,
                manifest.server_id
            );
            println!(
                "Needs master key ids: {}",
                manifest.master_key_ids.join(", ")
            );
            Ok(())
        }
        Some("restore") if args.len() == 2 => restore_from(Path::new(&args[1])).await,
        Some("bootstrap-admin") if args.len() >= 4 && args.len() <= 5 => {
            let password = read_password(&args[3])?;
            let db = open_database().await?;
            let dept = args.get(4).map(String::as_str);
            let user_id =
                bootstrap_system_admin(&db, &SystemClock, &args[1], &args[2], &password, dept)
                    .await?;
            println!("Bootstrapped initial SYSTEM_ADMIN: {user_id}");
            Ok(())
        }
        _ => bail!(USAGE),
    }
}

/// A password given as `-` comes from stdin so it stays out of the process list and history.
fn read_password(arg: &str) -> anyhow::Result<zeroize::Zeroizing<String>> {
    if arg != "-" {
        return Ok(zeroize::Zeroizing::new(arg.to_owned()));
    }
    let mut input = zeroize::Zeroizing::new(String::new());
    std::io::stdin()
        .read_to_string(&mut input)
        .context("cannot read the password from standard input")?;
    let trimmed = input.trim_end_matches(['\r', '\n']).to_owned();
    Ok(zeroize::Zeroizing::new(trimmed))
}

async fn backup_to(dest: &Path) -> anyhow::Result<()> {
    let db = open_database().await?;
    let report = backup::create_backup(&db, &blob_dir(), dest, SystemClock.now_unix()).await?;
    println!(
        "Backup written to {}: {} blobs ({} bytes of ciphertext)",
        report.dir.display(),
        report.manifest.blobs.len(),
        report.manifest.blob_bytes
    );
    if report.skipped_deleted_blobs > 0 {
        println!(
            "{} ciphertext files of deleted records were already gone and not included.",
            report.skipped_deleted_blobs
        );
    }
    println!(
        "The master key file is NOT part of this backup. Keep it in a separate place (key ids: {}).",
        report.manifest.master_key_ids.join(", ")
    );
    Ok(())
}

async fn restore_from(dir: &Path) -> anyhow::Result<()> {
    let db_path = backup::sqlite_file_path(&database_url())?;
    let report = backup::restore_backup(dir, &db_path, &blob_dir(), &master_key_file()?).await?;
    println!(
        "Restored {} blobs; the master key file opens the restored data (server {}).",
        report.blob_count, report.manifest.server_id
    );
    println!("Start the server and sign in to finish the rehearsal.");
    Ok(())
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
    Ok(())
}

async fn serve() -> anyhow::Result<()> {
    let bind_addr: SocketAddr = std::env::var("SYNAPSE_LAB_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .context("invalid SYNAPSE_LAB_BIND socket address")?;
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
    if let Some(raw) = std::env::var_os(PUBLIC_URL_ENV) {
        let raw = raw.to_string_lossy();
        state
            .set_public_url(&raw)
            .with_context(|| format!("invalid {PUBLIC_URL_ENV}"))?;
    } else {
        info!("{PUBLIC_URL_ENV} is not set; signup-settings will carry no signup link");
    }
    // Whose `X-Forwarded-For` is believed when counting attempts per address (issue #97). The
    // default is the proxy on this same host; an empty value trusts no one.
    if let Some(raw) = std::env::var_os(TRUSTED_PROXIES_ENV) {
        let proxies = synapse_lab_api::client_ip::TrustedProxies::parse(&raw.to_string_lossy())
            .map_err(|e| anyhow::anyhow!(e))
            .with_context(|| format!("invalid {TRUSTED_PROXIES_ENV}"))?;
        state.set_trusted_proxies(proxies);
    }
    let app = build_router(state.clone());

    let listener = TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "synapse-lab-console listening");
    // Started only once the server is certain to run, so a failed start deletes nothing.
    let mailer = mail_outbox::spawn(state.clone());
    let cleanup = retention::spawn(state);
    // The peer address is what the per-address limits count (issue #97).
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    cleanup.abort();
    mailer.abort();
    info!("synapse-lab-console stopped");
    Ok(())
}

/// Finishes in-flight requests when systemd or a container runtime asks the process to stop.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("shutdown requested");
}
