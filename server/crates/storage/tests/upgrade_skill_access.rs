//! Upgrading a database that already holds users to the skill access permission (migration 0007,
//! ADR-0011).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-002: every existing account keeps its skill access, and the new columns accept and
/// clear a block without touching other rows.
#[tokio::test]
async fn test_mig_002_upgrade_leaves_existing_users_with_skill_access() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    // The schema as released before the permission: migrations 0001 to 0006.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0007" {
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
    for (id, login, status) in [
        ("usr_1", "a", "ACTIVE"),
        ("usr_2", "b", "REVOKED"),
        ("usr_3", "c", "PENDING"),
    ] {
        sqlx::query("INSERT INTO users (id, login_id, status, created_at) VALUES (?, ?, ?, 't')")
            .bind(id)
            .bind(login)
            .bind(status)
            .execute(&old)
            .await
            .unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with users");
    let blocked: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, skill_access_revoked_at, skill_access_revoked_reason FROM users ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(blocked.len(), 3);
    assert!(
        blocked
            .iter()
            .all(|(_, at, why)| at.is_none() && why.is_none()),
        "no existing account may lose skill access: {blocked:?}"
    );

    sqlx::query(
        "UPDATE users SET skill_access_revoked_at = 't2', skill_access_revoked_reason = 'why' \
         WHERE id = 'usr_1'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (others,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM users WHERE skill_access_revoked_at IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(others, 1);
}
