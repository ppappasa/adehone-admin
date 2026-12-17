//! Upgrading a database whose audit log already holds skill access switches to the skill access
//! decision history (migration 0010, ADR-0014).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// `(user_id, action, reason, actor_id, created_at)` of one history step.
type HistoryStep = (String, String, Option<String>, Option<String>, String);

async fn audit(
    pool: &sqlx::SqlitePool,
    id: &str,
    at: &str,
    action: &str,
    target: &str,
    result: &str,
    metadata: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO audit_logs (id, created_at, actor_id, action, target_type, target_id, result, \
         metadata_json) VALUES (?, ?, 'usr_admin', ?, 'user', ?, ?, ?)",
    )
    .bind(id)
    .bind(at)
    .bind(action)
    .bind(target)
    .bind(result)
    .bind(metadata)
    .execute(pool)
    .await
    .unwrap();
}

/// TEST-MIG-004: successful switches recorded in the audit log become history steps with their
/// reason and actor; failed attempts, switches older than a deletion of the account's history,
/// and switches on accounts that no longer exist are left out.
#[tokio::test]
async fn test_mig_004_upgrade_recovers_skill_access_history_from_audit_log() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    // The schema as released before the history: migrations 0001 to 0009.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0010" {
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
    for (id, login) in [("usr_admin", "admin"), ("usr_1", "a"), ("usr_2", "b")] {
        sqlx::query(
            "INSERT INTO users (id, login_id, status, created_at) VALUES (?, ?, 'ACTIVE', 't')",
        )
        .bind(id)
        .bind(login)
        .execute(&old)
        .await
        .unwrap();
    }
    let revoke = "user.skill_access_revoke";
    let grant = "user.skill_access_grant";
    audit(
        &old,
        "aud_1",
        "2026-12-07T01:00:00Z",
        revoke,
        "usr_1",
        "SUCCESS",
        Some(r#"{"reason":"반출 의심"}"#),
    )
    .await;
    audit(
        &old,
        "aud_2",
        "2026-12-07T02:00:00Z",
        grant,
        "usr_1",
        "SUCCESS",
        Some(r#"{"reason":null}"#),
    )
    .await;
    audit(
        &old,
        "aud_3",
        "2026-12-07T03:00:00Z",
        revoke,
        "usr_1",
        "FAILURE",
        Some(r#"{"reason":"x"}"#),
    )
    .await;
    // usr_2's history was deleted after its first switch; only the later one comes back.
    audit(
        &old,
        "aud_4",
        "2026-12-07T01:00:00Z",
        revoke,
        "usr_2",
        "SUCCESS",
        Some(r#"{"reason":"old"}"#),
    )
    .await;
    audit(
        &old,
        "aud_5",
        "2026-12-07T02:00:00Z",
        "approval_history.delete",
        "usr_2",
        "SUCCESS",
        None,
    )
    .await;
    audit(
        &old,
        "aud_6",
        "2026-12-07T03:00:00Z",
        grant,
        "usr_2",
        "SUCCESS",
        None,
    )
    .await;
    // A switch on an account that is no longer there cannot be attached to anything.
    audit(
        &old,
        "aud_7",
        "2026-12-07T01:00:00Z",
        revoke,
        "usr_gone",
        "SUCCESS",
        None,
    )
    .await;
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with skill access audit entries");
    let rows: Vec<HistoryStep> = sqlx::query_as(
        "SELECT user_id, action, reason, actor_id, created_at FROM user_skill_access_history \
         ORDER BY user_id, created_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let admin = Some("usr_admin".to_owned());
    assert_eq!(
        rows,
        vec![
            (
                "usr_1".to_owned(),
                "SKILL_ACCESS_REVOKED".to_owned(),
                Some("반출 의심".to_owned()),
                admin.clone(),
                "2026-12-07T01:00:00Z".to_owned()
            ),
            (
                "usr_1".to_owned(),
                "SKILL_ACCESS_GRANTED".to_owned(),
                None,
                admin.clone(),
                "2026-12-07T02:00:00Z".to_owned()
            ),
            (
                "usr_2".to_owned(),
                "SKILL_ACCESS_GRANTED".to_owned(),
                None,
                admin,
                "2026-12-07T03:00:00Z".to_owned()
            ),
        ]
    );
}
