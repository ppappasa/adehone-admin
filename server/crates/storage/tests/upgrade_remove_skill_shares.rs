//! Upgrading a database with share links to the schema without them (migration 0019, ADR-0022).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-013: the share link table and the replayable responses of link creation go; skills,
/// versions, audit entries of past links and other idempotency keys stay.
#[tokio::test]
async fn test_mig_013_upgrade_removes_share_links_and_keeps_the_rest() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0019" {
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
    // The routes are what a server of that time stored, under the product's old name (ADR-0046).
    for sql in [
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_1', 'a', 'ACTIVE', 't')",
        "INSERT INTO skills (id, owner_id, name, created_at) VALUES ('pkg_1', 'usr_1', 'n', 't')",
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at) \
         VALUES ('ver_a', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'ACTIVE', 't')",
        "INSERT INTO skill_shares (id, skill_id, pinned_version_id, created_by, created_at) \
         VALUES ('shr_1', 'pkg_1', 'ver_a', 'usr_1', 't')",
        "INSERT INTO audit_logs (id, created_at, actor_id, action, target_type, target_id, result) \
         VALUES ('aud_1', 't', 'usr_1', 'skill_share.create', 'skill_share', 'shr_1', 'SUCCESS')",
        "INSERT INTO idempotency_keys (scope_key, route, idempotency_key, request_hash, \
         response_status, response_body_json, expires_at) \
         VALUES ('usr_1', 'POST /v1/adehone/skills/pkg_1/shares', 'k1', 'h', 201, '{}', '9'), \
                ('usr_1', 'POST /v1/adehone/skills/uploads', 'k2', 'h', 201, '{}', '9')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with share links");

    let (tables,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'skill_shares'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tables, 0, "the share link table is gone");

    let routes: Vec<(String,)> =
        sqlx::query_as("SELECT route FROM idempotency_keys ORDER BY route")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(routes, [("POST /v1/adehone/skills/uploads".to_owned(),)]);

    let (skills, versions, audits): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM skills), (SELECT COUNT(*) FROM skill_versions), \
                (SELECT COUNT(*) FROM audit_logs WHERE action = 'skill_share.create')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((skills, versions, audits), (1, 1, 1));

    // Deleting a version no longer trips over a link pinning it.
    sqlx::query("DELETE FROM skill_versions WHERE id = 'ver_a'")
        .execute(&pool)
        .await
        .expect("no share link references the version");
}
