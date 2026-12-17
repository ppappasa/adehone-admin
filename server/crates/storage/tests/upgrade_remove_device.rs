//! Upgrading a database that holds devices and a lease key (migration 0009, ADR-0013).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-003: existing sessions survive the removal of devices and the lease key, and both
/// tables are gone afterwards.
#[tokio::test]
async fn test_mig_003_upgrade_keeps_sessions_and_drops_devices() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0009" {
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
    for sql in [
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_1', 'a', 'ACTIVE', 't')",
        "INSERT INTO devices (id, user_id, name, os, app_version, public_key_b64, last_seen_at) \
         VALUES ('dev_1', 'usr_1', 'PC', 'Windows 11', '1.0', '', '1')",
        "INSERT INTO app_sessions (id, user_id, device_id, access_hash, refresh_hash, family_id, expires_at) \
         VALUES ('ses_1', 'usr_1', 'dev_1', 'ah', 'rh', 'fam_1', '99')",
        "INSERT INTO password_change_tokens (id, user_id, token_hash, pending_device_json, expires_at) \
         VALUES ('pct_1', 'usr_1', 'th', '{}', '99')",
        "INSERT INTO lease_keys (kid, public_key_b64, encrypted_private_key_json, state, created_at) \
         VALUES ('lk_1', 'pk', '{}', 'ACTIVE', 't')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with devices");
    let (user_id, family_id): (String, String) =
        sqlx::query_as("SELECT user_id, family_id FROM app_sessions WHERE access_hash = 'ah'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((user_id.as_str(), family_id.as_str()), ("usr_1", "fam_1"));
    let tokens: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM password_change_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tokens, 1);
    for table in ["devices", "lease_keys"] {
        let present: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE name = ?")
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(present, 0, "{table} must be dropped");
    }
}
