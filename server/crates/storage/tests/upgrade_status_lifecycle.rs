//! Upgrading an existing database to the active / inactive / discarded states (migration 0029,
//! issue #88, ADR-0047).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// TEST-MIG-019: inactive accounts are recorded as made inactive by an administrator, active
/// accounts start their inactivity period at the upgrade, groups start enabled, and the skill
/// history keeps its rows and accepts the two new steps.
#[tokio::test]
async fn test_mig_019_upgrade_adds_lifecycle_states_and_preserves_history() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0029" {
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
         VALUES ('usr_2', 'bob', 'Bob', 'REVOKED', '2026-12-01T00:00:00Z')",
        "INSERT INTO users (id, login_id, name, status, created_at) \
         VALUES ('usr_3', 'carol', 'Carol', 'PENDING', '2026-12-01T00:00:00Z')",
        "INSERT INTO groups (id, name, leader_id, created_by, created_at, updated_at) \
         VALUES ('grp_1', 'Frontend', 'usr_1', 'usr_1', 't', 't')",
        "INSERT INTO skills (id, owner_id, name, created_at) \
         VALUES ('pkg_1', 'usr_1', 'demo-skill', '2026-12-01T00:00:00Z')",
        "INSERT INTO skill_review_history (id, skill_id, action, actor_id, created_at, group_id, group_name) \
         VALUES ('srh_1', 'pkg_1', 'APPROVED', 'usr_1', '2026-12-01T00:00:00Z', 'grp_1', 'Frontend')",
    ] {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade database to migration 0029");

    let users: Vec<(String, Option<String>, bool)> = sqlx::query_as(
        "SELECT id, revoked_reason, last_active_at IS NOT NULL FROM users ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        users,
        [
            ("usr_1".to_owned(), None, true),
            ("usr_2".to_owned(), Some("ADMIN".to_owned()), false),
            ("usr_3".to_owned(), None, false),
        ]
    );
    let (disabled_at,): (Option<String>,) =
        sqlx::query_as("SELECT disabled_at FROM groups WHERE id = 'grp_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(disabled_at, None);

    let history: (String, String, String) = sqlx::query_as(
        "SELECT action, group_id, group_name FROM skill_review_history WHERE id = 'srh_1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        ("APPROVED".into(), "grp_1".into(), "Frontend".into())
    );
    for (id, action) in [("srh_2", "DISABLED"), ("srh_3", "ENABLED")] {
        sqlx::query(
            "INSERT INTO skill_review_history (id, skill_id, action, actor_id, created_at) \
             VALUES (?, 'pkg_1', ?, 'usr_1', 't')",
        )
        .bind(id)
        .bind(action)
        .execute(&pool)
        .await
        .unwrap();
    }

    let insert = "INSERT INTO user_reactivation_requests (id, user_id, reason, created_at) \
                  VALUES (?, 'usr_2', 'back', 't')";
    sqlx::query(insert)
        .bind("urr_1")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sqlx::query(insert)
            .bind("urr_2")
            .execute(&pool)
            .await
            .is_err(),
        "one pending request per account"
    );
}
