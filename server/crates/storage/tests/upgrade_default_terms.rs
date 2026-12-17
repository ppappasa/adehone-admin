//! Replacing the built-in terms with the default terms (migration 0030, ADR-0048).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

const BUILT_IN_TEXT: &str = "사내 개발 도구 사용 및 보안 정책 준수에 동의합니다.";

/// `(version, seq, retired)` of one terms row.
type Row = (String, Option<i64>, bool);

/// Builds a database before migration 0030, runs `setup` on it, upgrades it, and returns every terms
/// row by `seq` together with the text in force.
async fn upgrade(setup: &[&str]) -> (Vec<Row>, String) {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0030" {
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
    for sql in setup {
        sqlx::query(sql).execute(&old).await.unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with terms");
    let rows = sqlx::query_as(
        "SELECT version, seq, retired_at IS NOT NULL FROM terms_versions ORDER BY seq",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let (text,): (String,) = sqlx::query_as(
        "SELECT text FROM terms_versions WHERE published_at IS NOT NULL AND retired_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    (rows, text)
}

fn row(version: &str, seq: Option<i64>, retired: bool) -> Row {
    (version.to_owned(), seq, retired)
}

/// TEST-MIG-020: the built-in terms give way to the default terms, and only they do.
#[tokio::test]
async fn test_mig_020_upgrade_replaces_only_untouched_built_in_terms() {
    // Nobody agreed: the default terms are the only version.
    let (rows, text) = upgrade(&[]).await;
    assert_eq!(rows, [row("2026-12-17-v1", Some(1), false)]);
    assert!(text.starts_with("Synapse Lab 이용 안내"));
    assert!(text.contains("복제, 재배포"));
    assert!(text.chars().count() <= 10_000);

    // Someone agreed: the built-in terms stay in the history.
    let (rows, _) = upgrade(&[
        "INSERT INTO users (id, login_id, status, created_at) \
         VALUES ('usr_a', 'a', 'ACTIVE', '2026-12-01T00:00:00Z')",
        "INSERT INTO user_consents (id, user_id, terms_version, agreed_at) \
         VALUES ('cns_a', 'usr_a', '2026-12-v1', '2026-12-01T00:00:00Z')",
    ])
    .await;
    assert_eq!(
        rows,
        [
            row("2026-12-v1", Some(1), true),
            row("2026-12-17-v1", Some(2), false)
        ]
    );

    // Terms an administrator changed stay in force, even under the built-in name.
    let (rows, text) =
        upgrade(&["UPDATE terms_versions SET text = 'Our own terms' WHERE seq = 1"]).await;
    assert_eq!(rows, [row("2026-12-v1", Some(1), false)]);
    assert_eq!(text, "Our own terms");

    // The name is already taken (ignoring case): nothing changes and the server still starts.
    let (rows, text) = upgrade(&[
        "INSERT INTO terms_versions (id, version, text, created_at, updated_at) \
         VALUES ('terms_x', '2026-12-17-V1', 'Draft', '2026-12-01T00:00:00Z', \
         '2026-12-01T00:00:00Z')",
    ])
    .await;
    assert_eq!(
        rows,
        [
            row("2026-12-17-V1", None, false),
            row("2026-12-v1", Some(1), false)
        ]
    );
    assert_eq!(text, BUILT_IN_TEXT);
}
