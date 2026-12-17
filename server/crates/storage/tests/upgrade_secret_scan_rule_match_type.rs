//! Upgrading the secret scan rule table with the match type (migration 0020, S7).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-014: existing rules, built-in and changed ones alike, become case-sensitive regular
/// expressions and keep their action, allow-list and version; the new columns refuse other values.
#[tokio::test]
async fn test_mig_014_upgrade_adds_match_type_and_keeps_rules() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0020" {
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
        "UPDATE secret_scan_rules SET action = 'warn', allow_json = '[\"x\"]', version = 3 \
         WHERE id = 'slack_token'",
    )
    .execute(&old)
    .await
    .unwrap();
    let (before,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM secret_scan_rules")
        .fetch_one(&old)
        .await
        .unwrap();
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade the secret scan rules");

    let rows: Vec<(String, String, i64, String, String, i64)> = sqlx::query_as(
        "SELECT id, match_type, case_insensitive, action, allow_json, version \
         FROM secret_scan_rules ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len() as i64, before, "no rule is lost");
    assert!(rows.len() >= 7, "the built-in rules are there");
    for (id, match_type, case_insensitive, action, allow, version) in &rows {
        assert_eq!(match_type, "regex", "{id}");
        assert_eq!(*case_insensitive, 0, "{id}");
        if id == "slack_token" {
            assert_eq!(
                (action.as_str(), allow.as_str(), *version),
                ("warn", "[\"x\"]", 3)
            );
        } else {
            assert_eq!(action, "reject", "{id}");
        }
    }

    for bad in [
        "UPDATE secret_scan_rules SET match_type = 'glob' WHERE id = 'slack_token'",
        "UPDATE secret_scan_rules SET case_insensitive = 2 WHERE id = 'slack_token'",
    ] {
        assert!(sqlx::query(bad).execute(&pool).await.is_err(), "{bad}");
    }
}
