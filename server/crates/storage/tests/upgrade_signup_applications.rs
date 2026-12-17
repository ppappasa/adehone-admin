//! Upgrading a database whose accounts already went through signup to the recorded signup
//! submissions (migration 0012, ADR-0016).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

/// `(history_id, user_id, name, department, purpose, created_at)` of one submission.
type Submission = (String, String, String, Option<String>, String, String);

async fn user(
    pool: &sqlx::SqlitePool,
    id: &str,
    status: &str,
    identity: Option<(&str, Option<&str>, &str)>,
) {
    let (name, department, purpose) =
        identity.map_or((None, None, None), |(n, d, p)| (Some(n), d, Some(p)));
    sqlx::query(
        "INSERT INTO users (id, login_id, name, department, purpose, status, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, 't')",
    )
    .bind(id)
    .bind(format!("login_{id}"))
    .bind(name)
    .bind(department)
    .bind(purpose)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

async fn step(pool: &sqlx::SqlitePool, id: &str, user_id: &str, from: Option<&str>, to: &str) {
    sqlx::query(
        "INSERT INTO user_status_history (id, user_id, from_status, to_status, created_at) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(user_id)
    .bind(from)
    .bind(to)
    .bind(format!("2026-12-0{}T00:00:00Z", &id[id.len() - 1..]))
    .execute(pool)
    .await
    .unwrap();
}

/// TEST-MIG-006: each account that still holds its personal data gets its current values as the
/// submission of its latest request step; earlier steps, deleted accounts and accounts without
/// any request step get none.
#[tokio::test]
async fn test_mig_006_upgrade_keeps_latest_signup_submission() {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    // The schema as released before submissions were recorded: migrations 0001 to 0011.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0012" {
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

    // Rejected, then resubmitted and approved: only the resubmission is still known.
    user(
        &old,
        "usr_a",
        "ACTIVE",
        Some(("Alice", Some("Engineering"), "Second purpose")),
    )
    .await;
    step(&old, "ush_a1", "usr_a", None, "PENDING").await;
    step(&old, "ush_a2", "usr_a", Some("PENDING"), "REJECTED").await;
    step(&old, "ush_a3", "usr_a", Some("REJECTED"), "PENDING").await;
    step(&old, "ush_a4", "usr_a", Some("PENDING"), "ACTIVE").await;
    // Still waiting, without a department.
    user(
        &old,
        "usr_b",
        "PENDING",
        Some(("Bob", None, "First purpose")),
    )
    .await;
    step(&old, "ush_b1", "usr_b", None, "PENDING").await;
    // Deleted: the personal data is gone and must not come back.
    user(&old, "usr_c", "DELETED", None).await;
    step(&old, "ush_c1", "usr_c", None, "PENDING").await;
    step(&old, "ush_c2", "usr_c", Some("PENDING"), "DELETED").await;
    // A bootstrap administrator never went through signup.
    user(&old, "usr_d", "ACTIVE", Some(("Dana", None, "Bootstrap"))).await;
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with signups");
    let rows: Vec<Submission> = sqlx::query_as(
        "SELECT history_id, user_id, name, department, purpose, created_at \
         FROM signup_applications ORDER BY user_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "ush_a3".to_owned(),
                "usr_a".to_owned(),
                "Alice".to_owned(),
                Some("Engineering".to_owned()),
                "Second purpose".to_owned(),
                "2026-12-03T00:00:00Z".to_owned(),
            ),
            (
                "ush_b1".to_owned(),
                "usr_b".to_owned(),
                "Bob".to_owned(),
                None,
                "First purpose".to_owned(),
                "2026-12-01T00:00:00Z".to_owned(),
            ),
        ]
    );
}
