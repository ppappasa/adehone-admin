//! Upgrading an existing database to the audit log indexes (migration 0033, issue #109).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

async fn plan(pool: &SqlitePool, sql: &str) -> String {
    let steps: Vec<(i64, i64, i64, String)> = sqlx::query_as(&format!("EXPLAIN QUERY PLAN {sql}"))
        .fetch_all(pool)
        .await
        .unwrap();
    steps
        .into_iter()
        .map(|(_, _, _, detail)| detail)
        .collect::<Vec<_>>()
        .join("; ")
}

/// TEST-MIG-021: recorded entries survive, and one target's steps and one actor's activity are
/// searched through an index, already in order, instead of scanning the whole log.
#[tokio::test]
async fn test_mig_021_upgrade_indexes_the_audit_log_by_target_and_actor() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0033" {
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
        "INSERT INTO audit_logs (id, created_at, actor_id, action, target_type, target_id, result) \
         VALUES ('aud_1', '2026-12-18T00:00:00Z', 'usr_1', 'user.update', 'user', 'usr_2', 'SUCCESS')",
    )
    .execute(&old)
    .await
    .unwrap();
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade database to migration 0033");
    let (kept,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE id = 'aud_1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);

    let target = plan(
        &pool,
        "SELECT * FROM audit_logs l WHERE l.target_type = 'user' AND l.target_id = 'usr_2' \
         AND l.action IN ('admin.account.update', 'user.update') AND l.result = 'SUCCESS' \
         ORDER BY l.created_at ASC, l.rowid ASC",
    )
    .await;
    assert!(
        target.contains("SEARCH l USING INDEX idx_audit_logs_target"),
        "{target}"
    );
    assert!(!target.contains("TEMP B-TREE"), "{target}");

    let actor = plan(
        &pool,
        "SELECT * FROM audit_logs l WHERE l.actor_id = 'usr_1' \
         AND (NULL IS NULL OR l.created_at < NULL) \
         ORDER BY l.created_at DESC, l.id DESC LIMIT 51",
    )
    .await;
    assert!(
        actor.contains("SEARCH l USING INDEX idx_audit_logs_actor"),
        "{actor}"
    );
    assert!(!actor.contains("TEMP B-TREE"), "{actor}");
}
