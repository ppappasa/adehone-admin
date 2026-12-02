use std::fs;

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::{collect_blob_files, setup_admin_and_users};
use adehone_contract_tests::{TestClient, TestResponse, TestServer};
use adehone_crypto::{
    artifact_aad, decrypt_content, hpke_context, open_key_for_device, ContentKey, HpkeSealedKey,
};
use adehone_domain::{Clock, MAX_ARTIFACT_BYTES};
use http::StatusCode;
use serde_json::json;

const V1: &str = "# 주간 보고\nSECRET_ARTIFACT_MARKER_V1\n";
const V2: &str = "# 주간 보고\nSECRET_ARTIFACT_MARKER_V2\n";

fn create_request(content: &str) -> ArtifactCreateRequest {
    ArtifactCreateRequest {
        content: content.into(),
        content_type: "text/markdown".into(),
        file_name: "weekly.md".into(),
        title: Some("주간 보고".into()),
    }
}

fn update_request(expected_revision: i64, content: &str) -> ArtifactUpdateRequest {
    ArtifactUpdateRequest {
        expected_revision,
        content: content.into(),
        content_type: "text/markdown".into(),
        file_name: "weekly.md".into(),
        title: None,
    }
}

#[track_caller]
fn expect(resp: &TestResponse, status: StatusCode) {
    assert_eq!(
        resp.status,
        status,
        "body: {}",
        String::from_utf8_lossy(&resp.body)
    );
}

#[track_caller]
fn expect_error(resp: &TestResponse, status: StatusCode, code: &str) -> ErrorBody {
    expect(resp, status);
    let body: ErrorBody = resp.json();
    assert_eq!(body.code, code);
    body
}

#[track_caller]
fn expect_current_revision(resp: &TestResponse, code: &str, revision: i64) {
    let body = expect_error(resp, StatusCode::CONFLICT, code);
    assert_eq!(body.details.unwrap()["currentRevision"], revision);
}

async fn create(client: &TestClient, content: &str) -> ArtifactMetadataDto {
    let resp = client
        .post_json("/v1/adehone/artifacts", &create_request(content))
        .await;
    expect(&resp, StatusCode::CREATED);
    resp.json()
}

/// Downloads the ciphertext and a device-sealed key and returns the decrypted content.
async fn read_artifact(
    server: &TestServer,
    client: &TestClient,
    device_id: &str,
    device_sk: &[u8],
    id: &str,
) -> (i64, String) {
    let content = client
        .get(&format!("/v1/adehone/artifacts/{id}/content"))
        .await;
    expect(&content, StatusCode::OK);
    let revision: i64 = content
        .headers
        .get("x-artifact-revision")
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let key = client
        .post_json(&format!("/v1/adehone/artifacts/{id}/key"), &json!({}))
        .await;
    expect(&key, StatusCode::OK);
    let key: HpkeKeyDeliveryResponse = key.json();
    // Decrypt only when the key's revision matches the ciphertext's (docs/content-sharing.md §3).
    assert_eq!(key.revision, Some(revision));
    let content_key = open_key_for_device(
        device_sk,
        &hpke_context(&server.server_id, device_id, id, &revision.to_string()),
        &HpkeSealedKey {
            encapped_key_b64: key.encapped_key_b64,
            ciphertext_b64: key.ciphertext_b64,
        },
    )
    .expect("open sealed key");
    let plaintext = decrypt_content(&content_key, &artifact_aad(id, revision), &content.body)
        .expect("decrypt artifact");
    (revision, String::from_utf8(plaintext.to_vec()).unwrap())
}

async fn audit_logs(admin: &TestClient) -> Vec<AuditLogItemDto> {
    admin
        .get("/admin/api/audit-logs")
        .await
        .json::<AuditLogListResponse>()
        .items
}

/// TEST-ART-001: ciphertext-only storage, `Idempotency-Key` handling (including a concurrent
/// retry), and the revision binding between `expectedRevision`, ciphertext, and content keys.
#[tokio::test]
async fn test_art_001_encrypted_revision_binding_and_idempotency() {
    let server = TestServer::spawn().await;
    let (admin, alice, alice_sk, bob, bob_sk) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);

    let request = create_request(V1);
    let first = alice_client
        .post_json_with_headers(
            "/v1/adehone/artifacts",
            &request,
            &[("idempotency-key", "idem-art-1")],
        )
        .await;
    expect(&first, StatusCode::CREATED);
    let artifact: ArtifactMetadataDto = first.json();
    assert_eq!(
        (artifact.revision, artifact.owner_id.as_str()),
        (1, alice.user.id.as_str())
    );
    assert_eq!(artifact.title.as_deref(), Some("주간 보고"));
    assert!(artifact.id.starts_with("art_"));

    let replay = alice_client
        .post_json_with_headers(
            "/v1/adehone/artifacts",
            &request,
            &[("idempotency-key", "idem-art-1")],
        )
        .await;
    expect(&replay, StatusCode::CREATED);
    assert_eq!(replay.json::<ArtifactMetadataDto>().id, artifact.id);
    expect_error(
        &alice_client
            .post_json_with_headers(
                "/v1/adehone/artifacts",
                &create_request("different body"),
                &[("idempotency-key", "idem-art-1")],
            )
            .await,
        StatusCode::CONFLICT,
        "idempotency_conflict",
    );

    // Two identical requests in flight at once create exactly one artifact.
    let racing = create_request("racing body");
    let (a, b) = tokio::join!(
        alice_client.post_json_with_headers(
            "/v1/adehone/artifacts",
            &racing,
            &[("idempotency-key", "idem-art-race")]
        ),
        alice_client.post_json_with_headers(
            "/v1/adehone/artifacts",
            &racing,
            &[("idempotency-key", "idem-art-race")]
        )
    );
    expect(&a, StatusCode::CREATED);
    expect(&b, StatusCode::CREATED);
    assert_eq!(
        a.json::<ArtifactMetadataDto>().id,
        b.json::<ArtifactMetadataDto>().id
    );
    let listed: ArtifactListResponse = bob_client.get("/v1/adehone/artifacts").await.json();
    assert_eq!(
        listed.items.len(),
        2,
        "the retry must not create a duplicate"
    );
    assert!(listed
        .items
        .iter()
        .any(|i| i.id == artifact.id && i.revision == 1));
    let (stored,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM artifacts")
        .fetch_one(&server.db)
        .await
        .unwrap();
    assert_eq!(stored, 2);

    // Only ciphertext reaches the disk, one file per artifact.
    let blobs = collect_blob_files(&server.blob_dir);
    assert_eq!(
        blobs.len(),
        2,
        "the losing racer must not leave a blob behind"
    );
    for blob in &blobs {
        let bytes = fs::read(blob).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("SECRET_ARTIFACT_MARKER"));
    }

    // Another approved user opens exactly the published content; a different device cannot.
    let (revision, text) =
        read_artifact(&server, &bob_client, &bob.device_id, &bob_sk, &artifact.id).await;
    assert_eq!((revision, text.as_str()), (1, V1));
    let rev1_key: ContentKey = {
        let key: HpkeKeyDeliveryResponse = bob_client
            .post_json(
                &format!("/v1/adehone/artifacts/{}/key", artifact.id),
                &json!({ "revision": 1 }),
            )
            .await
            .json();
        let ctx = hpke_context(&server.server_id, &bob.device_id, &artifact.id, "1");
        let sealed = HpkeSealedKey {
            encapped_key_b64: key.encapped_key_b64,
            ciphertext_b64: key.ciphertext_b64,
        };
        assert!(open_key_for_device(&alice_sk, &ctx, &sealed).is_err());
        open_key_for_device(&bob_sk, &ctx, &sealed).unwrap()
    };

    // A stale `expectedRevision` is rejected without leaving a ciphertext behind.
    let url = format!("/v1/adehone/artifacts/{}", artifact.id);
    expect_current_revision(
        &alice_client.put_json(&url, &update_request(5, V2)).await,
        "revision_conflict",
        1,
    );
    assert_eq!(collect_blob_files(&server.blob_dir).len(), 2);

    // Two updates against the same revision: one wins, one conflicts, and one blob remains.
    let (first_edit, second_edit) = (
        update_request(1, V2),
        update_request(1, "SECRET_ARTIFACT_MARKER_LOSER"),
    );
    let (u1, u2) = tokio::join!(
        alice_client.put_json(&url, &first_edit),
        alice_client.put_json(&url, &second_edit),
    );
    let statuses = [u1.status, u2.status];
    assert!(statuses.contains(&StatusCode::OK) && statuses.contains(&StatusCode::CONFLICT));
    let (winner, loser, winning_content) = if u1.status == StatusCode::OK {
        (&u1, &u2, first_edit.content.as_str())
    } else {
        (&u2, &u1, second_edit.content.as_str())
    };
    expect_current_revision(loser, "revision_conflict", 2);
    let updated: ArtifactMetadataDto = winner.json();
    assert_eq!(updated.revision, 2);
    assert_eq!(
        updated.title, None,
        "PUT replaces the title with the one sent"
    );
    assert_eq!(updated.created_at, artifact.created_at);
    assert_eq!(collect_blob_files(&server.blob_dir).len(), 2);

    // Only the latest revision exists; the old key cannot open the new ciphertext.
    expect_current_revision(
        &bob_client
            .get(&format!(
                "/v1/adehone/artifacts/{}/content?revision=1",
                artifact.id
            ))
            .await,
        "revision_mismatch",
        2,
    );
    expect_current_revision(
        &bob_client
            .post_json(
                &format!("/v1/adehone/artifacts/{}/key", artifact.id),
                &json!({ "revision": 1 }),
            )
            .await,
        "revision_mismatch",
        2,
    );
    let explicit = bob_client
        .get(&format!(
            "/v1/adehone/artifacts/{}/content?revision=2",
            artifact.id
        ))
        .await;
    expect(&explicit, StatusCode::OK);
    assert!(decrypt_content(&rev1_key, &artifact_aad(&artifact.id, 1), &explicit.body).is_err());
    assert!(decrypt_content(&rev1_key, &artifact_aad(&artifact.id, 2), &explicit.body).is_err());
    let (revision, text) =
        read_artifact(&server, &bob_client, &bob.device_id, &bob_sk, &artifact.id).await;
    assert_eq!(revision, 2);
    assert_eq!(text, winning_content);

    // Audit trail records the actions without any content.
    let log = audit_logs(&admin).await;
    for action in ["artifact.create", "artifact.update", "artifact.key_issue"] {
        assert!(log.iter().any(|a| a.action == action), "missing {action}");
    }
    assert!(!serde_json::to_string(&log)
        .unwrap()
        .contains("SECRET_ARTIFACT_MARKER"));
}

/// TEST-ART-002: unapproved and revoked users, non-owners, and administrators; deletion removes
/// the ciphertext; expired artifacts disappear; input limits return unified errors.
#[tokio::test]
async fn test_art_002_authorization_lifecycle_and_input_limits() {
    let server = TestServer::spawn().await;
    let (admin, alice, _, bob, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);
    let artifact = create(&alice_client, V1).await;
    let url = format!("/v1/adehone/artifacts/{}", artifact.id);

    // Requests without an approved session never reach the content.
    let anonymous = server.client();
    for response in [
        anonymous.get("/v1/adehone/artifacts").await,
        anonymous
            .post_json("/v1/adehone/artifacts", &create_request(V1))
            .await,
        anonymous.put_json(&url, &update_request(1, V2)).await,
        anonymous.delete(&url).await,
        anonymous.get(&format!("{url}/content")).await,
        anonymous.post_json(&format!("{url}/key"), &json!({})).await,
    ] {
        expect(&response, StatusCode::UNAUTHORIZED);
    }

    // A non-owner without an admin role cannot change anything.
    expect_error(
        &bob_client.put_json(&url, &update_request(1, V2)).await,
        StatusCode::FORBIDDEN,
        "not_artifact_owner",
    );
    expect_error(
        &bob_client.delete(&url).await,
        StatusCode::FORBIDDEN,
        "not_artifact_owner",
    );
    let after_denied: ArtifactListResponse = alice_client.get("/v1/adehone/artifacts").await.json();
    assert_eq!(after_denied.items[0].revision, 1);

    // A SystemAdmin/SkillAdmin may edit, and the audit trail says so.
    sqlx::query("INSERT INTO admin_roles (user_id, role, granted_at) VALUES (?, 'SKILL_ADMIN', '2026-12-01T00:00:00Z')")
        .bind(&bob.user.id)
        .execute(&server.db)
        .await
        .unwrap();
    let edited = bob_client.put_json(&url, &update_request(1, V2)).await;
    expect(&edited, StatusCode::OK);
    let edited: ArtifactMetadataDto = edited.json();
    assert_eq!(
        (edited.revision, edited.owner_id.as_str()),
        (2, alice.user.id.as_str())
    );
    let log = audit_logs(&admin).await;
    let entry = log.iter().find(|a| a.action == "artifact.update").unwrap();
    assert_eq!(entry.actor_id.as_deref(), Some(bob.user.id.as_str()));
    assert_eq!(entry.metadata.as_ref().unwrap()["asAdmin"], true);
    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&bob.user.id)
        .execute(&server.db)
        .await
        .unwrap();
    expect(
        &bob_client.put_json(&url, &update_request(2, V1)).await,
        StatusCode::FORBIDDEN,
    );

    // Input validation returns unified errors.
    let mut bad = create_request(V1);
    bad.content_type = "text/plain".into();
    expect_error(
        &alice_client.post_json("/v1/adehone/artifacts", &bad).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    for mutate in [
        |r: &mut ArtifactCreateRequest| r.content.clear(),
        |r: &mut ArtifactCreateRequest| r.file_name = "../etc/passwd".into(),
        |r: &mut ArtifactCreateRequest| r.title = Some("t".repeat(201)),
    ] {
        let mut bad = create_request(V1);
        mutate(&mut bad);
        expect_error(
            &alice_client.post_json("/v1/adehone/artifacts", &bad).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    expect_error(
        &alice_client
            .put_json("/v1/adehone/artifacts/art_unknown", &update_request(1, V1))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    let (count_before,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM artifacts")
        .fetch_one(&server.db)
        .await
        .unwrap();
    let largest = create_request(&"a".repeat(MAX_ARTIFACT_BYTES));
    expect(
        &alice_client
            .post_json("/v1/adehone/artifacts", &largest)
            .await,
        StatusCode::CREATED,
    );
    let too_large = create_request(&"a".repeat(MAX_ARTIFACT_BYTES + 1));
    expect_error(
        &alice_client
            .post_json("/v1/adehone/artifacts", &too_large)
            .await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "payload_too_large",
    );
    let (count_after,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM artifacts")
        .fetch_one(&server.db)
        .await
        .unwrap();
    assert_eq!(count_after, count_before + 1);

    // Expired artifacts disappear from every read path.
    let (expiring_id,): (String,) = sqlx::query_as(
        "SELECT id FROM artifacts WHERE file_name = 'weekly.md' AND revision = 1 AND id != ?",
    )
    .bind(&artifact.id)
    .fetch_one(&server.db)
    .await
    .unwrap();
    sqlx::query("UPDATE artifacts SET expires_at = ? WHERE id = ?")
        .bind((server.clock.now_unix() + 60).to_string())
        .bind(&expiring_id)
        .execute(&server.db)
        .await
        .unwrap();
    expect(
        &bob_client
            .get(&format!("/v1/adehone/artifacts/{expiring_id}/content"))
            .await,
        StatusCode::OK,
    );
    server.clock.advance(61);
    let listed: ArtifactListResponse = alice_client.get("/v1/adehone/artifacts").await.json();
    assert!(listed.items.iter().all(|i| i.id != expiring_id));
    expect_error(
        &bob_client
            .get(&format!("/v1/adehone/artifacts/{expiring_id}/content"))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    expect(
        &bob_client
            .post_json(
                &format!("/v1/adehone/artifacts/{expiring_id}/key"),
                &json!({}),
            )
            .await,
        StatusCode::NOT_FOUND,
    );

    // Deleting removes the ciphertext and every way to reach the artifact.
    let blobs_before = collect_blob_files(&server.blob_dir).len();
    expect(&alice_client.delete(&url).await, StatusCode::NO_CONTENT);
    assert_eq!(collect_blob_files(&server.blob_dir).len(), blobs_before - 1);
    for response in [
        alice_client.get(&format!("{url}/content")).await,
        alice_client
            .post_json(&format!("{url}/key"), &json!({}))
            .await,
        alice_client.put_json(&url, &update_request(2, V1)).await,
        alice_client.delete(&url).await,
    ] {
        expect(&response, StatusCode::NOT_FOUND);
    }
    let listed: ArtifactListResponse = alice_client.get("/v1/adehone/artifacts").await.json();
    assert!(listed.items.iter().all(|i| i.id != artifact.id));
    assert!(audit_logs(&admin)
        .await
        .iter()
        .any(|a| a.action == "artifact.delete"));

    // Revoking a user stops reads at once, including the key endpoint.
    let kept = create(&alice_client, V1).await.id;
    let users: AdminUserListResponse = admin.get("/admin/api/users?q=bob.dev").await.json();
    expect(
        &admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", users.items[0].id),
                &AdminStateTransitionRequest {
                    version: users.items[0].version,
                    reason: Some("Revoke access".into()),
                },
            )
            .await,
        StatusCode::OK,
    );
    for response in [
        bob_client.get("/v1/adehone/artifacts").await,
        bob_client
            .get(&format!("/v1/adehone/artifacts/{kept}/content"))
            .await,
        bob_client
            .post_json(&format!("/v1/adehone/artifacts/{kept}/key"), &json!({}))
            .await,
    ] {
        expect(&response, StatusCode::UNAUTHORIZED);
    }
}

/// TEST-ART-003: keyset pagination visits every artifact once, newest first.
#[tokio::test]
async fn test_art_003_listing_pagination() {
    let server = TestServer::spawn().await;
    let (_, alice, _, _, _) = setup_admin_and_users(&server).await;
    let client = server.client().with_bearer(&alice.session.access_token);

    // Rows sharing timestamps exercise the `id` tie-breaker; the list never reads blobs.
    for i in 0..55 {
        sqlx::query(
            r#"INSERT INTO artifacts
               (id, owner_id, file_name, content_type, revision, blob_sha256, wrapped_key_json, created_at, updated_at)
               VALUES (?, ?, 'seed.md', 'text/markdown', 1, 'seed', '{}', ?, ?)"#,
        )
        .bind(format!("art_seed_{:02}", (i * 37) % 55))
        .bind(&alice.user.id)
        .bind(format!("2026-11-{:02}T00:00:00Z", 1 + i / 10))
        .bind(format!("2026-11-{:02}T00:00:00Z", 1 + i / 10))
        .execute(&server.db)
        .await
        .unwrap();
    }

    let first: ArtifactListResponse = client.get("/v1/adehone/artifacts").await.json();
    assert_eq!(first.items.len(), 50);
    let cursor = first.next_cursor.clone().expect("second page");
    let second: ArtifactListResponse = client
        .get(&format!("/v1/adehone/artifacts?cursor={cursor}"))
        .await
        .json();
    assert_eq!(second.items.len(), 5);
    assert_eq!(second.next_cursor, None);

    let all: Vec<_> = first.items.iter().chain(&second.items).collect();
    let unique: std::collections::HashSet<_> = all.iter().map(|i| i.id.clone()).collect();
    assert_eq!(unique.len(), 55);
    assert!(all
        .windows(2)
        .all(|w| (w[0].created_at.as_str(), w[0].id.as_str())
            > (w[1].created_at.as_str(), w[1].id.as_str())));

    expect_error(
        &client.get("/v1/adehone/artifacts?cursor=!!!").await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
}

/// TEST-ART-004: deleting a user either hands artifacts to an active user or removes them with
/// their ciphertext.
#[tokio::test]
async fn test_art_004_user_deletion_transfers_or_disposes_artifacts() {
    let server = TestServer::spawn().await;
    let (admin, alice, _, bob, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);
    let kept = create(&alice_client, V1).await;
    let disposed = create(&bob_client, V2).await;
    assert_eq!(collect_blob_files(&server.blob_dir).len(), 2);

    // `/admin/api/auth/me` would rotate the CSRF token that `admin` holds, so read the ID directly.
    let (admin_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE login_id = 'sysadmin'")
        .fetch_one(&server.db)
        .await
        .unwrap();
    let delete = |user: &AdminUserListItemDto, disposition, to: Option<String>| {
        (
            format!("/admin/api/users/{}", user.id),
            AdminUserDeleteRequest {
                version: user.version,
                reason: "Left company".into(),
                asset_disposition: disposition,
                transfer_to_user_id: to,
            },
        )
    };
    let find = |login: &'static str| {
        let admin = admin.clone();
        async move {
            let list: AdminUserListResponse = admin
                .get(&format!("/admin/api/users?q={login}"))
                .await
                .json();
            list.items
                .into_iter()
                .find(|u| u.login_id == login)
                .unwrap()
        }
    };

    let (path, body) = delete(&find("bob.dev").await, AssetDisposition::Dispose, None);
    expect(
        &admin.delete_json(&path, &body).await,
        StatusCode::NO_CONTENT,
    );
    assert_eq!(collect_blob_files(&server.blob_dir).len(), 1);
    let listed: ArtifactListResponse = alice_client.get("/v1/adehone/artifacts").await.json();
    assert!(listed.items.iter().all(|i| i.id != disposed.id));
    expect(
        &alice_client
            .get(&format!("/v1/adehone/artifacts/{}/content", disposed.id))
            .await,
        StatusCode::NOT_FOUND,
    );

    let (path, body) = delete(
        &find("alice.dev").await,
        AssetDisposition::Transfer,
        Some(admin_id.clone()),
    );
    expect(
        &admin.delete_json(&path, &body).await,
        StatusCode::NO_CONTENT,
    );
    let listed: ArtifactListResponse = admin_app_list(&server).await;
    let moved = listed.items.iter().find(|i| i.id == kept.id).unwrap();
    assert_eq!(moved.owner_id, admin_id);
    assert_eq!(collect_blob_files(&server.blob_dir).len(), 1);
}

/// Lists artifacts as the bootstrapped administrator, who needs an app session for `/v1`.
async fn admin_app_list(server: &TestServer) -> ArtifactListResponse {
    use adehone_crypto::generate_device_hpke_keypair;
    use base64::engine::general_purpose::STANDARD as B64;
    use base64::Engine;
    let (_, public_key) = generate_device_hpke_keypair();
    let login = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "sysadmin".into(),
                password: "CorpRootKey!2026".into(),
                device: DeviceRegistrationDto {
                    name: "Admin Mac".into(),
                    os: "macOS 15".into(),
                    app_version: "1.0.0".into(),
                    public_key: B64.encode(&public_key),
                },
            },
        )
        .await;
    expect(&login, StatusCode::OK);
    let login: AuthLoginResponse = login.json();
    server
        .client()
        .with_bearer(&login.session.access_token)
        .get("/v1/adehone/artifacts")
        .await
        .json()
}
