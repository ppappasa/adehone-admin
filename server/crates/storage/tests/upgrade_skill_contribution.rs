//! Upgrading a database with skills and open reservations to contribution support (migration 0016).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-010: versions and reservations from before keep their data and have no base version;
/// a base version can be stored without being a foreign key, so deleting that version later is
/// not blocked.
#[tokio::test]
async fn test_mig_010_upgrade_adds_base_version_without_a_foreign_key() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0016" {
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
         VALUES ('ver_1', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'ACTIVE', 't')",
        "INSERT INTO skill_uploads (id, user_id, skill_id, version_id, name, status, expires_at, created_at) \
         VALUES ('upl_1', 'usr_1', 'pkg_1', 'ver_1', 'n', 'RESERVED', '0', 't')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with skills");

    let version: (String, Option<String>) =
        sqlx::query_as("SELECT status, base_version_id FROM skill_versions WHERE id = 'ver_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(version, ("ACTIVE".to_owned(), None));
    let upload: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT base_version_id, contribution_policy FROM skill_uploads WHERE id = 'upl_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(upload, (None, None));

    // The base is a plain column: a version pointing at one that does not exist is accepted, and
    // deleting the pointed-to version is not blocked.
    sqlx::query(
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at, base_version_id) \
         VALUES ('ver_2', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'PENDING', 't', 'ver_1')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM skill_versions WHERE id = 'ver_1'")
        .execute(&pool)
        .await
        .unwrap();

    // The upload policy only takes the two known values.
    assert!(
        sqlx::query("UPDATE skill_uploads SET contribution_policy = 'anyone'")
            .execute(&pool)
            .await
            .is_err()
    );
}
