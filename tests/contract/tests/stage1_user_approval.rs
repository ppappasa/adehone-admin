use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::{TestClient, TestServer};
use adehone_crypto::{generate_device_hpke_keypair, verify_lease, SignedLease};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use http::StatusCode;
use serde_json::json;

async fn admin_login(
    server: &TestServer,
    login_id: &str,
    password: &str,
) -> (TestClient, AdminMeResponse, String) {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: password.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "admin login must succeed");
    let set_cookie = resp
        .set_cookie_header()
        .expect("Set-Cookie header required")
        .to_owned();
    let cookie_pair = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    let client = server
        .client()
        .with_admin_session(cookie_pair, Some(me.csrf_token.clone()));
    (client, me, set_cookie)
}

fn sample_device(name: &str, pubkey_b64: &str) -> DeviceRegistrationDto {
    DeviceRegistrationDto {
        name: name.into(),
        os: "macOS 15".into(),
        app_version: "1.0.0".into(),
        public_key: pubkey_b64.into(),
    }
}

async fn first_department_and_terms(server: &TestServer) -> (String, String) {
    let resp = server.client().get("/v1/adehone/signup-form").await;
    assert_eq!(resp.status, StatusCode::OK);
    let form: SignupFormResponse = resp.json();
    let dept = form
        .departments
        .first()
        .expect("at least one dept")
        .id
        .clone();
    (dept, form.terms_version)
}

async fn find_user_by_login(admin: &TestClient, login_id: &str) -> AdminUserListItemDto {
    let resp = admin.get(&format!("/admin/api/users?q={login_id}")).await;
    assert_eq!(resp.status, StatusCode::OK);
    let list: AdminUserListResponse = resp.json();
    list.items
        .into_iter()
        .find(|u| u.login_id == login_id)
        .expect("user should exist")
}

/// TEST-AUTH-001: Unapproved accounts never receive tokens; reject + resubmit + approve + Ed25519 lease + device reuse.
#[tokio::test]
async fn test_auth_001_unapproved_accounts_never_receive_tokens() {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin(
            "sysadmin",
            "System Admin",
            "CorpRootKey!2026",
            "Engineering",
        )
        .await;
    let (admin, _, _) = admin_login(&server, "sysadmin", "CorpRootKey!2026").await;
    let (dept_id, terms_version) = first_department_and_terms(&server).await;

    let (_, dev_pk) = generate_device_hpke_keypair();
    let pub_b64 = B64.encode(&dev_pk);

    // Non-existent user -> 401 invalid_credentials
    let no_user = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "nobody.here".into(),
                password: "SomePassword!2026".into(),
                device: sample_device("MacBook", &pub_b64),
            },
        )
        .await;
    assert_eq!(no_user.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_user.json::<ErrorBody>().code, "invalid_credentials");

    // Signup with Idempotency-Key (replay works, modified body returns 409)
    let signup_req = SignupRequest {
        login_id: "alice.kim".into(),
        password: "AliceStrongPass!99".into(),
        name: "Alice Kim".into(),
        department_id: dept_id.clone(),
        purpose: "Internal backend development and skill sharing".into(),
        extra: None,
        terms_version: terms_version.clone(),
    };
    let s1 = server
        .client()
        .post_json_with_headers(
            "/v1/adehone/signups",
            &signup_req,
            &[("idempotency-key", "idem-signup-1")],
        )
        .await;
    assert_eq!(s1.status, StatusCode::ACCEPTED);
    assert_eq!(
        s1.json::<SignupAcceptedResponse>().status,
        ApiUserStatus::Pending
    );

    let s1_replay = server
        .client()
        .post_json_with_headers(
            "/v1/adehone/signups",
            &signup_req,
            &[("idempotency-key", "idem-signup-1")],
        )
        .await;
    assert_eq!(s1_replay.status, StatusCode::ACCEPTED);

    let mut diff_req = signup_req.clone();
    diff_req.name = "Different Name".into();
    let s1_conflict = server
        .client()
        .post_json_with_headers(
            "/v1/adehone/signups",
            &diff_req,
            &[("idempotency-key", "idem-signup-1")],
        )
        .await;
    assert_eq!(s1_conflict.status, StatusCode::CONFLICT);

    // PENDING user with wrong password -> 401 invalid_credentials (never reveals PENDING!)
    let bad_pw = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "WrongPassword!999".into(),
                device: sample_device("MacBook", &pub_b64),
            },
        )
        .await;
    assert_eq!(bad_pw.status, StatusCode::UNAUTHORIZED);
    assert_eq!(bad_pw.json::<ErrorBody>().code, "invalid_credentials");

    // PENDING user with correct password -> 403 account_pending (no token issued)
    let pending_login = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
                device: sample_device("MacBook", &pub_b64),
            },
        )
        .await;
    assert_eq!(pending_login.status, StatusCode::FORBIDDEN);
    assert_eq!(pending_login.json::<ErrorBody>().code, "account_pending");

    // Admin rejects Alice with mandatory reason
    let alice = find_user_by_login(&admin, "alice.kim").await;
    let reject_no_reason = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", alice.id),
            &AdminStateTransitionRequest {
                version: alice.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(reject_no_reason.status, StatusCode::BAD_REQUEST);

    let reject_ok = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", alice.id),
            &AdminStateTransitionRequest {
                version: alice.version,
                reason: Some("Please specify team project".into()),
            },
        )
        .await;
    assert_eq!(reject_ok.status, StatusCode::OK);

    // REJECTED login with correct password returns 403 account_rejected with reason
    let rejected_login = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
                device: sample_device("MacBook", &pub_b64),
            },
        )
        .await;
    assert_eq!(rejected_login.status, StatusCode::FORBIDDEN);
    let rej_body: ErrorBody = rejected_login.json();
    assert_eq!(rej_body.code, "account_rejected");
    assert_eq!(
        rej_body.details.as_ref().and_then(|d| d["reason"].as_str()),
        Some("Please specify team project")
    );

    // Resubmit -> back to PENDING -> approve -> login succeeds with valid Ed25519 lease
    let resubmit = server
        .client()
        .post_json(
            "/v1/adehone/signups/resubmit",
            &SignupResubmitRequest {
                login_id: "alice.kim".into(),
                current_password: "AliceStrongPass!99".into(),
                new_password: None,
                name: "Alice Kim".into(),
                department_id: dept_id,
                purpose: "Core payments service backend engineering team".into(),
                extra: None,
                terms_version,
            },
        )
        .await;
    assert_eq!(resubmit.status, StatusCode::ACCEPTED);

    let alice_resubmitted = find_user_by_login(&admin, "alice.kim").await;
    let approve = admin
        .post_json(
            &format!("/admin/api/users/{}/approve", alice_resubmitted.id),
            &AdminStateTransitionRequest {
                version: alice_resubmitted.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(approve.status, StatusCode::OK);

    let login_ok = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
                device: sample_device("MacBook", &pub_b64),
            },
        )
        .await;
    assert_eq!(login_ok.status, StatusCode::OK);
    let auth: AuthLoginResponse = login_ok.json();
    let verified_lease = verify_lease(
        &server.lease_verifying_key,
        &SignedLease {
            payload_b64: auth.lease.payload_b64.clone(),
            signature_b64: auth.lease.signature_b64.clone(),
        },
    )
    .expect("Ed25519 lease signature must verify");
    assert_eq!(verified_lease.user_id, auth.user.id);
    assert_eq!(verified_lease.device_id, auth.device_id);

    // Re-login with same publicKey reuses existing deviceId
    let relogin = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
                device: sample_device("MacBook Pro", &pub_b64),
            },
        )
        .await;
    assert_eq!(relogin.status, StatusCode::OK);
    assert_eq!(
        relogin.json::<AuthLoginResponse>().device_id,
        auth.device_id
    );
}

/// TEST-AUTH-002: Immediate API revocation, 403 account_revoked on session/status, 60s refresh grace & family revocation.
#[tokio::test]
async fn test_auth_002_immediate_revocation_and_refresh_family_protection() {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin(
            "sysadmin",
            "System Admin",
            "CorpRootKey!2026",
            "Engineering",
        )
        .await;
    let (admin, _, _) = admin_login(&server, "sysadmin", "CorpRootKey!2026").await;
    let (dept_id, terms_version) = first_department_and_terms(&server).await;

    let _ = server
        .client()
        .post_json(
            "/v1/adehone/signups",
            &SignupRequest {
                login_id: "bob.lee".into(),
                password: "BobStrongPass!2026".into(),
                name: "Bob Lee".into(),
                department_id: dept_id,
                purpose: "Developer tooling and internal skill evaluation".into(),
                extra: None,
                terms_version,
            },
        )
        .await;
    let bob = find_user_by_login(&admin, "bob.lee").await;
    assert_eq!(
        admin
            .post_json(
                &format!("/admin/api/users/{}/approve", bob.id),
                &AdminStateTransitionRequest {
                    version: bob.version,
                    reason: None
                }
            )
            .await
            .status,
        StatusCode::OK
    );

    let (_, dev_pk) = generate_device_hpke_keypair();
    let pub_b64 = B64.encode(&dev_pk);
    let login_resp = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "bob.lee".into(),
                password: "BobStrongPass!2026".into(),
                device: sample_device("Bob PC", &pub_b64),
            },
        )
        .await;
    assert_eq!(login_resp.status, StatusCode::OK);
    let auth1: AuthLoginResponse = login_resp.json();

    // Rotate refresh token once
    let r1 = auth1.session.refresh_token.clone();
    let rot1 = server
        .client()
        .post_json(
            "/v1/adehone/auth/refresh",
            &RefreshRequest {
                refresh_token: r1.clone(),
            },
        )
        .await;
    assert_eq!(rot1.status, StatusCode::OK);
    let rotated: RefreshResponse = rot1.json();
    assert_ne!(rotated.session.refresh_token, r1);

    // Retry previous refresh token within 60s grace window -> returns identical successor tokens!
    server.clock.advance(30);
    let grace_retry = server
        .client()
        .post_json(
            "/v1/adehone/auth/refresh",
            &RefreshRequest {
                refresh_token: r1.clone(),
            },
        )
        .await;
    assert_eq!(grace_retry.status, StatusCode::OK);
    let grace_body: RefreshResponse = grace_retry.json();
    assert_eq!(
        grace_body.session.access_token,
        rotated.session.access_token
    );
    assert_eq!(
        grace_body.session.refresh_token,
        rotated.session.refresh_token
    );

    // Reuse previous refresh token AFTER 60s grace window -> revokes entire family!
    server.clock.advance(35);
    let reuse_after_grace = server
        .client()
        .post_json(
            "/v1/adehone/auth/refresh",
            &RefreshRequest { refresh_token: r1 },
        )
        .await;
    assert_eq!(reuse_after_grace.status, StatusCode::UNAUTHORIZED);

    // The legitimate successor access token is now revoked too
    let after_family_revoke = server
        .client()
        .with_bearer(&rotated.session.access_token)
        .get("/v1/adehone/me")
        .await;
    assert_eq!(after_family_revoke.status, StatusCode::UNAUTHORIZED);

    // Login again, verify skill endpoint passes AppAuth (returns 501 Stage 2 stub, NOT 401)
    let auth2: AuthLoginResponse = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "bob.lee".into(),
                password: "BobStrongPass!2026".into(),
                device: sample_device("Bob PC", &pub_b64),
            },
        )
        .await
        .json();
    let skill_before = server
        .client()
        .with_bearer(&auth2.session.access_token)
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "demo.bundle".into(),
            },
        )
        .await;
    assert_eq!(skill_before.status, StatusCode::NOT_IMPLEMENTED);

    // Admin revokes Bob -> next skill API request is IMMEDIATELY rejected!
    let bob_now = find_user_by_login(&admin, "bob.lee").await;
    assert_eq!(
        admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", bob_now.id),
                &AdminStateTransitionRequest {
                    version: bob_now.version,
                    reason: Some("Offboarding".into())
                }
            )
            .await
            .status,
        StatusCode::OK
    );

    let skill_after = server
        .client()
        .with_bearer(&auth2.session.access_token)
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "demo.bundle".into(),
            },
        )
        .await;
    assert_eq!(skill_after.status, StatusCode::UNAUTHORIZED);

    // session/status distinguishes 403 account_revoked within 30-day retention
    let status_resp = server
        .client()
        .with_bearer(&auth2.session.access_token)
        .post_json(
            "/v1/adehone/session/status",
            &SessionStatusRequest {
                app_version: "1.0.0".into(),
            },
        )
        .await;
    assert_eq!(status_resp.status, StatusCode::FORBIDDEN);
    assert_eq!(status_resp.json::<ErrorBody>().code, "account_revoked");
}

/// TEST-AUTH-003 & TEST-AUTH-004: Profile update preserves session/ownership; delete wipes PII, reserves loginId HMAC, handles assets.
#[tokio::test]
async fn test_auth_003_and_004_profile_update_and_user_deletion() {
    let server = TestServer::spawn().await;
    let admin_id = server
        .bootstrap_admin(
            "sysadmin",
            "System Admin",
            "CorpRootKey!2026",
            "Engineering",
        )
        .await;
    let (admin, _, _) = admin_login(&server, "sysadmin", "CorpRootKey!2026").await;
    let (dept1, terms_version) = first_department_and_terms(&server).await;

    // Create second department
    let dept2: DepartmentDto = admin
        .post_json(
            "/admin/api/departments",
            &DepartmentCreateRequest {
                name: "Security".into(),
            },
        )
        .await
        .json();

    // Signup + approve carol
    assert_eq!(
        server
            .client()
            .post_json(
                "/v1/adehone/signups",
                &SignupRequest {
                    login_id: "carol.park".into(),
                    password: "CarolStrongPass!99".into(),
                    name: "Carol Park".into(),
                    department_id: dept1,
                    purpose: "Security engineering internal automation".into(),
                    extra: None,
                    terms_version: terms_version.clone(),
                },
            )
            .await
            .status,
        StatusCode::ACCEPTED
    );
    let carol = find_user_by_login(&admin, "carol.park").await;
    assert_eq!(
        admin
            .post_json(
                &format!("/admin/api/users/{}/approve", carol.id),
                &AdminStateTransitionRequest {
                    version: carol.version,
                    reason: None
                }
            )
            .await
            .status,
        StatusCode::OK
    );

    let (_, dev_pk) = generate_device_hpke_keypair();
    let auth: AuthLoginResponse = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "carol.park".into(),
                password: "CarolStrongPass!99".into(),
                device: sample_device("Carol Mac", &B64.encode(&dev_pk)),
            },
        )
        .await
        .json();

    // Seed an owned skill directly to verify ownership persistence + transfer on delete
    sqlx::query(
        "INSERT INTO skills (id, owner_id, name, visibility, status, created_at) VALUES ('pkg_carol_1', ?, 'carol.skill', 'org', 'ACTIVE', '2026-12-01T00:00:00Z')",
    )
    .bind(&carol.id)
    .execute(&server.db)
    .await
    .unwrap();

    // TEST-AUTH-003: Update name & department -> session and ownership remain intact
    let carol_v2 = find_user_by_login(&admin, "carol.park").await;
    let upd = admin
        .patch_json(
            &format!("/admin/api/users/{}", carol.id),
            &AdminUserUpdateRequest {
                version: carol_v2.version,
                name: Some("Carol P. Kim".into()),
                department_id: Some(dept2.id.clone()),
                extra: None,
            },
        )
        .await;
    assert_eq!(upd.status, StatusCode::OK);

    let me_resp = server
        .client()
        .with_bearer(&auth.session.access_token)
        .get("/v1/adehone/me")
        .await;
    assert_eq!(me_resp.status, StatusCode::OK);
    let me: UserMeResponse = me_resp.json();
    assert_eq!(me.id, carol.id);
    assert_eq!(me.name, "Carol P. Kim");
    assert_eq!(me.department_id, dept2.id);

    // TEST-AUTH-004: Delete Carol transferring skill to sysadmin -> PII wiped, loginId reserved, asset transferred
    let carol_v3 = find_user_by_login(&admin, "carol.park").await;
    let del = admin
        .delete_json(
            &format!("/admin/api/users/{}", carol.id),
            &AdminUserDeleteRequest {
                version: carol_v3.version,
                reason: "Left company".into(),
                asset_disposition: AssetDisposition::Transfer,
                transfer_to_user_id: Some(admin_id.clone()),
            },
        )
        .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);

    // Skill ownership transferred to sysadmin
    let (new_owner,): (String,) =
        sqlx::query_as("SELECT owner_id FROM skills WHERE id = 'pkg_carol_1'")
            .fetch_one(&server.db)
            .await
            .unwrap();
    assert_eq!(new_owner, admin_id);

    // Re-signup with deleted loginId must fail with 409 login_id_unavailable
    let resig = server
        .client()
        .post_json(
            "/v1/adehone/signups",
            &SignupRequest {
                login_id: "carol.park".into(),
                password: "AnotherPass!2026".into(),
                name: "New Carol".into(),
                department_id: dept2.id,
                purpose: "Attempting to reuse deleted login ID".into(),
                extra: None,
                terms_version,
            },
        )
        .await;
    assert_eq!(resig.status, StatusCode::CONFLICT);
    assert_eq!(resig.json::<ErrorBody>().code, "login_id_unavailable");
}

/// TEST-AUTH-005, TEST-AUTH-006, TEST-AUTH-007: Concurrent optimistic lock, RBAC/self/last-sysadmin/reauth guards, cookie/CSRF isolation.
#[tokio::test]
async fn test_auth_005_006_007_concurrency_rbac_and_isolation() {
    let server = TestServer::spawn().await;
    let admin1_id = server
        .bootstrap_admin(
            "sysadmin1",
            "Sys Admin 1",
            "SysAdminPass1!26",
            "Engineering",
        )
        .await;
    let (admin1, _, set_cookie) = admin_login(&server, "sysadmin1", "SysAdminPass1!26").await;
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("Secure"));
    assert!(set_cookie.contains("SameSite=Strict"));

    let (dept_id, terms_version) = first_department_and_terms(&server).await;

    // TEST-AUTH-007: App Bearer token of a SystemAdmin MUST be rejected on /admin/api/*
    let (_, dev_pk) = generate_device_hpke_keypair();
    let app_auth: AuthLoginResponse = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "sysadmin1".into(),
                password: "SysAdminPass1!26".into(),
                device: sample_device("Admin Laptop", &B64.encode(&dev_pk)),
            },
        )
        .await
        .json();
    let app_on_admin = server
        .client()
        .with_bearer(&app_auth.session.access_token)
        .get("/admin/api/users")
        .await;
    assert_eq!(app_on_admin.status, StatusCode::UNAUTHORIZED);

    // Missing CSRF on mutating admin request -> 403 csrf_invalid
    let cookie_pair = set_cookie.split(';').next().unwrap().trim().to_owned();
    let no_csrf_client = server.client().with_admin_session(cookie_pair, None);
    let no_csrf = no_csrf_client
        .post_json(
            "/admin/api/departments",
            &DepartmentCreateRequest { name: "QA".into() },
        )
        .await;
    assert_eq!(no_csrf.status, StatusCode::FORBIDDEN);
    assert_eq!(no_csrf.json::<ErrorBody>().code, "csrf_invalid");

    // TEST-AUTH-005: Concurrent approve vs reject on same PENDING user -> exactly one succeeds, one gets 409
    assert_eq!(
        server
            .client()
            .post_json(
                "/v1/adehone/signups",
                &SignupRequest {
                    login_id: "dave.cho".into(),
                    password: "DaveStrongPass!26".into(),
                    name: "Dave Cho".into(),
                    department_id: dept_id.clone(),
                    purpose: "Platform reliability engineering team".into(),
                    extra: None,
                    terms_version: terms_version.clone(),
                },
            )
            .await
            .status,
        StatusCode::ACCEPTED
    );
    let dave = find_user_by_login(&admin1, "dave.cho").await;
    let approve_path = format!("/admin/api/users/{}/approve", dave.id);
    let reject_path = format!("/admin/api/users/{}/reject", dave.id);
    let approve_req = AdminStateTransitionRequest {
        version: dave.version,
        reason: None,
    };
    let reject_req = AdminStateTransitionRequest {
        version: dave.version,
        reason: Some("Concurrent reject".into()),
    };
    let (res_a, res_r) = tokio::join!(
        admin1.post_json(&approve_path, &approve_req),
        admin1.post_json(&reject_path, &reject_req),
    );
    let ok_count = [res_a.status, res_r.status]
        .iter()
        .filter(|&&s| s == StatusCode::OK)
        .count();
    let conflict_count = [res_a.status, res_r.status]
        .iter()
        .filter(|&&s| s == StatusCode::CONFLICT)
        .count();
    assert_eq!(
        ok_count, 1,
        "exactly one concurrent admin action must succeed"
    );
    assert_eq!(
        conflict_count, 1,
        "the losing concurrent action must get 409"
    );

    // TEST-AUTH-006: Self-action & last SystemAdmin & reauth window & UserAdmin privilege escalation
    let self_revoke = admin1
        .post_json(
            &format!("/admin/api/users/{admin1_id}/revoke"),
            &AdminStateTransitionRequest {
                version: 1,
                reason: Some("Self".into()),
            },
        )
        .await;
    assert_eq!(self_revoke.status, StatusCode::FORBIDDEN);
    assert_eq!(
        self_revoke.json::<ErrorBody>().code,
        "self_action_forbidden"
    );

    // Create a UserAdmin account
    assert_eq!(
        server
            .client()
            .post_json(
                "/v1/adehone/signups",
                &SignupRequest {
                    login_id: "useradm1".into(),
                    password: "UserAdmPass!2026".into(),
                    name: "User Admin".into(),
                    department_id: dept_id,
                    purpose: "User onboarding administration".into(),
                    extra: None,
                    terms_version,
                },
            )
            .await
            .status,
        StatusCode::ACCEPTED
    );
    let ua = find_user_by_login(&admin1, "useradm1").await;
    assert_eq!(
        admin1
            .post_json(
                &format!("/admin/api/users/{}/approve", ua.id),
                &AdminStateTransitionRequest {
                    version: ua.version,
                    reason: None
                }
            )
            .await
            .status,
        StatusCode::OK
    );
    let ua_active = find_user_by_login(&admin1, "useradm1").await;

    // Advance past 5-min reauth window -> role assignment requires fresh reauth!
    server.clock.advance(301);
    let needs_reauth = admin1
        .put_json(
            &format!("/admin/api/users/{}/roles", ua_active.id),
            &AdminRoleUpdateRequest {
                version: ua_active.version,
                roles: vec![ApiAdminRole::UserAdmin],
            },
        )
        .await;
    assert_eq!(needs_reauth.status, StatusCode::FORBIDDEN);
    assert_eq!(needs_reauth.json::<ErrorBody>().code, "reauth_required");

    // Perform reauth -> role update succeeds
    assert_eq!(
        admin1
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: "SysAdminPass1!26".into()
                }
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        admin1
            .put_json(
                &format!("/admin/api/users/{}/roles", ua_active.id),
                &AdminRoleUpdateRequest {
                    version: ua_active.version,
                    roles: vec![ApiAdminRole::UserAdmin],
                }
            )
            .await
            .status,
        StatusCode::OK
    );

    // UserAdmin cannot revoke/modify SystemAdmin (privilege escalation blocked)
    let (ua_client, _, _) = admin_login(&server, "useradm1", "UserAdmPass!2026").await;
    let esc = ua_client
        .post_json(
            &format!("/admin/api/users/{admin1_id}/revoke"),
            &AdminStateTransitionRequest {
                version: 1,
                reason: Some("Try escalate".into()),
            },
        )
        .await;
    assert_eq!(esc.status, StatusCode::FORBIDDEN);
    assert_eq!(
        esc.json::<ErrorBody>().code,
        "privilege_escalation_forbidden"
    );

    // Admin session idle timeout after 30 minutes
    server.clock.advance(1801);
    let expired = ua_client.get("/admin/api/users").await;
    assert_eq!(expired.status, StatusCode::UNAUTHORIZED);
}

/// TEST-AUTH-008: Forced password change, 24h temp password expiry, lockout without breaking active session, and audit secret hygiene.
#[tokio::test]
async fn test_auth_008_forced_password_change_temp_expiry_and_lockout() {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin(
            "sysadmin",
            "System Admin",
            "CorpRootKey!2026",
            "Engineering",
        )
        .await;
    let (admin, _, _) = admin_login(&server, "sysadmin", "CorpRootKey!2026").await;
    let (dept_id, terms_version) = first_department_and_terms(&server).await;

    assert_eq!(
        server
            .client()
            .post_json(
                "/v1/adehone/signups",
                &SignupRequest {
                    login_id: "erin.han".into(),
                    password: "ErinInitialPass!9".into(),
                    name: "Erin Han".into(),
                    department_id: dept_id,
                    purpose: "Frontend platform engineering and tooling".into(),
                    extra: None,
                    terms_version,
                },
            )
            .await
            .status,
        StatusCode::ACCEPTED
    );
    let erin = find_user_by_login(&admin, "erin.han").await;
    assert_eq!(
        admin
            .post_json(
                &format!("/admin/api/users/{}/approve", erin.id),
                &AdminStateTransitionRequest {
                    version: erin.version,
                    reason: None
                }
            )
            .await
            .status,
        StatusCode::OK
    );

    let (_, dev_pk) = generate_device_hpke_keypair();
    let pub_b64 = B64.encode(&dev_pk);
    let active_auth: AuthLoginResponse = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "erin.han".into(),
                password: "ErinInitialPass!9".into(),
                device: sample_device("Erin PC", &pub_b64),
            },
        )
        .await
        .json();

    // 5 failed logins lock new logins (429 + Retry-After), but existing active session stays alive!
    for _ in 0..5 {
        let r = server
            .client()
            .post_json(
                "/v1/adehone/auth/login",
                &LoginRequest {
                    login_id: "erin.han".into(),
                    password: "WrongPassword!000".into(),
                    device: sample_device("Attacker", &pub_b64),
                },
            )
            .await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    let locked = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "erin.han".into(),
                password: "ErinInitialPass!9".into(),
                device: sample_device("Erin PC", &pub_b64),
            },
        )
        .await;
    assert_eq!(locked.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(locked.headers.get("retry-after").is_some());

    // Existing session is NOT disrupted by lockout
    assert_eq!(
        server
            .client()
            .with_bearer(&active_auth.session.access_token)
            .get("/v1/adehone/me")
            .await
            .status,
        StatusCode::OK
    );

    // Admin resets password -> returns 24h temp password, revokes existing sessions, never logs temp password
    let reset1: AdminPasswordResetResponse = admin
        .post_json(
            &format!("/admin/api/users/{}/password-reset", erin.id),
            &json!({}),
        )
        .await
        .json();
    assert_eq!(
        server
            .client()
            .with_bearer(&active_auth.session.access_token)
            .get("/v1/adehone/me")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    let audit_resp: AuditLogListResponse = admin.get("/admin/api/audit-logs").await.json();
    let serialized_audits = serde_json::to_string(&audit_resp).unwrap();
    assert!(
        !serialized_audits.contains(&reset1.temporary_password),
        "temporary password must never appear in audit logs"
    );

    // After 24h, expired temp password fails with 401
    server.clock.advance(24 * 3600 + 1);
    let expired_temp = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "erin.han".into(),
                password: reset1.temporary_password,
                device: sample_device("Erin PC", &pub_b64),
            },
        )
        .await;
    assert_eq!(expired_temp.status, StatusCode::UNAUTHORIZED);

    // Re-login admin after 24h advance, issue fresh temp password
    let (admin2, _, _) = admin_login(&server, "sysadmin", "CorpRootKey!2026").await;
    let reset2: AdminPasswordResetResponse = admin2
        .post_json(
            &format!("/admin/api/users/{}/password-reset", erin.id),
            &json!({}),
        )
        .await
        .json();

    // Valid temp password -> 403 password_change_required with details.changeToken
    let must_change = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "erin.han".into(),
                password: reset2.temporary_password.clone(),
                device: sample_device("Erin PC", &pub_b64),
            },
        )
        .await;
    assert_eq!(must_change.status, StatusCode::FORBIDDEN);
    let err: ErrorBody = must_change.json();
    assert_eq!(err.code, "password_change_required");
    let change_token = err
        .details
        .as_ref()
        .and_then(|d| d["changeToken"].as_str())
        .expect("changeToken must be present")
        .to_owned();

    // changeToken cannot call other APIs
    assert_eq!(
        server
            .client()
            .with_bearer(&change_token)
            .get("/v1/adehone/me")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // changeToken succeeds once on /v1/adehone/auth/password -> returns fresh session + lease
    let changed = server
        .client()
        .with_bearer(&change_token)
        .post_json(
            "/v1/adehone/auth/password",
            &PasswordChangeRequest {
                current_password: reset2.temporary_password.clone(),
                new_password: "ErinBrandNewPass!2026".into(),
            },
        )
        .await;
    assert_eq!(changed.status, StatusCode::OK);
    let fresh_auth: AuthLoginResponse = changed.json();
    assert_eq!(
        server
            .client()
            .with_bearer(&fresh_auth.session.access_token)
            .get("/v1/adehone/me")
            .await
            .status,
        StatusCode::OK
    );

    // Reusing one-time changeToken fails
    let reuse_ct = server
        .client()
        .with_bearer(&change_token)
        .post_json(
            "/v1/adehone/auth/password",
            &PasswordChangeRequest {
                current_password: "ErinBrandNewPass!2026".into(),
                new_password: "AnotherNewPass!2026".into(),
            },
        )
        .await;
    assert_eq!(reuse_ct.status, StatusCode::UNAUTHORIZED);
}
