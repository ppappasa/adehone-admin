//! Upgrading a database with review history to the secret scan schema (migration 0017).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-011: review history and versions survive the rebuild; earlier rejections count as
/// administrator decisions; `AUTO_REJECTED` without an actor becomes possible and other actions
/// stay checked; the built-in rules are seeded and the rule set starts at version 1.
#[tokio::test]
async fn test_mig_011_upgrade_keeps_history_and_seeds_built_in_rules() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0017" {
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
         VALUES ('ver_r', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'REJECTED', 't')",
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at) \
         VALUES ('ver_a', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'ACTIVE', 't')",
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, actor_id, created_at) \
         VALUES ('srh_1', 'pkg_1', 'ver_r', 'REJECTED', 'usr_1', 't')",
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, created_at) \
         VALUES ('srh_2', 'pkg_1', NULL, 'DELETED', 't')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with review history");

    let history: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT id, action, actor_id FROM skill_review_history ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        history,
        [
            (
                "srh_1".to_owned(),
                "REJECTED".to_owned(),
                Some("usr_1".to_owned())
            ),
            ("srh_2".to_owned(), "DELETED".to_owned(), None),
        ]
    );
    let sources: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, reject_source FROM skill_versions ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        sources,
        [
            ("ver_a".to_owned(), None),
            ("ver_r".to_owned(), Some("admin".to_owned()))
        ]
    );

    sqlx::query(
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, created_at) \
         VALUES ('srh_3', 'pkg_1', 'ver_r', 'AUTO_REJECTED', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(sqlx::query(
        "INSERT INTO skill_review_history (id, skill_id, action, created_at) \
         VALUES ('srh_4', 'pkg_1', 'SOMETHING_ELSE', 't')"
    )
    .execute(&pool)
    .await
    .is_err());
    assert!(
        sqlx::query("UPDATE skill_versions SET reject_source = 'robot' WHERE id = 'ver_r'")
            .execute(&pool)
            .await
            .is_err()
    );

    let rules: Vec<(String, String, String)> =
        sqlx::query_as("SELECT id, kind, action FROM secret_scan_rules ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let ids: Vec<&str> = rules.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        ids,
        [
            "anthropic_api_key",
            "aws_access_key_id",
            "github_token",
            "google_api_key",
            "model_api_key",
            "private_key_block",
            "slack_token"
        ]
    );
    assert!(rules.iter().all(|r| r.1 == "builtin" && r.2 == "reject"));
    let version: i64 =
        sqlx::query_scalar("SELECT version FROM policies WHERE key = 'secret_scan_rules'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(version, 1);
}
