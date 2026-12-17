//! Upgrading accounts and signup submissions with sealed email and phone (migration 0023,
//! ADR-0026).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-016: existing accounts and submissions keep their rows and values and get no sealed
/// contact; new sealed values are stored on both.
#[tokio::test]
async fn test_mig_016_upgrade_leaves_existing_accounts_without_contact() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0023" {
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
        "INSERT INTO users (id, login_id, name, department, purpose, status, version, created_at) \
         VALUES ('usr_1', 'user.lee', 'Lee', 'QA', 'Internal tooling work', 'PENDING', 3, 't')",
    )
    .execute(&old)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_status_history (id, user_id, from_status, to_status, actor_id, created_at) \
         VALUES ('ush_1', 'usr_1', NULL, 'PENDING', 'usr_1', 't')",
    )
    .execute(&old)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO signup_applications (history_id, user_id, name, department, purpose, created_at) \
         VALUES ('ush_1', 'usr_1', 'Lee', 'QA', 'Internal tooling work', 't')",
    )
    .execute(&old)
    .await
    .unwrap();
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade the accounts");

    type Row = (String, String, i64, Option<String>);
    let user: Row = sqlx::query_as(
        "SELECT login_id, name, version, contact_sealed FROM users WHERE id = 'usr_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(user, ("user.lee".to_owned(), "Lee".to_owned(), 3, None));
    let copy: (String, Option<String>) = sqlx::query_as(
        "SELECT purpose, contact_sealed FROM signup_applications WHERE history_id = 'ush_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(copy, ("Internal tooling work".to_owned(), None));

    sqlx::query("UPDATE users SET contact_sealed = '{}' WHERE id = 'usr_1'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE signup_applications SET contact_sealed = '{}' WHERE history_id = 'ush_1'")
        .execute(&pool)
        .await
        .unwrap();
}
