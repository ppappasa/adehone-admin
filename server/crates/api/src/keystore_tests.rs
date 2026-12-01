//! TEST-KEY-002: key creation happens once and loading fails closed.

use std::fs;
use std::path::PathBuf;

use adehone_storage::init_sqlite_pool;
use sqlx::SqlitePool;
use tempfile::TempDir;

use super::*;

struct Install {
    dir: TempDir,
    db: SqlitePool,
    key_file: PathBuf,
    blob_dir: PathBuf,
}

impl Install {
    async fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let db = open_db(&dir, "a.sqlite").await;
        let blob_dir = dir.path().join("blobs");
        fs::create_dir_all(&blob_dir).unwrap();
        let key_file = dir.path().join("master.key");
        Self {
            dir,
            db,
            key_file,
            blob_dir,
        }
    }

    async fn init(&self) -> Result<InitReport, KeyStoreError> {
        initialize(&self.db, &self.key_file, &self.blob_dir, 1_796_000_000).await
    }

    async fn load_error(&self) -> Option<KeyStoreError> {
        load(&self.db, &self.key_file, &self.blob_dir).await.err()
    }
}

async fn open_db(dir: &TempDir, name: &str) -> SqlitePool {
    init_sqlite_pool(&format!("sqlite://{}", dir.path().join(name).display()))
        .await
        .unwrap()
}

#[tokio::test]
async fn initializes_once_and_reloads_identical_secrets() {
    let install = Install::new().await;
    assert!(matches!(
        install.load_error().await,
        Some(KeyStoreError::NotInitialized)
    ));
    assert!(!install.key_file.exists(), "loading must never create keys");

    let report = install.init().await.unwrap();
    assert!(report.created_key_file);
    let file_before = fs::read(&install.key_file).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&install.key_file)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    let first = load(&install.db, &install.key_file, &install.blob_dir)
        .await
        .ok()
        .unwrap();
    let second = load(&install.db, &install.key_file, &install.blob_dir)
        .await
        .ok()
        .unwrap();
    assert_eq!(first.server_id, report.lease.server_id);
    assert_eq!(first.server_id, second.server_id);
    assert_eq!(first.lease_kid, second.lease_kid);
    assert_eq!(
        first.lease_signing_key.to_bytes(),
        second.lease_signing_key.to_bytes()
    );
    assert_eq!(*first.login_hmac_secret, *second.login_hmac_secret);
    assert_eq!(lease_public_key(&install.db).await.unwrap(), report.lease);

    assert!(matches!(
        install.init().await,
        Err(KeyStoreError::AlreadyInitialized)
    ));
    assert_eq!(fs::read(&install.key_file).unwrap(), file_before);

    // The database holds only wrapped secrets.
    let (stored,): (String,) = sqlx::query_as("SELECT encrypted_private_key_json FROM lease_keys")
        .fetch_one(&install.db)
        .await
        .unwrap();
    assert!(!stored.contains(&B64.encode(first.lease_signing_key.to_bytes())));
}

#[tokio::test]
async fn reuses_an_existing_key_file_and_separates_installations() {
    let install = Install::new().await;
    let first = install.init().await.unwrap();
    let file_before = fs::read(&install.key_file).unwrap();

    let other_db = open_db(&install.dir, "b.sqlite").await;
    let second = initialize(&other_db, &install.key_file, &install.blob_dir, 0)
        .await
        .unwrap();
    assert!(!second.created_key_file);
    assert_eq!(fs::read(&install.key_file).unwrap(), file_before);
    assert_ne!(first.lease.server_id, second.lease.server_id);
    assert_ne!(first.lease.public_key, second.lease.public_key);
}

#[tokio::test]
async fn load_fails_closed_on_key_file_problems() {
    let install = Install::new().await;
    install.init().await.unwrap();
    let original = fs::read_to_string(&install.key_file).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&original).unwrap();
    let kid = parsed["activeKid"].as_str().unwrap().to_owned();

    // Same key ID, different key bytes.
    let other = B64.encode([7u8; 32]);
    let write = |kid: &str, key: &str| {
        let json =
            serde_json::json!({ "version": 1, "activeKid": kid, "keys": { kid: key } }).to_string();
        fs::write(&install.key_file, json).unwrap();
    };
    write(&kid, &other);
    assert!(matches!(
        install.load_error().await,
        Some(KeyStoreError::KeyMismatch(_))
    ));
    // A key ID this database has never seen.
    write("mk_unknown", &other);
    assert!(matches!(
        install.load_error().await,
        Some(KeyStoreError::KeyMismatch(_))
    ));

    // A broken file is rejected without echoing its contents.
    fs::write(
        &install.key_file,
        format!("{{\"version\": \"{other}\", \"activeKid\": 1}}"),
    )
    .unwrap();
    let error = install.load_error().await.unwrap();
    assert!(matches!(error, KeyStoreError::KeyFileInvalid(_)));
    assert!(!format!("{error} {error:?}").contains(&other));

    fs::write(&install.key_file, &original).unwrap();
    assert!(install.load_error().await.is_none());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&install.key_file, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(matches!(
            install.load_error().await,
            Some(KeyStoreError::KeyFileInsecure { mode: 0o640, .. })
        ));
        fs::set_permissions(&install.key_file, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fs::remove_file(&install.key_file).unwrap();
    assert!(matches!(
        install.load_error().await,
        Some(KeyStoreError::KeyFileMissing(_))
    ));
    assert!(!install.key_file.exists());
}

#[tokio::test]
async fn refuses_a_key_file_inside_the_blob_directory() {
    let mut install = Install::new().await;
    install.key_file = install.blob_dir.join("master.key");
    assert!(matches!(
        install.init().await,
        Err(KeyStoreError::KeyFileInBlobDir(_))
    ));
    assert!(!install.key_file.exists());
}

#[tokio::test]
async fn refuses_to_adopt_data_written_with_unsaved_keys() {
    let install = Install::new().await;
    sqlx::query("INSERT INTO reserved_login_ids (login_id_hmac, deleted_at) VALUES ('old', 'x')")
        .execute(&install.db)
        .await
        .unwrap();
    assert!(matches!(
        install.init().await,
        Err(KeyStoreError::UnrecoverableData)
    ));
    assert!(!install.key_file.exists());
}

#[tokio::test]
async fn rejects_damaged_stored_material() {
    let install = Install::new().await;
    install.init().await.unwrap();
    for statement in [
        "UPDATE server_identity SET server_id = 'srv_swapped'",
        "UPDATE lease_keys SET public_key_b64 = 'AAAA'",
    ] {
        sqlx::query(statement).execute(&install.db).await.unwrap();
        assert!(matches!(
            install.load_error().await,
            Some(KeyStoreError::CorruptKeyMaterial)
        ));
    }
}
