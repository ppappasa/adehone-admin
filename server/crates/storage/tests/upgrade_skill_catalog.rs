//! Upgrading a database with approved skill versions to the catalog schema (migration 0015).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

fn version(id: &str, skill: &str, status: &str, created_at: &str) -> String {
    format!(
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at) \
         VALUES ('{id}', '{skill}', 'd', 'a', 'b', 1, '{{}}', '{{}}', '{status}', '{created_at}')"
    )
}

/// TEST-MIG-009: approved versions get per-skill numbers in the order of creation (ties by id),
/// others none; the approval time comes from the review history or falls back to creation; skills
/// start as `owner_only`; no download is counted before the upgrade.
#[tokio::test]
async fn test_mig_009_upgrade_numbers_approved_versions_and_starts_statistics_empty() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0015" {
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
        "INSERT INTO users (id, login_id, status, created_at) VALUES ('usr_1', 'a', 'ACTIVE', 't')"
            .to_owned(),
        "INSERT INTO skills (id, owner_id, name, created_at) VALUES ('pkg_1', 'usr_1', 'one', 't')"
            .to_owned(),
        "INSERT INTO skills (id, owner_id, name, created_at) VALUES ('pkg_2', 'usr_1', 'two', 't')"
            .to_owned(),
        version("ver_a", "pkg_1", "ACTIVE", "2026-01-01T00:00:00Z"),
        version("ver_b", "pkg_1", "BLOCKED", "2026-01-02T00:00:00Z"),
        version("ver_c", "pkg_1", "REJECTED", "2026-01-03T00:00:00Z"),
        // Same creation time as ver_d2: the id decides.
        version("ver_d2", "pkg_1", "ACTIVE", "2026-01-04T00:00:00Z"),
        version("ver_d1", "pkg_1", "ACTIVE", "2026-01-04T00:00:00Z"),
        version("ver_p", "pkg_1", "PENDING", "2026-01-05T00:00:00Z"),
        version("ver_w", "pkg_1", "WITHDRAWN", "2026-01-06T00:00:00Z"),
        version("ver_o", "pkg_2", "ACTIVE", "2026-02-01T00:00:00Z"),
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, created_at) \
         VALUES ('srh_1', 'pkg_1', 'ver_a', 'APPROVED', '2026-01-01T09:00:00Z')"
            .to_owned(),
        "INSERT INTO skill_review_history (id, skill_id, version_id, action, created_at) \
         VALUES ('srh_2', 'pkg_1', 'ver_a', 'APPROVED', '2026-01-01T10:00:00Z')"
            .to_owned(),
    ] {
        sqlx::query(&sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with approved versions");

    let rows: Vec<(String, Option<i64>, Option<String>)> =
        sqlx::query_as("SELECT id, version_number, approved_at FROM skill_versions ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let get = |id: &str| rows.iter().find(|r| r.0 == id).unwrap().clone();
    assert_eq!(get("ver_a").1, Some(1));
    assert_eq!(get("ver_b").1, Some(2));
    assert_eq!(get("ver_d1").1, Some(3));
    assert_eq!(get("ver_d2").1, Some(4));
    assert_eq!(get("ver_o").1, Some(1)); // numbered per skill
    for none in ["ver_c", "ver_p", "ver_w"] {
        assert_eq!(get(none).1, None, "{none}");
        assert_eq!(get(none).2, None, "{none}");
    }
    // The latest approval entry, or the creation time without one.
    assert_eq!(get("ver_a").2.as_deref(), Some("2026-01-01T10:00:00Z"));
    assert_eq!(get("ver_b").2.as_deref(), Some("2026-01-02T00:00:00Z"));

    let policies: Vec<(String,)> =
        sqlx::query_as("SELECT DISTINCT contribution_policy FROM skills")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(policies, [("owner_only".to_owned(),)]);
    let downloads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skill_downloads")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(downloads, 0);

    // Numbers are unique per skill, and downloads follow their skill when it is deleted.
    assert!(
        sqlx::query("UPDATE skill_versions SET version_number = 1 WHERE id = 'ver_b'")
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query(
        "INSERT INTO skill_downloads (skill_id, version_id, user_id, day, count) \
         VALUES ('pkg_2', 'ver_o', 'usr_1', '2026-02-02', 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM skill_versions WHERE id = 'ver_o'")
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skill_downloads")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
