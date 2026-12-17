//! Upgrading a database that holds its terms in the server settings to terms by version
//! (migration 0025, ADR-0029).

use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use synapse_lab_storage::init_sqlite_pool;
use tempfile::TempDir;

type Row = (
    String,
    String,
    Option<i64>,
    i64,
    Option<String>,
    Option<String>,
);

/// Builds a database at migration 0024, stores `settings` as the saved server settings when given
/// (updated at `2026-12-01T00:00:00Z`), upgrades it, and returns
/// `(version, text, seq, revision, published_at, retired_at)` of every terms row.
async fn upgrade(settings: Option<&str>) -> Vec<Row> {
    let dir = TempDir::new().unwrap();
    let scratch = TempDir::new().unwrap();
    let db = dir.path().join("db.sqlite");

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0025" {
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
    if let Some(settings) = settings {
        sqlx::query(
            "INSERT INTO policies (key, value_json, version, updated_at) \
             VALUES ('server_settings', ?, 2, '2026-12-01T00:00:00Z')",
        )
        .bind(settings)
        .execute(&old)
        .await
        .unwrap();
    }
    old.close().await;

    let pool = init_sqlite_pool(&format!("sqlite://{}", db.display()))
        .await
        .expect("upgrade a database with saved terms");
    sqlx::query_as(
        "SELECT version, text, seq, revision, published_at, retired_at FROM terms_versions \
         ORDER BY seq",
    )
    .fetch_all(&pool)
    .await
    .unwrap()
}

/// TEST-MIG-017: the terms of the saved settings, or the built-in terms without saved settings,
/// become version 1, in force, and nothing else is created.
#[tokio::test]
async fn test_mig_017_upgrade_turns_the_settings_terms_into_version_one() {
    let saved = r#"{"version":2,"signupEnabled":true,"maxPendingSignups":500,"termsVersion":"2027-01-v2","termsText":"Saved terms\nSecond line","autoDeleteEnabled":true,"retentionDays":180}"#;
    assert_eq!(
        upgrade(Some(saved)).await,
        [(
            "2027-01-v2".to_owned(),
            "Saved terms\nSecond line".to_owned(),
            Some(1),
            1,
            Some("2026-12-01T00:00:00Z".to_owned()),
            None,
        )]
    );

    // Without saved settings version 1 is the built-in terms, which migration 0030 then replaces
    // with the default terms (TEST-MIG-020).
    let fresh = upgrade(None).await;
    assert_eq!(fresh.len(), 1);
    let (version, _, seq, revision, published_at, retired_at) = &fresh[0];
    assert_eq!(
        (version.as_str(), *seq, *revision),
        ("2026-12-17-v1", Some(1), 1)
    );
    assert!(published_at.is_some() && retired_at.is_none());
}
