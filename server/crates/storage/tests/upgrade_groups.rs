//! Upgrading an existing database to the group management and per-group skill scope schema
//! (migration 0028, docs/group-management-design.md).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-018: existing users, signup applications, uploads and skill versions keep their
/// data with safe defaults (`requested_group_id = NULL`, `target_scope = 'org'`); group name
/// uniqueness (case-insensitive for active rows), single pending create/delete request slots,
/// and per-group version review constraints are enforced.
#[tokio::test]
async fn test_mig_018_upgrade_adds_groups_and_preserves_existing_records() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0028" {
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
        "INSERT INTO users (id, login_id, name, status, created_at) \
         VALUES ('usr_1', 'alice', 'Alice', 'ACTIVE', '2026-12-01T00:00:00Z')",
        "INSERT INTO users (id, login_id, name, status, created_at) \
         VALUES ('usr_2', 'bob', 'Bob', 'PENDING', '2026-12-01T00:00:00Z')",
        "INSERT INTO user_status_history (id, user_id, to_status, created_at) \
         VALUES ('ush_1', 'usr_2', 'PENDING', '2026-12-01T00:00:00Z')",
        "INSERT INTO signup_applications (history_id, user_id, name, purpose, created_at) \
         VALUES ('ush_1', 'usr_2', 'Bob', 'dev', '2026-12-01T00:00:00Z')",
        "INSERT INTO skills (id, owner_id, name, created_at) \
         VALUES ('pkg_1', 'usr_1', 'demo-skill', '2026-12-01T00:00:00Z')",
        "INSERT INTO skill_versions (id, skill_id, bundle_digest, archive_sha256, blob_sha256, \
         compressed_bytes, manifest_json, wrapped_key_json, status, created_at) \
         VALUES ('ver_1', 'pkg_1', 'd', 'a', 'b', 1, '{}', '{}', 'ACTIVE', '2026-12-01T00:00:00Z')",
        "INSERT INTO skill_uploads (id, user_id, skill_id, version_id, name, status, expires_at, created_at) \
         VALUES ('upl_1', 'usr_1', 'pkg_1', 'ver_1', 'demo-skill', 'FINALIZED', '2026-12-02T00:00:00Z', '2026-12-01T00:00:00Z')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade database to migration 0028");

    // Existing rows receive safe defaults.
    let (req_group,): (Option<String>,) =
        sqlx::query_as("SELECT requested_group_id FROM users WHERE id = 'usr_2'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(req_group, None);

    let (app_gid, app_gname): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT requested_group_id, requested_group_name FROM signup_applications WHERE history_id = 'ush_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((app_gid, app_gname), (None, None));

    let (ver_scope,): (String,) =
        sqlx::query_as("SELECT target_scope FROM skill_versions WHERE id = 'ver_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ver_scope, "org");

    let (upl_scope, upl_groups): (String, Option<String>) = sqlx::query_as(
        "SELECT target_scope, target_group_ids_json FROM skill_uploads WHERE id = 'upl_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((upl_scope.as_str(), upl_groups), ("org", None));

    // Active group names are case-insensitively unique, and soft-deleting frees the name.
    sqlx::query(
        "INSERT INTO groups (id, name, leader_id, created_by, created_at, updated_at) \
         VALUES ('grp_1', 'Frontend', NULL, 'usr_1', 't', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        sqlx::query(
            "INSERT INTO groups (id, name, leader_id, created_by, created_at, updated_at) \
             VALUES ('grp_2', 'frontend', NULL, 'usr_1', 't', 't')",
        )
        .execute(&pool)
        .await
        .is_err(),
        "duplicate active group name (case-insensitive) must fail"
    );
    sqlx::query("UPDATE groups SET deleted_at = 't2' WHERE id = 'grp_1'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO groups (id, name, leader_id, created_by, created_at, updated_at) \
         VALUES ('grp_2', 'frontend', 'usr_1', 'usr_1', 't2', 't2')",
    )
    .execute(&pool)
    .await
    .expect("soft-deleted group frees its name");

    // Only one pending CREATE request per name (case-insensitive) and one pending DELETE per group.
    sqlx::query(
        "INSERT INTO group_requests (id, kind, requested_name, request_leader, reason, requester_id, created_at) \
         VALUES ('greq_1', 'CREATE', 'Security', 1, 'need group', 'usr_1', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        sqlx::query(
            "INSERT INTO group_requests (id, kind, requested_name, request_leader, reason, requester_id, created_at) \
             VALUES ('greq_2', 'CREATE', 'security', 0, 'dup', 'usr_1', 't')",
        )
        .execute(&pool)
        .await
        .is_err()
    );
    sqlx::query(
        "INSERT INTO group_requests (id, kind, group_id, requested_name, reason, requester_id, created_at) \
         VALUES ('greq_3', 'DELETE', 'grp_2', 'frontend', 'retire', 'usr_1', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        sqlx::query(
            "INSERT INTO group_requests (id, kind, group_id, requested_name, reason, requester_id, created_at) \
             VALUES ('greq_4', 'DELETE', 'grp_2', 'frontend', 'dup', 'usr_1', 't')",
        )
        .execute(&pool)
        .await
        .is_err()
    );

    // Per-group skill scopes and per-group version reviews accept valid statuses and reject invalid ones.
    sqlx::query(
        "INSERT INTO skill_group_scopes (skill_id, group_id, granted_by, granted_at) \
         VALUES ('pkg_1', 'grp_2', 'usr_1', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO skill_version_group_reviews (version_id, group_id, status, created_at) \
         VALUES ('ver_1', 'grp_2', 'PENDING', 't')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE skill_version_group_reviews SET status = 'WITHDRAWN' WHERE version_id = 'ver_1' AND group_id = 'grp_2'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        sqlx::query(
            "UPDATE skill_version_group_reviews SET status = 'INVALID' WHERE version_id = 'ver_1' AND group_id = 'grp_2'",
        )
        .execute(&pool)
        .await
        .is_err()
    );
}
