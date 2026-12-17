//! Upgrading a database that holds managed departments (migration 0011, ADR-0015).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-005: users keep their department as text, rows that reference users survive the
/// rebuild of `users`, foreign keys still hold afterwards, and `departments` and `extra_json` are
/// gone.
#[tokio::test]
async fn test_mig_005_upgrade_keeps_department_name_as_text() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0011" {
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
        "INSERT INTO departments (id, name, active, created_at) VALUES ('dep_1', 'Engineering', 1, 't')",
        "INSERT INTO users (id, login_id, name, department_id, purpose, extra_json, status, created_at, \
         rejection_reason, skill_access_revoked_at, skill_access_revoked_reason) \
         VALUES ('usr_1', 'a', 'A', 'dep_1', 'p', '{\"x\":1}', 'REJECTED', 't', 'why', 's', 'r')",
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_2', 'b', 'ACTIVE', 't')",
        "INSERT INTO user_status_history (id, user_id, to_status, created_at) VALUES ('ush_1', 'usr_1', 'REJECTED', 't')",
        "INSERT INTO app_sessions (id, user_id, access_hash, refresh_hash, family_id, expires_at) \
         VALUES ('ses_1', 'usr_2', 'ah', 'rh', 'fam_1', '99')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with departments");

    let row: (String, Option<String>, String, String, String, String) = sqlx::query_as(
        "SELECT name, department, status, rejection_reason, skill_access_revoked_at, \
         skill_access_revoked_reason FROM users WHERE id = 'usr_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            "A".into(),
            Some("Engineering".into()),
            "REJECTED".into(),
            "why".into(),
            "s".into(),
            "r".into()
        )
    );
    let none: Option<String> =
        sqlx::query_scalar("SELECT department FROM users WHERE id = 'usr_2'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(none, None);

    let history: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_status_history")
        .fetch_one(&pool)
        .await
        .unwrap();
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((history, sessions), (1, 1));

    let present: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE name = 'departments'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(present, 0, "departments must be dropped");
    let extra: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('users') WHERE name IN ('extra_json', 'department_id')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(extra, 0, "extra_json and department_id must be dropped");

    // Child tables still reference the rebuilt users table, and the pool enforces it.
    let orphan = sqlx::query(
        "INSERT INTO user_status_history (id, user_id, to_status, created_at) VALUES ('ush_2', 'nobody', 'ACTIVE', 't')",
    )
    .execute(&pool)
    .await;
    assert!(
        orphan.is_err(),
        "foreign keys must be enforced after the upgrade"
    );
}
