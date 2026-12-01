//! Storage abstraction layer: SQLite (WAL) pool bootstrap + ciphertext BlobStore.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use thiserror::Error;
use tokio::fs;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("blob I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid blob hash identifier: {0}")]
    InvalidBlobHash(String),
    #[error("blob not found: {0}")]
    BlobNotFound(String),
}

/// Initializes a SQLite connection pool configured for WAL mode, foreign keys,
/// and 5-second busy timeout, then applies embedded schema migrations.
pub async fn init_sqlite_pool(database_url: &str) -> Result<SqlitePool, StorageError> {
    let options = SqliteConnectOptions::from_str(database_url)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// Verifies database readiness (`SELECT 1`).
pub async fn ping_db(pool: &SqlitePool) -> Result<(), StorageError> {
    sqlx::query("SELECT 1").execute(pool).await?;
    Ok(())
}

/// Ciphertext blob storage interface (local FS in Phase 1; S3-compatible later).
#[derive(Debug, Clone)]
pub struct LocalFsBlobStore {
    root: PathBuf,
}

impl LocalFsBlobStore {
    pub async fn new(root: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let root = root.into();
        fs::create_dir_all(&root).await?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Writes ciphertext atomically using its SHA-256 hex digest as filename.
    pub async fn put_ciphertext(&self, ciphertext: &[u8]) -> Result<String, StorageError> {
        let mut hasher = Sha256::new();
        hasher.update(ciphertext);
        let sha_hex = hex::encode(hasher.finalize());
        let dest = self.blob_path(&sha_hex)?;

        if fs::try_exists(&dest).await? {
            return Ok(sha_hex);
        }

        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp_name = format!(".tmp-{sha_hex}-{}", std::process::id());
        let tmp_path = self.root.join(tmp_name);
        fs::write(&tmp_path, ciphertext).await?;
        fs::rename(&tmp_path, &dest).await?;
        Ok(sha_hex)
    }

    pub async fn get_ciphertext(&self, sha_hex: &str) -> Result<Vec<u8>, StorageError> {
        let path = self.blob_path(sha_hex)?;
        match fs::read(&path).await {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(StorageError::BlobNotFound(sha_hex.to_owned()))
            }
            Err(e) => Err(StorageError::Io(e)),
        }
    }

    pub async fn delete_ciphertext(&self, sha_hex: &str) -> Result<(), StorageError> {
        let path = self.blob_path(sha_hex)?;
        match fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(StorageError::Io(e)),
        }
    }

    pub async fn check_writable(&self) -> Result<(), StorageError> {
        let probe = self.root.join(format!(".readyz-{}", std::process::id()));
        fs::write(&probe, b"ok").await?;
        let _ = fs::remove_file(&probe).await;
        Ok(())
    }

    fn blob_path(&self, sha_hex: &str) -> Result<PathBuf, StorageError> {
        if sha_hex.len() != 64
            || !sha_hex
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(StorageError::InvalidBlobHash(sha_hex.to_owned()));
        }
        Ok(self.root.join(&sha_hex[0..2]).join(sha_hex))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn sqlite_wal_migrations_and_blob_store_work() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("test.sqlite");
        let db_url = format!("sqlite://{}", db_path.display());

        let pool = init_sqlite_pool(&db_url).await.unwrap();
        ping_db(&pool).await.unwrap();

        let (mode,): (String,) = sqlx::query_as("PRAGMA journal_mode;")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");

        let store = LocalFsBlobStore::new(dir.path().join("blobs"))
            .await
            .unwrap();
        store.check_writable().await.unwrap();
        let hash = store.put_ciphertext(b"encrypted-bytes").await.unwrap();
        assert_eq!(
            store.get_ciphertext(&hash).await.unwrap(),
            b"encrypted-bytes"
        );
        store.delete_ciphertext(&hash).await.unwrap();
        assert!(matches!(
            store.get_ciphertext(&hash).await,
            Err(StorageError::BlobNotFound(_))
        ));
        assert!(matches!(
            store.get_ciphertext("../escape").await,
            Err(StorageError::InvalidBlobHash(_))
        ));
    }
}
