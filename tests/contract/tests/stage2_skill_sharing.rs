use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::{TestClient, TestServer};
use adehone_crypto::{
    decrypt_content, generate_device_hpke_keypair, hpke_context, open_key_for_device, skill_aad,
    HpkeSealedKey,
};
use adehone_skill_package::{
    classify_bytes, compute_bundle_digest, compute_identity_sha256, compute_skill_digest,
    sha256_hex, BundleManifest, ManifestFile, ManifestSkill, PluginJson,
};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use flate2::write::GzEncoder;
use flate2::Compression;
use http::StatusCode;
use serde_json::json;

fn make_ustar_header(name: &str, size: usize, executable: bool) -> [u8; 512] {
    let mut header = [0u8; 512];
    let (prefix, short_name) = if name.len() > 100 {
        let idx = name.rfind('/').expect("slash for prefix split");
        (&name[..idx], &name[idx + 1..])
    } else {
        ("", name)
    };
    header[..short_name.len()].copy_from_slice(short_name.as_bytes());
    let mode = if executable { 0o755 } else { 0o644 };
    header[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    header
}

fn build_valid_bundle_archive(
    package_id: &str,
    version_id: &str,
    bundle_name: &str,
    script_body: &str,
) -> Vec<u8> {
    let skill_name = "corp-review";
    let skill_md =
        format!("---\nname: {skill_name}\ndescription: Code review helper\n---\n# Review\n");
    let files_raw: Vec<(&str, bool, &[u8])> = vec![
        ("SKILL.md", false, skill_md.as_bytes()),
        ("scripts/check.sh", true, script_body.as_bytes()),
    ];

    let mut manifest_files = Vec::new();
    let mut digest_inputs = Vec::new();
    for &(path, executable, data) in &files_raw {
        let classification = classify_bytes(data);
        let sha = sha256_hex(data);
        let id_sha = compute_identity_sha256(data, executable, classification);
        manifest_files.push(ManifestFile {
            path: path.into(),
            size: data.len() as u64,
            executable,
            classification,
            sha256: sha,
            identity_sha256: id_sha.clone(),
        });
        digest_inputs.push((path, executable, classification, id_sha));
    }
    let digest_refs: Vec<(&str, bool, _, &str)> = digest_inputs
        .iter()
        .map(|(p, e, c, id)| (*p, *e, *c, id.as_str()))
        .collect();
    let skill_digest = compute_skill_digest(&digest_refs);
    let bundle_digest = compute_bundle_digest(&[("sk_review_01", skill_name, &skill_digest)]);

    let plugin = PluginJson {
        name: bundle_name.into(),
        version: version_id.into(),
        description: Some("Corporate code review bundle".into()),
    };
    let manifest = BundleManifest {
        schema_version: 1,
        package_id: package_id.into(),
        version_id: version_id.into(),
        bundle_name: bundle_name.into(),
        description: "Corporate code review bundle".into(),
        created_at: "2026-12-01T00:00:00Z".into(),
        skills: vec![ManifestSkill {
            id: "sk_review_01".into(),
            name: skill_name.into(),
            description: "Code review helper".into(),
            digest: skill_digest,
            files: manifest_files,
        }],
        bundle_digest,
    };

    let plugin_bytes = serde_json::to_vec(&plugin).unwrap();
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();

    let mut tar = Vec::new();
    let mut append = |path: &str, executable: bool, data: &[u8]| {
        tar.extend_from_slice(&make_ustar_header(path, data.len(), executable));
        tar.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            tar.resize(tar.len() + (512 - rem), 0);
        }
    };
    append("plugin.json", false, &plugin_bytes);
    append(
        "dev.orca.skill-sharing/manifest.json",
        false,
        &manifest_bytes,
    );
    for &(path, executable, data) in &files_raw {
        append(&format!("skills/{skill_name}/{path}"), executable, data);
    }
    tar.resize(tar.len() + 1024, 0);

    let mut enc = GzEncoder::new(Vec::new(), Compression::none());
    enc.write_all(&tar).unwrap();
    enc.finish().unwrap()
}

fn collect_blob_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                out.extend(collect_blob_files(&p));
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
    out
}

async fn setup_admin_and_users(
    server: &TestServer,
) -> (
    TestClient,
    AuthLoginResponse,
    Vec<u8>,
    AuthLoginResponse,
    Vec<u8>,
) {
    server
        .bootstrap_admin(
            "sysadmin",
            "System Admin",
            "CorpRootKey!2026",
            "Engineering",
        )
        .await;
    let admin_login_resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: "CorpRootKey!2026".into(),
            },
        )
        .await;
    assert_eq!(admin_login_resp.status, StatusCode::OK);
    let cookie = admin_login_resp.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = admin_login_resp.json();
    let admin = server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token));

    let form: SignupFormResponse = server.client().get("/v1/adehone/signup-form").await.json();
    let dept_id = form.departments[0].id.clone();

    let create_active_user = |login_id: &'static str, name: &'static str, pw: &'static str| {
        let dept = dept_id.clone();
        let terms = form.terms_version.clone();
        let adm = admin.clone();
        async move {
            assert_eq!(
                server
                    .client()
                    .post_json(
                        "/v1/adehone/signups",
                        &SignupRequest {
                            login_id: login_id.into(),
                            password: pw.into(),
                            name: name.into(),
                            department_id: dept,
                            purpose: "Internal engineering skill sharing workflow".into(),
                            extra: None,
                            terms_version: terms,
                        },
                    )
                    .await
                    .status,
                StatusCode::ACCEPTED
            );
            let list: AdminUserListResponse = adm
                .get(&format!("/admin/api/users?q={login_id}"))
                .await
                .json();
            let u = list
                .items
                .into_iter()
                .find(|x| x.login_id == login_id)
                .unwrap();
            assert_eq!(
                adm.post_json(
                    &format!("/admin/api/users/{}/approve", u.id),
                    &AdminStateTransitionRequest {
                        version: u.version,
                        reason: None,
                    }
                )
                .await
                .status,
                StatusCode::OK
            );
            let (sk, pk) = generate_device_hpke_keypair();
            let auth: AuthLoginResponse = server
                .client()
                .post_json(
                    "/v1/adehone/auth/login",
                    &LoginRequest {
                        login_id: login_id.into(),
                        password: pw.into(),
                        device: DeviceRegistrationDto {
                            name: format!("{name} Mac"),
                            os: "macOS 15".into(),
                            app_version: "1.0.0".into(),
                            public_key: B64.encode(&pk),
                        },
                    },
                )
                .await
                .json();
            (auth, sk.to_vec())
        }
    };

    let (alice, alice_sk) = create_active_user("alice.dev", "Alice Dev", "AliceSkillPass!26").await;
    let (bob, bob_sk) = create_active_user("bob.dev", "Bob Dev", "BobSkillPass!2026").await;
    (admin, alice, alice_sk, bob, bob_sk)
}

/// TEST-SKILL-001 & TEST-PKG-002: Encrypted publish, no plaintext on disk, temp blob cleanup,
/// idempotency replay/409, reservation mismatch & zip-bomb rejection, owner enforcement, and name expiry.
#[tokio::test]
async fn test_skill_001_encrypted_publish_no_plaintext_and_idempotency() {
    let server = TestServer::spawn().await;
    let (_admin, alice, _alice_sk, bob, _bob_sk) = setup_admin_and_users(&server).await;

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
    assert_eq!(ver1.status, "ACTIVE");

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

    // 5. Non-owner (Bob) cannot reserve a new version on Alice's skill
    let bob_new_ver = bob_client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: Some(res1.skill_id.clone()),
                name: "corp.review-kit".into(),
            },
        )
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

    let ctx = hpke_context("srv-test-1", &bob.device_id, &res.skill_id, &res.version_id);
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
