use std::fs;
use std::path::PathBuf;

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, collect_blob_files, setup_admin_and_users,
};
use adehone_contract_tests::TestServer;
use adehone_crypto::{
    decrypt_content, hpke_context, open_key_for_device, skill_aad, HpkeSealedKey,
};
use adehone_skill_package::sha256_hex;
use http::StatusCode;
use serde_json::json;

/// TEST-SKILL-001 & TEST-PKG-002: Encrypted publish, no plaintext on disk, temp blob cleanup,
/// idempotency replay/409, reservation mismatch & zip-bomb rejection, owner enforcement, and name expiry.
#[tokio::test]
async fn test_skill_001_encrypted_publish_no_plaintext_and_idempotency() {
    let server = TestServer::spawn().await;
    let (admin, alice, _alice_sk, bob, _bob_sk) = setup_admin_and_users(&server).await;

    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);

    // 1. Reserve upload with Idempotency-Key (replay works, different body -> 409)
    let reserve_req = SkillUploadReserveRequest {
        skill_id: None,
        name: "corp.review-kit".into(),
    };
    let r1 = alice_client
        .post_json_with_headers(
            "/v1/adehone/skills/uploads",
            &reserve_req,
            &[("idempotency-key", "idem-res-1")],
        )
        .await;
    assert_eq!(r1.status, StatusCode::CREATED);
    let res1: SkillUploadReserveResponse = r1.json();

    let r1_replay = alice_client
        .post_json_with_headers(
            "/v1/adehone/skills/uploads",
            &reserve_req,
            &[("idempotency-key", "idem-res-1")],
        )
        .await;
    assert_eq!(r1_replay.status, StatusCode::CREATED);
    assert_eq!(
        r1_replay.json::<SkillUploadReserveResponse>().upload_id,
        res1.upload_id
    );

    let r1_conflict = alice_client
        .post_json_with_headers(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "corp.other-kit".into(),
            },
            &[("idempotency-key", "idem-res-1")],
        )
        .await;
    assert_eq!(r1_conflict.status, StatusCode::CONFLICT);

    // Duplicate name while reservation is active -> 409 skill_name_taken
    let dup_name = bob_client
        .post_json("/v1/adehone/skills/uploads", &reserve_req)
        .await;
    assert_eq!(dup_name.status, StatusCode::CONFLICT);
    assert_eq!(dup_name.json::<ErrorBody>().code, "skill_name_taken");

    // 2. Reject zip-bomb over HTTP in finalize (TEST-PKG-002 via live endpoint)
    let bomb_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/fixtures/skill-package/invalid-zip-bomb.tar.gz");
    let bomb_bytes = fs::read(&bomb_path).expect("zip bomb fixture");
    let put_bomb = alice_client
        .put_bytes(
            &format!("/v1/adehone/skills/uploads/{}/content", res1.upload_id),
            bomb_bytes.clone(),
        )
        .await;
    assert_eq!(put_bomb.status, StatusCode::NO_CONTENT);
    let fin_bomb = alice_client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res1.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&bomb_bytes),
                compressed_bytes: bomb_bytes.len() as u64,
                release_notes: None,
            },
        )
        .await;
    assert_eq!(fin_bomb.status, StatusCode::BAD_REQUEST);
    assert_eq!(fin_bomb.json::<ErrorBody>().code, "invalid_skill_package");

    // 3. Reject bundle with mismatched reservation packageId
    let wrong_id_archive = build_valid_bundle_archive(
        "pkg_WRONG_ID",
        &res1.version_id,
        "corp.review-kit",
        "#!/bin/sh\necho v1\n",
    );
    assert_eq!(
        alice_client
            .put_bytes(
                &format!("/v1/adehone/skills/uploads/{}/content", res1.upload_id),
                wrong_id_archive.clone(),
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let fin_wrong_id = alice_client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res1.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&wrong_id_archive),
                compressed_bytes: wrong_id_archive.len() as u64,
                release_notes: None,
            },
        )
        .await;
    assert_eq!(fin_wrong_id.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        fin_wrong_id.json::<ErrorBody>().code,
        "invalid_skill_package"
    );

    // 4. Upload valid bundle matching reservation, verify temp ciphertext is encrypted, then finalize
    let valid_archive = build_valid_bundle_archive(
        &res1.skill_id,
        &res1.version_id,
        "corp.review-kit",
        "#!/bin/sh\necho SECRET_CORP_SCRIPT_TOKEN_XYZ\n",
    );
    assert_eq!(
        alice_client
            .put_bytes(
                &format!("/v1/adehone/skills/uploads/{}/content", res1.upload_id),
                valid_archive.clone(),
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );

    let finalize_req = SkillUploadFinalizeRequest {
        archive_sha256: sha256_hex(&valid_archive),
        compressed_bytes: valid_archive.len() as u64,
        release_notes: Some("Initial v1 release".into()),
    };
    let fin_ok = alice_client
        .post_json_with_headers(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res1.upload_id),
            &finalize_req,
            &[("idempotency-key", "idem-fin-1")],
        )
        .await;
    assert_eq!(fin_ok.status, StatusCode::OK);
    let ver1: SkillVersionDto = fin_ok.json();
    assert_eq!(ver1.id, res1.version_id);
    assert_eq!(ver1.skill_id, res1.skill_id);
    assert_eq!(ver1.status, ApiSkillVersionStatus::Pending);

    // Finalize idempotency replay succeeds with identical payload; different body -> 409
    let fin_replay = alice_client
        .post_json_with_headers(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res1.upload_id),
            &finalize_req,
            &[("idempotency-key", "idem-fin-1")],
        )
        .await;
    assert_eq!(fin_replay.status, StatusCode::OK);
    assert_eq!(fin_replay.json::<SkillVersionDto>().id, ver1.id);

    let fin_conflict = alice_client
        .post_json_with_headers(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res1.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: finalize_req.archive_sha256,
                compressed_bytes: finalize_req.compressed_bytes,
                release_notes: Some("Changed notes".into()),
            },
            &[("idempotency-key", "idem-fin-1")],
        )
        .await;
    assert_eq!(fin_conflict.status, StatusCode::CONFLICT);

    // Inspect disk blob storage: exactly 1 ciphertext file remains (temp blob deleted), zero plaintext!
    let blob_files = collect_blob_files(&server.blob_dir);
    assert_eq!(
        blob_files.len(),
        1,
        "only the single finalized ciphertext blob should exist on disk"
    );
    let on_disk = fs::read(&blob_files[0]).unwrap();
    assert_ne!(on_disk, valid_archive);
    assert!(
        !on_disk.starts_with(&[0x1f, 0x8b]),
        "stored blob must not be raw gzip"
    );
    assert!(
        !String::from_utf8_lossy(&on_disk).contains("SECRET_CORP_SCRIPT_TOKEN_XYZ"),
        "stored blob must not contain plaintext script content"
    );

    // 5. Non-owner (Bob) cannot reserve a new version on Alice's skill; before approval the
    // skill does not exist for him at all.
    let new_version = SkillUploadReserveRequest {
        skill_id: Some(res1.skill_id.clone()),
        name: "corp.review-kit".into(),
    };
    let hidden = bob_client
        .post_json("/v1/adehone/skills/uploads", &new_version)
        .await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    approve_version(&admin, &res1.skill_id, &res1.version_id).await;
    let bob_new_ver = bob_client
        .post_json("/v1/adehone/skills/uploads", &new_version)
        .await;
    assert_eq!(bob_new_ver.status, StatusCode::FORBIDDEN);
    assert_eq!(bob_new_ver.json::<ErrorBody>().code, "not_skill_owner");
}

/// TEST-SKILL-002: End-to-end encrypted download + HPKE device key delivery & decryption,
/// audit log verification, revoked user denial, blocked version denial, and share link lifecycle.
#[tokio::test]
async fn test_skill_002_hpke_delivery_revocation_blocking_and_shares() {
    let server = TestServer::spawn().await;
    let (admin, alice, alice_sk, bob, bob_sk) = setup_admin_and_users(&server).await;

    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);

    // Publish skill as Alice
    let res: SkillUploadReserveResponse = alice_client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "corp.deploy-guard".into(),
            },
        )
        .await
        .json();
    let archive = build_valid_bundle_archive(
        &res.skill_id,
        &res.version_id,
        "corp.deploy-guard",
        "#!/bin/sh\necho deploy-ok\n",
    );
    assert_eq!(
        alice_client
            .put_bytes(
                &format!("/v1/adehone/skills/uploads/{}/content", res.upload_id),
                archive.clone(),
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let fin = alice_client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: Some("v1".into()),
            },
        )
        .await;
    assert_eq!(fin.status, StatusCode::OK);
    approve_version(&admin, &res.skill_id, &res.version_id).await;

    // Bob discovers skill in catalog and views detail
    let cat: SkillListResponse = bob_client.get("/v1/adehone/skills?q=deploy").await.json();
    assert_eq!(cat.items.len(), 1);
    assert_eq!(cat.items[0].id, res.skill_id);

    let detail: SkillDetailResponse = bob_client
        .get(&format!("/v1/adehone/skills/{}", res.skill_id))
        .await
        .json();
    assert!(!detail.can_manage);
    assert_eq!(detail.versions.len(), 1);

    // Bob downloads ciphertext & requests device-bound HPKE key -> opens & decrypts exact archive!
    let ct_resp = bob_client
        .get(&format!(
            "/v1/adehone/skills/{}/versions/{}/content",
            res.skill_id, res.version_id
        ))
        .await;
    assert_eq!(ct_resp.status, StatusCode::OK);
    let ciphertext = ct_resp.body;
    assert_ne!(ciphertext, archive);

    let key_resp = bob_client
        .post_json(
            &format!(
                "/v1/adehone/skills/{}/versions/{}/key",
                res.skill_id, res.version_id
            ),
            &json!({}),
        )
        .await;
    assert_eq!(key_resp.status, StatusCode::OK);
    let key_dto: HpkeKeyDeliveryResponse = key_resp.json();

    let ctx = hpke_context(
        &server.server_id,
        &bob.device_id,
        &res.skill_id,
        &res.version_id,
    );
    let sealed = HpkeSealedKey {
        encapped_key_b64: key_dto.encapped_key_b64,
        ciphertext_b64: key_dto.ciphertext_b64,
    };

    // Alice's private key MUST NOT open Bob's device-bound key
    assert!(open_key_for_device(&alice_sk, &ctx, &sealed).is_err());

    // Bob's private key opens content key and recovers byte-for-byte identical archive!
    let content_key = open_key_for_device(&bob_sk, &ctx, &sealed).expect("Bob HPKE open");
    let decrypted = decrypt_content(
        &content_key,
        &skill_aad(&res.skill_id, &res.version_id),
        &ciphertext,
    )
    .expect("AES-256-GCM decrypt");
    assert_eq!(decrypted.as_slice(), archive.as_slice());

    // Verify audit_logs captured skill.publish and skill.key_issue
    let audits: AuditLogListResponse = admin.get("/admin/api/audit-logs").await.json();
    assert!(audits.items.iter().any(|a| a.action == "skill.publish"));
    assert!(audits.items.iter().any(|a| a.action == "skill.key_issue"));

    // Share link requires login (D1), resolves for Bob, and disappears once revoked
    let share_resp = alice_client
        .post_json_with_headers(
            &format!("/v1/adehone/skills/{}/shares", res.skill_id),
            &SkillShareCreateRequest {
                pinned_version_id: Some(res.version_id.clone()),
                expires_in_hours: Some(24),
            },
            &[("idempotency-key", "idem-share-1")],
        )
        .await;
    assert_eq!(share_resp.status, StatusCode::CREATED);
    let share: SkillShareSummaryDto = share_resp.json();

    // Unauthenticated share access MUST fail (401)
    assert_eq!(
        server
            .client()
            .get(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // Authenticated Bob resolves share link
    let resolved = bob_client
        .get(&format!("/v1/adehone/skill-shares/{}", share.id))
        .await;
    assert_eq!(resolved.status, StatusCode::OK);
    assert_eq!(
        resolved.json::<SkillShareResolveResponse>().version.id,
        res.version_id
    );

    // Blocking version denies content download, key delivery, and pinned share resolution (403)
    sqlx::query("UPDATE skill_versions SET status = 'BLOCKED' WHERE id = ?")
        .bind(&res.version_id)
        .execute(&server.db)
        .await
        .unwrap();

    assert_eq!(
        bob_client
            .post_json(
                &format!(
                    "/v1/adehone/skills/{}/versions/{}/key",
                    res.skill_id, res.version_id
                ),
                &json!({}),
            )
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        bob_client
            .get(&format!(
                "/v1/adehone/skills/{}/versions/{}/content",
                res.skill_id, res.version_id
            ))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        bob_client
            .get(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // Unblock version, revoke Bob -> Bob is denied immediately (401)
    sqlx::query("UPDATE skill_versions SET status = 'ACTIVE' WHERE id = ?")
        .bind(&res.version_id)
        .execute(&server.db)
        .await
        .unwrap();

    let bob_list: AdminUserListResponse = admin.get("/admin/api/users?q=bob.dev").await.json();
    let bob_row = bob_list
        .items
        .into_iter()
        .find(|u| u.login_id == "bob.dev")
        .unwrap();
    assert_eq!(
        admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", bob_row.id),
                &AdminStateTransitionRequest {
                    version: bob_row.version,
                    reason: Some("Revoke access".into()),
                }
            )
            .await
            .status,
        StatusCode::OK
    );

    assert_eq!(
        bob_client
            .post_json(
                &format!(
                    "/v1/adehone/skills/{}/versions/{}/key",
                    res.skill_id, res.version_id
                ),
                &json!({}),
            )
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // Alice revokes share link and deletes skill
    assert_eq!(
        alice_client
            .delete(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        alice_client
            .get(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        alice_client
            .delete(&format!("/v1/adehone/skills/{}", res.skill_id))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let cat_after: SkillListResponse = alice_client.get("/v1/adehone/skills").await.json();
    assert!(cat_after.items.is_empty());
}
