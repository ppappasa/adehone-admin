//! Upgrading a database that already holds skills to skill share approval (migration 0005).

use std::path::Path;

use adehone_storage::init_sqlite_pool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use tempfile::TempDir;

/// The schema as released before skill approval: migrations 0001 to 0004.
async fn previous_release(db: &Path, scratch: &Path) -> SqlitePool {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0005" {
            std::fs::copy(entry.path(), scratch.join(name)).unwrap();
        }
    }
    let pool = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(db)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    Migrator::new(scratch)
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    pool
}

async fn run(pool: &SqlitePool, sql: &str) -> Result<(), sqlx::Error> {
    sqlx::query(sql).execute(pool).await.map(|_| ())
}

fn insert_version(id: &str, status: &str) -> String {
    format!(
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at) \
         VALUES ('{id}', 'pkg_1', 'd', 'a', 'b', 1, '{{}}', '{{}}', '{status}', 't')"
    )
}

/// TEST-MIG-001: existing versions keep their state and pinned share links, the publisher is
/// recovered from the upload record, no history is invented, and the new constraints hold.
#[tokio::test]
async fn test_mig_001_upgrade_keeps_existing_skills_and_pinned_shares() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let old = previous_release(&db, scratch.path()).await;
    for sql in [
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_1', 'a', 'ACTIVE', 't')",
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_2', 'b', 'ACTIVE', 't')",
        "INSERT INTO skills (id, owner_id, name, created_at) VALUES ('pkg_1', 'usr_2', 'n', 't')",
        &insert_version("ver_active", "ACTIVE"),
        &insert_version("ver_blocked", "BLOCKED"),
        "UPDATE skill_versions SET version = 3, block_reason = 'why' WHERE id = 'ver_blocked'",
        // Published by usr_1 before the skill was handed to usr_2.
        "INSERT INTO skill_uploads (id, user_id, skill_id, version_id, name, status, expires_at, created_at) \
         VALUES ('upl_1', 'usr_1', 'pkg_1', 'ver_active', 'n', 'FINALIZED', '0', 't')",
        "INSERT INTO skill_shares (id, skill_id, pinned_version_id, created_by, created_at, version) \
         VALUES ('shr_1', 'pkg_1', 'ver_active', 'usr_1', 't', 4)",
    ] {
        run(&old, sql).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with data");

    #[allow(clippy::type_complexity)]
    let versions: Vec<(String, String, i64, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, status, version, block_reason, published_by FROM skill_versions ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        versions,
        vec![
            (
                "ver_active".into(),
                "ACTIVE".into(),
                1,
                None,
                Some("usr_1".into())
            ),
            (
                "ver_blocked".into(),
                "BLOCKED".into(),
                3,
                Some("why".into()),
                None
            ),
        ]
    );
    let share: (String, i64) =
        sqlx::query_as("SELECT pinned_version_id, version FROM skill_shares WHERE id = 'shr_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(share, ("ver_active".into(), 4));
    let (history,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM skill_review_history")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history, 0);

    let violations = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(violations.is_empty());
    // The rebuilt tables still enforce the pin, and a skill takes one pending request.
    assert!(
        run(&pool, "DELETE FROM skill_versions WHERE id = 'ver_active'")
            .await
            .is_err()
    );
    run(&pool, &insert_version("ver_pending", "PENDING"))
        .await
        .unwrap();
    assert!(run(&pool, &insert_version("ver_second", "PENDING"))
        .await
        .is_err());
    assert!(run(&pool, &insert_version("ver_odd", "UNKNOWN"))
        .await
        .is_err());
}
