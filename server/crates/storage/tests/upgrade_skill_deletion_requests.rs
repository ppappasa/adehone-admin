//! Upgrading a database with review history to the deletion request schema (migration 0018).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-012: review history survives the rebuild; the deletion actions and `request_id`
/// become possible while other actions stay checked; a skill has at most one pending request
/// and a decided one frees the slot.
#[tokio::test]
async fn test_mig_012_upgrade_keeps_history_and_adds_deletion_requests() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0018" {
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
        "INSERT INTO skills (id, owner_id, name, created_at) VALUES ('pkg_1', 'usr_1', 'n', 't')",
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at) \
         VALUES ('ver_a', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'ACTIVE', 't')",
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, actor_id, created_at) \
         VALUES ('srh_1', 'pkg_1', 'ver_a', 'APPROVED', 'usr_1', 't')",
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, created_at) \
         VALUES ('srh_2', 'pkg_1', NULL, 'AUTO_REJECTED', 't')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with review history");

    let history: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, action, actor_id, request_id FROM skill_review_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        [
            (
                "srh_1".to_owned(),
                "APPROVED".to_owned(),
                Some("usr_1".to_owned()),
                None
            ),
            ("srh_2".to_owned(), "AUTO_REJECTED".to_owned(), None, None),
        ]
    );

    for (id, action) in [
        ("srh_3", "DELETE_REQUESTED"),
        ("srh_4", "DELETE_REQUEST_REJECTED"),
        ("srh_5", "DELETE_REQUEST_WITHDRAWN"),
    ] {
        sqlx::query(
            "INSERT INTO skill_review_history (id, skill_id, action, actor_id, created_at, request_id) \
             VALUES (?, 'pkg_1', ?, 'usr_1', 't', 'sdr_1')",
        )
        .bind(id)
        .bind(action)
        .execute(&pool)
        .await
        .unwrap();
    }
    assert!(sqlx::query(
        "INSERT INTO skill_review_history (id, skill_id, action, created_at) \
         VALUES ('srh_9', 'pkg_1', 'SOMETHING_ELSE', 't')"
    )
    .execute(&pool)
    .await
    .is_err());

    let insert = |id: &'static str| {
        sqlx::query(
            "INSERT INTO skill_deletion_requests (id, skill_id, requested_by, reason, created_at) \
             VALUES (?, 'pkg_1', 'usr_1', 'r', 't')",
        )
        .bind(id)
    };
    insert("sdr_1").execute(&pool).await.unwrap();
    assert!(
        insert("sdr_2").execute(&pool).await.is_err(),
        "one pending request per skill"
    );
    sqlx::query("UPDATE skill_deletion_requests SET status = 'REJECTED', closed_at = 't' WHERE id = 'sdr_1'")
        .execute(&pool)
        .await
        .unwrap();
    insert("sdr_2")
        .execute(&pool)
        .await
        .expect("a decided request frees the slot");
    assert!(
        sqlx::query("UPDATE skill_deletion_requests SET status = 'DONE' WHERE id = 'sdr_2'")
            .execute(&pool)
            .await
            .is_err()
    );
    let (version,): (i64,) =
        sqlx::query_as("SELECT version FROM skill_deletion_requests WHERE id = 'sdr_2'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(version, 1);
}
