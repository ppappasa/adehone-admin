//! Upgrading a database that holds devices registered with a public key (migration 0008, ADR-0012).

use std::path::Path;

use adehone_storage::init_sqlite_pool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tempfile::TempDir;

/// TEST-MIG-003: registered devices survive the upgrade unchanged, and a device row without a key
/// is accepted afterwards.
#[tokio::test]
async fn test_mig_003_upgrade_keeps_existing_devices() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0008" {
            std::fs::copy(entry.path(), scratch.path().join(name)).unwrap();
        }
    }
    let old = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&db)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    Migrator::new(scratch.path())
        .await
        .unwrap()
        .run(&old)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_1', 'a', 'ACTIVE', 't')",
    )
    .execute(&old)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO devices (id, user_id, name, os, app_version, public_key_b64, last_seen_at) \
         VALUES ('dev_1', 'usr_1', 'PC', 'Windows 11', '1.0', 'legacy-key', '1')",
    )
    .execute(&old)
    .await
    .unwrap();
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with devices");
    let (name, key): (String, String) =
        sqlx::query_as("SELECT name, public_key_b64 FROM devices WHERE id = 'dev_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((name.as_str(), key.as_str()), ("PC", "legacy-key"));

    sqlx::query(
        "INSERT INTO devices (id, user_id, name, os, app_version, public_key_b64, last_seen_at) \
         VALUES ('dev_2', 'usr_1', 'PC', 'Windows 11', '1.1', '', '2')",
    )
    .execute(&pool)
    .await
    .unwrap();
}
