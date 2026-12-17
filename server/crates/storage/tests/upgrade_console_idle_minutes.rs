//! Upgrading accounts with the console idle timeout (migration 0021, ADR-0023).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-015: existing accounts keep their rows and version and get the default of 30 minutes;
/// the column refuses anything but the presets.
#[tokio::test]
async fn test_mig_015_upgrade_gives_accounts_the_default_idle_timeout() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0021" {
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
        "INSERT INTO users (id, login_id, status, version, created_at) VALUES \
         ('usr_1', 'admin.kim', 'ACTIVE', 4, 't'), ('usr_2', 'user.lee', 'PENDING', 1, 't')",
    )
    .execute(&old)
    .await
    .unwrap();
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade the accounts");

    let rows: Vec<(String, i64, i64)> =
        sqlx::query_as("SELECT login_id, version, console_idle_minutes FROM users ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            ("admin.kim".to_owned(), 4, 30),
            ("user.lee".to_owned(), 1, 30)
        ]
    );

    for minutes in [15, 30, 60, 180, 360] {
        sqlx::query("UPDATE users SET console_idle_minutes = ? WHERE id = 'usr_1'")
            .bind(minutes)
            .execute(&pool)
            .await
            .unwrap();
    }
    for minutes in [0, 45, 720, -1] {
        assert!(
            sqlx::query("UPDATE users SET console_idle_minutes = ? WHERE id = 'usr_1'")
                .bind(minutes)
                .execute(&pool)
                .await
                .is_err(),
            "{minutes}"
        );
    }
}
