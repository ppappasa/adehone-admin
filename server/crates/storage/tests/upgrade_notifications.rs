//! Upgrading an existing database to one with the notification inbox (migration 0014).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-008: a database at migration 0013 upgrades with its users intact and an empty inbox;
/// notifications can be stored and are removed together with their user.
#[tokio::test]
async fn test_mig_008_upgrade_adds_empty_notification_inbox() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0014" {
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
        "INSERT INTO users (id, login_id, name, purpose, status, created_at) \
         VALUES ('usr_a', 'login_a', 'Name', 'Purpose', 'ACTIVE', 't')",
    )
    .execute(&old)
    .await
    .unwrap();
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database without notifications");

    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    let inbox: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((users, inbox), (1, 0));

    sqlx::query(
        "INSERT INTO notifications (id, user_id, kind, title, body, created_at) \
         VALUES ('ntf_1', 'usr_a', 'skill.version_approved', 't', 'b', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(sqlx::query(
        "INSERT INTO notifications (id, user_id, kind, title, body, created_at) \
         VALUES ('ntf_2', 'usr_missing', 'k', 't', 'b', 't')"
    )
    .execute(&pool)
    .await
    .is_err());

    sqlx::query("DELETE FROM users WHERE id = 'usr_a'")
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
