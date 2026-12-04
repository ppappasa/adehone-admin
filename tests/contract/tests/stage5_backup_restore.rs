//! Stage 5 rehearsal (docs/architecture.md §9): back up a running installation, restore it onto
//! fresh storage with only the separately kept master key, and prove sign-in and decryption work.

use std::fs;
use std::path::{Path, PathBuf};

use adehone_api::backup::{create_backup, restore_backup, verify_backup};
use adehone_api::dto::*;
use adehone_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, collect_blob_files, setup_admin_and_users,
};
use adehone_contract_tests::TestServer;
use adehone_crypto::{
    decrypt_content, hpke_context, open_key_for_device, skill_aad, HpkeSealedKey,
};
use adehone_domain::Clock;
use adehone_skill_package::sha256_hex;
use adehone_storage::LocalFsBlobStore;
use http::StatusCode;
use serde_json::json;
use tempfile::TempDir;

fn all_files(dir: &Path) -> Vec<PathBuf> {
    collect_blob_files(dir)
}

/// TEST-BAK-001: a backup of a live installation restores onto fresh storage; the restored
/// server signs admins in, accepts the existing device session, and decrypts the stored skill
/// with only the separately kept key file. The backup itself never holds the key.
#[tokio::test]
async fn test_bak_001_backup_and_restore_rehearsal() {
    let server = TestServer::spawn().await;
    let (admin, alice, alice_sk, _bob, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);

    let res: SkillUploadReserveResponse = alice_client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "corp.rehearsal".into(),
            },
        )
        .await
        .json();
    let archive = build_valid_bundle_archive(
        &res.skill_id,
        &res.version_id,
        "corp.rehearsal",
        "echo restored\n",
    );
    alice_client
        .put_bytes(
            &format!("/v1/adehone/skills/uploads/{}/content", res.upload_id),
            archive.clone(),
        )
        .await;
    let finalized = alice_client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: None,
            },
        )
        .await;
    assert_eq!(finalized.status, StatusCode::OK);
    approve_version(&admin, &res.skill_id, &res.version_id).await;

    // Ciphertext nothing refers to is not worth keeping in a backup.
    let orphan = LocalFsBlobStore::new(server.blob_dir.clone())
        .await
        .unwrap()
        .put_ciphertext(b"orphaned ciphertext")
        .await
        .unwrap();

    let backup_root = TempDir::new().unwrap();
    let backup_dir = backup_root.path().join("backup-1");
    let report = create_backup(
        &server.db,
        &server.blob_dir,
        &backup_dir,
        server.clock.now_unix(),
    )
    .await
    .expect("backup of a live installation");
    assert_eq!(report.manifest.blobs.len(), 1);
    assert!(!report.manifest.blobs.contains(&orphan));
    assert_eq!(report.manifest.server_id, server.server_id);

    // The backup carries neither the master key nor any plaintext.
    let key_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&server.key_file).unwrap()).unwrap();
    let secret = key_json["keys"][key_json["activeKid"].as_str().unwrap()]
        .as_str()
        .unwrap()
        .to_owned();
    for file in all_files(&backup_dir) {
        let bytes = fs::read(&file).unwrap();
        let hay = String::from_utf8_lossy(&bytes);
        assert!(!hay.contains(&secret), "key leaked into {}", file.display());
        assert!(
            !bytes
                .windows(archive.len())
                .any(|w| w == archive.as_slice()),
            "plaintext archive found in {}",
            file.display()
        );
    }
    assert!(!backup_dir.join("master.key").exists());

    verify_backup(&backup_dir).expect("fresh backup verifies");

    // Failure paths leave nothing behind.
    let scratch = TempDir::new().unwrap();
    let (db2, blobs2) = (
        scratch.path().join("r.sqlite"),
        scratch.path().join("blobs"),
    );
    let missing_key = restore_backup(&backup_dir, &db2, &blobs2, &scratch.path().join("none.key"))
        .await
        .unwrap_err();
    assert!(missing_key.to_string().contains("master key file"));
    assert!(!db2.exists() && !blobs2.exists());

    let other = TestServer::spawn().await; // an installation with a different master key
    let wrong_key = restore_backup(&backup_dir, &db2, &blobs2, &other.key_file)
        .await
        .unwrap_err();
    assert!(
        format!("{wrong_key:#}").contains("does not open"),
        "{wrong_key:#}"
    );
    assert!(!db2.exists() && !blobs2.exists(), "rollback left files");

    fs::create_dir_all(&blobs2).unwrap();
    fs::write(blobs2.join("keep.txt"), b"existing").unwrap();
    let busy = restore_backup(&backup_dir, &db2, &blobs2, &server.key_file)
        .await
        .unwrap_err();
    assert!(busy.to_string().contains("non-empty"));
    assert_eq!(fs::read(blobs2.join("keep.txt")).unwrap(), b"existing");
    assert!(!db2.exists());

    // The real rehearsal: fresh storage, key file from its separate backup.
    let restored = TestServer::spawn_restored(&backup_dir, &server.key_file).await;
    assert_eq!(restored.server_id, server.server_id);
    assert_eq!(restored.lease_verifying_key, server.lease_verifying_key);
    assert_eq!(
        restored.client().get("/readyz").await.status,
        StatusCode::OK
    );

    let admin = restored
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: "CorpRootKey!2026".into(),
            },
        )
        .await;
    assert_eq!(admin.status, StatusCode::OK);

    let alice_client = restored.client().with_bearer(&alice.session.access_token);
    let base = format!(
        "/v1/adehone/skills/{}/versions/{}",
        res.skill_id, res.version_id
    );
    let ciphertext = alice_client.get(&format!("{base}/content")).await;
    assert_eq!(ciphertext.status, StatusCode::OK);
    let key = alice_client
        .post_json(&format!("{base}/key"), &json!({}))
        .await;
    assert_eq!(key.status, StatusCode::OK);
    let key: HpkeKeyDeliveryResponse = key.json();
    let content_key = open_key_for_device(
        &alice_sk,
        &hpke_context(
            &restored.server_id,
            &alice.device_id,
            &res.skill_id,
            &res.version_id,
        ),
        &HpkeSealedKey {
            encapped_key_b64: key.encapped_key_b64,
            ciphertext_b64: key.ciphertext_b64,
        },
    )
    .expect("open content key on the restored server");
    let plaintext = decrypt_content(
        &content_key,
        &skill_aad(&res.skill_id, &res.version_id),
        &ciphertext.body,
    )
    .expect("restored ciphertext decrypts");
    assert_eq!(plaintext.as_slice(), archive.as_slice());
}

/// TEST-BAK-002: damaged or tampered backups are rejected before anything is restored, and a
/// target that already holds data is never overwritten.
#[tokio::test]
async fn test_bak_002_corrupt_backup_is_rejected() {
    let server = TestServer::spawn().await;
    let (_admin, alice, _sk, _bob, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let res: SkillUploadReserveResponse = alice_client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "corp.tamper".into(),
            },
        )
        .await
        .json();
    let archive =
        build_valid_bundle_archive(&res.skill_id, &res.version_id, "corp.tamper", "echo x\n");
    alice_client
        .put_bytes(
            &format!("/v1/adehone/skills/uploads/{}/content", res.upload_id),
            archive.clone(),
        )
        .await;
    alice_client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: None,
            },
        )
        .await;

    // A backup cannot overwrite an earlier one.
    let root = TempDir::new().unwrap();
    let dir = root.path().join("b");
    create_backup(&server.db, &server.blob_dir, &dir, 1_796_000_000)
        .await
        .unwrap();
    let again = create_backup(&server.db, &server.blob_dir, &dir, 1_796_000_001)
        .await
        .unwrap_err();
    assert!(again.to_string().contains("empty or missing"));
    // ...and must not be written into the ciphertext directory.
    let inside = create_backup(
        &server.db,
        &server.blob_dir,
        &server.blob_dir.join("nested"),
        1_796_000_002,
    )
    .await
    .unwrap_err();
    assert!(inside.to_string().contains("inside the blob directory"));

    let blob = all_files(&dir.join("blobs")).pop().unwrap();
    let original = fs::read(&blob).unwrap();
    let mut tampered = original.clone();
    tampered[0] ^= 0xff;
    fs::write(&blob, &tampered).unwrap();
    assert!(verify_backup(&dir).is_err());
    fs::write(&blob, &original).unwrap();
    verify_backup(&dir).unwrap();

    fs::remove_file(&blob).unwrap();
    assert!(verify_backup(&dir).is_err(), "a missing ciphertext file");
    fs::write(&blob, &original).unwrap();

    let db_file = dir.join("adehone-admin.sqlite");
    let mut db_bytes = fs::read(&db_file).unwrap();
    let last = db_bytes.len() - 1;
    db_bytes[last] ^= 0x01;
    fs::write(&db_file, db_bytes).unwrap();
    assert!(verify_backup(&dir).is_err(), "a modified database snapshot");

    // Ciphertext that is damaged in the live store must stop the backup, not be carried along.
    let live_blob = all_files(&server.blob_dir).pop().unwrap();
    fs::write(&live_blob, b"bit rot").unwrap();
    let rotten = create_backup(
        &server.db,
        &server.blob_dir,
        &root.path().join("c"),
        1_796_000_003,
    )
    .await
    .unwrap_err();
    assert!(rotten.to_string().contains("corrupt"), "{rotten:#}");
}
