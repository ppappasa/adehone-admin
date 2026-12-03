use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users,
};
use adehone_contract_tests::{TestClient, TestServer};
use adehone_crypto::{
    decrypt_content, hpke_context, open_key_for_device, skill_aad, verify_lease, HpkeSealedKey,
    SignedLease,
};
use adehone_skill_package::sha256_hex;
use http::StatusCode;
use serde_json::json;

async fn admin_login(server: &TestServer) -> TestClient {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: "CorpRootKey!2026".into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    let cookie = resp.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

fn lease_of(dto: &SignedLeaseDto) -> SignedLease {
    SignedLease {
        payload_b64: dto.payload_b64.clone(),
        signature_b64: dto.signature_b64.clone(),
    }
}

/// TEST-KEY-001: after a restart over the same files, stored skills still decrypt, leases still
/// verify with the shipped public key, and deleted login IDs stay reserved.
#[tokio::test]
async fn test_key_001_restart_preserves_encrypted_data_identity_and_reservations() {
    let mut server = TestServer::spawn().await;
    let (admin, alice, alice_sk, _bob, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);

    let res: SkillUploadReserveResponse = alice_client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "corp.durable".into(),
            },
        )
        .await
        .json();
    let archive =
        build_valid_bundle_archive(&res.skill_id, &res.version_id, "corp.durable", "echo ok\n");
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

    let users: AdminUserListResponse = admin.get("/admin/api/users?q=bob.dev").await.json();
    let deleted = admin
        .delete_json(
            &format!("/admin/api/users/{}", users.items[0].id),
            &AdminUserDeleteRequest {
                version: users.items[0].version,
                reason: "Left company".into(),
                asset_disposition: AssetDisposition::Dispose,
                transfer_to_user_id: None,
            },
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let server_id = server.server_id.clone();
    let shipped_public_key = server.lease_verifying_key;
    verify_lease(&shipped_public_key, &lease_of(&alice.lease)).expect("lease before restart");
    let ready: ReadyzResponse = server.client().get("/readyz").await.json();

    server.restart().await;

    assert_eq!(server.server_id, server_id);
    assert_eq!(server.lease_verifying_key, shipped_public_key);
    let ready_after = server.client().get("/readyz").await;
    assert_eq!(ready_after.status, StatusCode::OK);
    assert_eq!(
        ready_after.json::<ReadyzResponse>().master_key_kid,
        ready.master_key_kid
    );

    // The content key issued after the restart opens the ciphertext written before it.
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let base = format!(
        "/v1/adehone/skills/{}/versions/{}",
        res.skill_id, res.version_id
    );
    let ciphertext = alice_client.get(&format!("{base}/content")).await.body;
    let key = alice_client
        .post_json(&format!("{base}/key"), &json!({}))
        .await;
    assert_eq!(key.status, StatusCode::OK);
    let key: HpkeKeyDeliveryResponse = key.json();
    let content_key = open_key_for_device(
        &alice_sk,
        &hpke_context(&server_id, &alice.device_id, &res.skill_id, &res.version_id),
        &HpkeSealedKey {
            encapped_key_b64: key.encapped_key_b64,
            ciphertext_b64: key.ciphertext_b64,
        },
    )
    .expect("open content key");
    let plaintext = decrypt_content(
        &content_key,
        &skill_aad(&res.skill_id, &res.version_id),
        &ciphertext,
    )
    .expect("decrypt after restart");
    assert_eq!(plaintext.as_slice(), archive.as_slice());

    let admin = admin_login(&server).await;
    let view = admin
        .get(&format!(
            "/admin/api/skills/{}/versions/{}/files?skill=corp-review&path=SKILL.md",
            res.skill_id, res.version_id
        ))
        .await;
    assert_eq!(view.status, StatusCode::OK);

    let status = alice_client
        .post_json(
            "/v1/adehone/session/status",
            &SessionStatusRequest {
                app_version: "1.0.0".into(),
            },
        )
        .await;
    assert_eq!(status.status, StatusCode::OK);
    let status: SessionStatusResponse = status.json();
    let lease = verify_lease(&shipped_public_key, &lease_of(&status.lease))
        .expect("lease after restart verifies with the shipped key");
    assert_eq!(lease.server_id, server_id);

    let form: SignupFormResponse = server.client().get("/v1/adehone/signup-form").await.json();
    let reuse = server
        .client()
        .post_json(
            "/v1/adehone/signups",
            &SignupRequest {
                login_id: "bob.dev".into(),
                password: "AnotherStrongPass!26".into(),
                name: "Someone Else".into(),
                department_id: form.departments[0].id.clone(),
                purpose: "Trying to reuse a deleted login id".into(),
                extra: None,
                terms_version: form.terms_version,
            },
        )
        .await;
    assert_eq!(reuse.status, StatusCode::CONFLICT);
    assert_eq!(reuse.json::<ErrorBody>().code, "login_id_unavailable");
}

/// TEST-KEY-002 (readiness): `/readyz` reports a master key that no longer matches the database.
#[tokio::test]
async fn test_key_002_readyz_fails_when_master_key_check_fails() {
    let server = TestServer::spawn().await;
    assert_eq!(server.client().get("/readyz").await.status, StatusCode::OK);
    sqlx::query("UPDATE master_keys SET check_json = '{}'")
        .execute(&server.db)
        .await
        .unwrap();
    let resp = server.client().get("/readyz").await;
    assert_eq!(resp.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(resp.json::<ErrorBody>().code, "service_unavailable");
}
