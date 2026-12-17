//! Upgrading a database whose users already agreed to terms to agreements that keep a copy of the
//! terms text (migration 0013).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

const BUILT_IN_TEXT: &str = "사내 개발 도구 사용 및 보안 정책 준수에 동의합니다.";

/// Builds a database at migration 0012 with one agreement per `(user_id, terms_version)`, stores
/// `settings` as the saved server settings when given, upgrades it, and returns
/// `(user_id, terms_text)` ordered by user.
async fn upgrade(
    consents: &[(&str, &str)],
    settings: Option<&str>,
) -> Vec<(String, Option<String>)> {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0013" {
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

    for (user_id, terms_version) in consents {
        sqlx::query(
            "INSERT INTO users (id, login_id, name, purpose, status, created_at) \
             VALUES (?, ?, 'Name', 'Purpose', 'ACTIVE', 't')",
        )
        .bind(user_id)
        .bind(format!("login_{user_id}"))
        .execute(&old)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO user_consents (id, user_id, terms_version, agreed_at) VALUES (?, ?, ?, 't')",
        )
        .bind(format!("cns_{user_id}"))
        .bind(user_id)
        .bind(terms_version)
        .execute(&old)
        .await
        .unwrap();
    }
    if let Some(settings) = settings {
        sqlx::query(
            "INSERT INTO policies (key, value_json, version, updated_at) \
             VALUES ('server_settings', ?, 2, 't')",
        )
        .bind(settings)
        .execute(&old)
        .await
        .unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with agreements");
    sqlx::query_as("SELECT user_id, terms_text FROM user_consents ORDER BY user_id")
        .fetch_all(&pool)
        .await
        .unwrap()
}

/// TEST-MIG-007: agreements to the terms version in force get its current text, from the saved
/// settings or, without them, the built-in terms; agreements to any other version keep none.
#[tokio::test]
async fn test_mig_007_upgrade_copies_current_terms_text() {
    let saved = r#"{"version":2,"signupEnabled":true,"maxPendingSignups":500,"termsVersion":"2027-01-v2","termsText":"New terms","autoDeleteEnabled":true,"retentionDays":180}"#;
    assert_eq!(
        upgrade(
            &[("usr_a", "2027-01-v2"), ("usr_b", "2026-12-v1")],
            Some(saved)
        )
        .await,
        [
            ("usr_a".to_owned(), Some("New terms".to_owned())),
            ("usr_b".to_owned(), None),
        ]
    );

    assert_eq!(
        upgrade(&[("usr_a", "2026-12-v1"), ("usr_b", "2025-01-v0")], None).await,
        [
            ("usr_a".to_owned(), Some(BUILT_IN_TEXT.to_owned())),
            ("usr_b".to_owned(), None),
        ]
    );
}
