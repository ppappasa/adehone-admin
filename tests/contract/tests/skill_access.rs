//! Per-user skill access permission and plaintext delivery (ADR-0011, `docs/content-sharing.md`
//! §3 "스킬 사용 권한", `docs/user-approval.md` §9).

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users,
};
use adehone_contract_tests::{TestClient, TestResponse, TestServer};
use adehone_skill_package::sha256_hex;
use http::StatusCode;
use serde_json::json;

const MARKER: &str = "ACCESS_GATE_PLAINTEXT_MARKER";

/// Publishes a skill as `client` and has the administrator approve it.
async fn publish(admin: &TestClient, client: &TestClient, name: &str) -> (String, String, Vec<u8>) {
    let res: SkillUploadReserveResponse = client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: name.into(),
                ..Default::default()
            },
        )
        .await
        .json();
    let archive = build_valid_bundle_archive(
        &res.skill_id,
        &res.version_id,
        name,
        &format!("#!/bin/sh\necho {MARKER}\n"),
    );
    let put = client
        .put_bytes(
            &format!("/v1/adehone/skills/uploads/{}/content", res.upload_id),
            archive.clone(),
        )
        .await;
    assert_eq!(put.status, StatusCode::NO_CONTENT);
    let fin = client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{}/finalize", res.upload_id),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: None,
            },
        )
        .await;
    assert_eq!(fin.status, StatusCode::OK);
    approve_version(admin, &res.skill_id, &res.version_id).await;
    (res.skill_id, res.version_id, archive)
}

async fn row(admin: &TestClient, login_id: &str) -> AdminUserListItemDto {
    let list: AdminUserListResponse = admin
        .get(&format!("/admin/api/users?q={login_id}"))
        .await
        .json();
    list.items
        .into_iter()
        .find(|u| u.login_id == login_id)
        .expect("user")
}

async fn detail(admin: &TestClient, user_id: &str) -> AdminUserDetailResponse {
    admin
        .get(&format!("/admin/api/users/{user_id}"))
        .await
        .json()
}

async fn set_access(
    admin: &TestClient,
    user_id: &str,
    version: i64,
    allowed: bool,
    reason: Option<&str>,
) -> TestResponse {
    admin
        .post_json(
            &format!("/admin/api/users/{user_id}/skill-access"),
            &AdminSkillAccessRequest {
                version,
                allowed,
                reason: reason.map(str::to_owned),
            },
        )
        .await
}

fn expect_error(resp: &TestResponse, status: StatusCode, code: &str, what: &str) {
    assert_eq!(
        resp.status,
        status,
        "{what}: {}",
        String::from_utf8_lossy(&resp.body)
    );
    assert_eq!(resp.json::<ErrorBody>().code, code, "{what}");
}

async fn audits(admin: &TestClient) -> Vec<AuditLogItemDto> {
    admin
        .get("/admin/api/audit-logs")
        .await
        .json::<AuditLogListResponse>()
        .items
}

async fn skill_access_steps(server: &TestServer, user_id: &str) -> i64 {
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM user_skill_access_history WHERE user_id = ?")
            .bind(user_id)
            .fetch_one(&server.db)
            .await
            .unwrap();
    count
}

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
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
    assert_eq!(resp.status, StatusCode::OK);
    let cookie = resp.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// TEST-SKILL-006: switching skill access off refuses every skill and skill share request of
/// that user with `skill_access_denied` and nothing else; switching it on restores them.
#[tokio::test]
async fn test_skill_006_permission_gates_every_skill_route_and_is_audited() {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);
    let (skill_id, version_id, archive) = publish(&admin, &alice_client, "corp.access-gate").await;
    let content_url = format!("/v1/adehone/skills/{skill_id}/versions/{version_id}/content");
    let share: SkillShareSummaryDto = alice_client
        .post_json(
            &format!("/v1/adehone/skills/{skill_id}/shares"),
            &SkillShareCreateRequest {
                pinned_version_id: Some(version_id.clone()),
                expires_in_hours: Some(24),
            },
        )
        .await
        .json();

    // Allowed by default, and the app can see it.
    let me: UserMeResponse = bob_client.get("/v1/adehone/me").await.json();
    assert!(me.skill_access);
    let bob_row = row(&admin, "bob.dev").await;
    assert!(bob_row.skill_access);
    let bob_detail = detail(&admin, &bob_row.id).await;
    assert!(bob_detail.skill_access);
    assert_eq!(bob_detail.skill_access_reason, None);
    assert_eq!(bob_client.get(&content_url).await.status, StatusCode::OK);

    // Switching it off needs a reason of 1 to 500 characters.
    for reason in [None, Some("   "), Some(&"가".repeat(501)[..])] {
        let resp = set_access(&admin, &bob_row.id, bob_row.version, false, reason).await;
        expect_error(&resp, StatusCode::BAD_REQUEST, "validation_error", "reason");
    }
    assert_eq!(row(&admin, "bob.dev").await.version, bob_row.version);
    let off = set_access(
        &admin,
        &bob_row.id,
        bob_row.version,
        false,
        Some("스킬 반출 의심"),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK);

    // Every skill and skill share request is refused, known or not, whatever the method.
    let refused = [
        bob_client.get("/v1/adehone/skills").await,
        bob_client.get("/v1/adehone/skills?mine=true").await,
        bob_client
            .get(&format!("/v1/adehone/skills/{skill_id}"))
            .await,
        bob_client.get("/v1/adehone/skills/does-not-exist").await,
        bob_client.get(&content_url).await,
        bob_client
            .get("/v1/adehone/skills/does-not-exist/versions/x/content")
            .await,
        bob_client
            .get(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await,
        bob_client
            .get("/v1/adehone/skill-shares/does-not-exist")
            .await,
        bob_client
            .post_json(
                "/v1/adehone/skills/uploads",
                &SkillUploadReserveRequest {
                    skill_id: None,
                    name: "corp.blocked-upload".into(),
                    ..Default::default()
                },
            )
            .await,
        bob_client
            .post_json(
                &format!("/v1/adehone/skills/{skill_id}/shares"),
                &SkillShareCreateRequest {
                    pinned_version_id: None,
                    expires_in_hours: None,
                },
            )
            .await,
        bob_client
            .post_json(
                &format!("/v1/adehone/skills/{skill_id}/versions/{version_id}/withdraw"),
                &json!({}),
            )
            .await,
        bob_client
            .post_json(
                &format!("/v1/adehone/skills/{skill_id}/deletion-requests"),
                &SkillDeletionRequestCreate {
                    reason: "cleanup".into(),
                },
            )
            .await,
        bob_client
            .delete(&format!(
                "/v1/adehone/skills/{skill_id}/deletion-requests/x"
            ))
            .await,
        bob_client
            .delete(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await,
        bob_client
            .put_bytes("/v1/adehone/skills/uploads/x/content", b"x".to_vec())
            .await,
        bob_client
            .post_json(
                "/v1/adehone/skills/uploads/x/finalize",
                &SkillUploadFinalizeRequest {
                    archive_sha256: "0".repeat(64),
                    compressed_bytes: 1,
                    release_notes: None,
                },
            )
            .await,
    ];
    for resp in &refused {
        expect_error(
            resp,
            StatusCode::FORBIDDEN,
            "skill_access_denied",
            "skill route",
        );
    }

    // Nothing else changes: the same session keeps working, artifacts stay open, others are unaffected.
    let me: UserMeResponse = bob_client.get("/v1/adehone/me").await.json();
    assert!(!me.skill_access);
    assert_eq!(
        bob_client.get("/v1/adehone/artifacts").await.status,
        StatusCode::OK
    );
    assert_eq!(alice_client.get(&content_url).await.status, StatusCode::OK);
    let relogin: AuthLoginResponse = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "bob.dev".into(),
                password: "BobSkillPass!2026".into(),
            },
        )
        .await
        .json();
    let relogin_me: UserMeResponse = server
        .client()
        .with_bearer(relogin.session.access_token)
        .get("/v1/adehone/me")
        .await
        .json();
    assert!(!relogin_me.skill_access);

    // The console shows the state, the reason and the time; the version moved by one.
    let bob_row_off = row(&admin, "bob.dev").await;
    assert!(!bob_row_off.skill_access);
    assert_eq!(bob_row_off.version, bob_row.version + 1);
    let bob_detail = detail(&admin, &bob_row.id).await;
    assert!(!bob_detail.skill_access);
    assert_eq!(
        bob_detail.skill_access_reason.as_deref(),
        Some("스킬 반출 의심")
    );
    assert!(bob_detail.skill_access_changed_at.is_some());

    // The change is audited with its reason.
    let log = audits(&admin).await;
    let entry = log
        .iter()
        .find(|a| a.action == "user.skill_access_revoke")
        .expect("revoke audited");
    assert_eq!(entry.target_id.as_deref(), Some(bob_row.id.as_str()));
    assert_eq!(entry.metadata.as_ref().unwrap()["reason"], "스킬 반출 의심");

    // Same state again, or an old version, is a conflict.
    let again = set_access(
        &admin,
        &bob_row.id,
        bob_row_off.version,
        false,
        Some("again"),
    )
    .await;
    expect_error(
        &again,
        StatusCode::CONFLICT,
        "invalid_status_transition",
        "same state",
    );
    let stale = set_access(&admin, &bob_row.id, bob_row.version, true, None).await;
    expect_error(
        &stale,
        StatusCode::CONFLICT,
        "version_conflict",
        "stale version",
    );

    // Switching it on needs no reason and restores everything at once.
    let on = set_access(&admin, &bob_row.id, bob_row_off.version, true, None).await;
    assert_eq!(on.status, StatusCode::OK);
    let bob_detail = detail(&admin, &bob_row.id).await;
    assert!(bob_detail.skill_access);
    assert_eq!(bob_detail.skill_access_reason, None);
    assert_eq!(bob_detail.skill_access_changed_at, None);
    let me_on: UserMeResponse = bob_client.get("/v1/adehone/me").await.json();
    assert!(me_on.skill_access);
    let delivered = bob_client.get(&content_url).await;
    assert_eq!(delivered.status, StatusCode::OK);
    assert_eq!(delivered.body.as_slice(), archive.as_slice());
    assert!(audits(&admin)
        .await
        .iter()
        .any(|a| a.action == "user.skill_access_grant"));
}

/// TEST-SKILL-007: who may change the permission, which accounts, that it survives revoke,
/// reinstate and password reset, and that a failing audit write changes nothing.
#[tokio::test]
async fn test_skill_007_permission_guards_persistence_and_atomic_audit() {
    let server = TestServer::spawn().await;
    let (admin, _alice, bob) = setup_admin_and_users(&server).await;
    let bob_client = server.client().with_bearer(&bob.session.access_token);
    let alice_row = row(&admin, "alice.dev").await;
    let bob_row = row(&admin, "bob.dev").await;

    // An administrator cannot change their own account.
    let own = row(&admin, "sysadmin").await;
    expect_error(
        &set_access(&admin, &own.id, own.version, false, Some("self")).await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
        "own account",
    );

    // Roles: a user administrator may change plain accounts; an auditor and plain users may not.
    sqlx::query("INSERT INTO admin_roles (user_id, role, granted_at) VALUES (?, 'USER_ADMIN', '2026-12-01T00:00:00Z')")
        .bind(&alice_row.id)
        .execute(&server.db)
        .await
        .unwrap();
    let alice_admin = console_login(&server, "alice.dev", "AliceSkillPass!26").await;
    assert_eq!(
        set_access(
            &alice_admin,
            &bob_row.id,
            bob_row.version,
            false,
            Some("확인 필요")
        )
        .await
        .status,
        StatusCode::OK
    );
    let bob_row = row(&admin, "bob.dev").await;
    assert!(!bob_row.skill_access);
    assert_eq!(
        set_access(&admin, &bob_row.id, bob_row.version, true, None)
            .await
            .status,
        StatusCode::OK
    );

    // A user administrator cannot change an account holding an admin role; a system administrator can.
    sqlx::query("INSERT INTO admin_roles (user_id, role, granted_at) VALUES (?, 'AUDITOR', '2026-12-01T00:00:00Z')")
        .bind(&bob_row.id)
        .execute(&server.db)
        .await
        .unwrap();
    let bob_row = row(&admin, "bob.dev").await;
    expect_error(
        &set_access(
            &alice_admin,
            &bob_row.id,
            bob_row.version,
            false,
            Some("권한 상승 시도"),
        )
        .await,
        StatusCode::FORBIDDEN,
        "privilege_escalation_forbidden",
        "admin role holder",
    );
    let bob_auditor = console_login(&server, "bob.dev", "BobSkillPass!2026").await;
    let alice_row = row(&admin, "alice.dev").await;
    expect_error(
        &set_access(
            &bob_auditor,
            &alice_row.id,
            alice_row.version,
            false,
            Some("감사자"),
        )
        .await,
        StatusCode::FORBIDDEN,
        "forbidden",
        "auditor",
    );
    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&bob_row.id)
        .execute(&server.db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&alice_row.id)
        .execute(&server.db)
        .await
        .unwrap();

    // The flag survives revoking, reinstating and a password reset, and cannot be changed while revoked.
    let alice_row = row(&admin, "alice.dev").await;
    assert_eq!(
        set_access(
            &admin,
            &alice_row.id,
            alice_row.version,
            false,
            Some("반출 의심")
        )
        .await
        .status,
        StatusCode::OK
    );
    let alice_row = row(&admin, "alice.dev").await;
    let revoke = admin
        .post_json(
            &format!("/admin/api/users/{}/revoke", alice_row.id),
            &AdminStateTransitionRequest {
                version: alice_row.version,
                reason: Some("참여 종료".into()),
            },
        )
        .await;
    assert_eq!(revoke.status, StatusCode::OK);
    let alice_row = row(&admin, "alice.dev").await;
    expect_error(
        &set_access(&admin, &alice_row.id, alice_row.version, true, None).await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
        "revoked account",
    );
    let reinstate = admin
        .post_json(
            &format!("/admin/api/users/{}/reinstate", alice_row.id),
            &AdminStateTransitionRequest {
                version: alice_row.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(reinstate.status, StatusCode::OK);
    assert!(!detail(&admin, &alice_row.id).await.skill_access);
    let reset = admin
        .post_json(
            &format!("/admin/api/users/{}/password-reset", alice_row.id),
            &json!({}),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    let after = detail(&admin, &alice_row.id).await;
    assert!(!after.skill_access);
    assert_eq!(after.skill_access_reason.as_deref(), Some("반출 의심"));

    // A failing audit write changes nothing.
    sqlx::query(
        "CREATE TRIGGER deny_skill_access_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action LIKE 'user.skill_access_%' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&server.db)
    .await
    .unwrap();
    let bob_row = row(&admin, "bob.dev").await;
    let history_before = skill_access_steps(&server, &bob_row.id).await;
    let failed = set_access(
        &admin,
        &bob_row.id,
        bob_row.version,
        false,
        Some("감사 실패"),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    sqlx::query("DROP TRIGGER deny_skill_access_audit")
        .execute(&server.db)
        .await
        .unwrap();
    let unchanged = row(&admin, "bob.dev").await;
    assert!(unchanged.skill_access);
    assert_eq!(unchanged.version, bob_row.version);
    assert_eq!(
        skill_access_steps(&server, &bob_row.id).await,
        history_before,
        "a failing audit write leaves no history step"
    );
    assert_eq!(
        bob_client.get("/v1/adehone/skills").await.status,
        StatusCode::OK
    );
}

/// TEST-SKILL-008: a download is audited before any plaintext is returned, and the audit names
/// the downloader and the size but never the content.
#[tokio::test]
async fn test_skill_008_download_is_audited_before_plaintext_is_returned() {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);
    let (skill_id, version_id, archive) = publish(&admin, &alice_client, "corp.audited").await;
    let content_url = format!("/v1/adehone/skills/{skill_id}/versions/{version_id}/content");

    sqlx::query(
        "CREATE TRIGGER deny_download_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action = 'skill.download' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&server.db)
    .await
    .unwrap();
    let refused = bob_client.get(&content_url).await;
    assert_eq!(refused.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!String::from_utf8_lossy(&refused.body).contains(MARKER));
    assert!(refused.body.len() < archive.len());
    sqlx::query("DROP TRIGGER deny_download_audit")
        .execute(&server.db)
        .await
        .unwrap();

    let delivered = bob_client.get(&content_url).await;
    assert_eq!(delivered.status, StatusCode::OK);
    assert_eq!(delivered.body.as_slice(), archive.as_slice());
    let log = audits(&admin).await;
    let download = log
        .iter()
        .find(|a| a.action == "skill.download")
        .expect("download audited");
    assert_eq!(download.actor_id.as_deref(), Some(bob.id.as_str()));
    assert_eq!(download.target_id.as_deref(), Some(version_id.as_str()));
    let meta = download.metadata.as_ref().unwrap();
    assert_eq!(meta["skillId"], skill_id);
    assert_eq!(meta["bytes"], archive.len());
    assert!(!serde_json::to_string(&log).unwrap().contains(MARKER));
}

/// TEST-SKILL-009: switching skill access off and on appears in the decision history list and in
/// the account's timeline next to its status steps, and goes with the rest of the account's
/// history when a system administrator deletes it.
#[tokio::test]
async fn test_skill_009_skill_access_switches_appear_in_decision_history() {
    let server = TestServer::spawn().await;
    let (admin, _alice, _bob) = setup_admin_and_users(&server).await;
    let bob_row = row(&admin, "bob.dev").await;

    let off = set_access(
        &admin,
        &bob_row.id,
        bob_row.version,
        false,
        Some("  반출 의심  "),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK);
    let on = set_access(&admin, &bob_row.id, bob_row.version + 1, true, None).await;
    assert_eq!(on.status, StatusCode::OK);

    // The list holds both switches as administrator decisions on the user.
    let list: ApprovalHistoryListResponse = admin
        .get("/admin/api/approvals/history?targetType=user&action=SKILL_ACCESS_REVOKED")
        .await
        .json();
    assert_eq!(list.items.len(), 1, "{:?}", list.items);
    let revoked = &list.items[0];
    assert_eq!(revoked.target_id, bob_row.id);
    assert_eq!(revoked.target_login_id.as_deref(), Some("bob.dev"));
    assert_eq!(revoked.action, ApiApprovalAction::SkillAccessRevoked);
    assert_eq!(revoked.reason.as_deref(), Some("반출 의심"));
    assert_eq!(revoked.actor_login_id.as_deref(), Some("sysadmin"));
    let all: ApprovalHistoryListResponse = admin
        .get("/admin/api/approvals/history?targetType=user")
        .await
        .json();
    let granted = all
        .items
        .iter()
        .find(|i| i.action == ApiApprovalAction::SkillAccessGranted)
        .expect("grant listed");
    assert_eq!(granted.target_id, bob_row.id);
    assert_eq!(granted.reason, None);

    // The timeline shows them after the approval, oldest first.
    let flow: ApprovalHistoryDetailResponse = admin
        .get(&format!("/admin/api/approvals/history/user/{}", bob_row.id))
        .await
        .json();
    let actions: Vec<_> = flow.entries.iter().map(|e| e.action).collect();
    let approved = actions
        .iter()
        .position(|a| *a == ApiApprovalAction::Approved)
        .expect("approval step");
    assert_eq!(
        &actions[approved + 1..],
        &[
            ApiApprovalAction::SkillAccessRevoked,
            ApiApprovalAction::SkillAccessGranted
        ],
        "{actions:?}"
    );
    assert_eq!(
        flow.entries[approved + 1].reason.as_deref(),
        Some("반출 의심")
    );

    // Deleting the account's decision history removes the switches too; the audit log stays.
    let reauth = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: "CorpRootKey!2026".into(),
            },
        )
        .await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT);
    let deleted = admin
        .delete_json(
            &format!("/admin/api/approvals/history/user/{}", bob_row.id),
            &ApprovalHistoryDeleteRequest {
                version: flow.version,
                reason: "보존 기간 경과".into(),
            },
        )
        .await;
    assert_eq!(
        deleted.status,
        StatusCode::NO_CONTENT,
        "{}",
        String::from_utf8_lossy(&deleted.body)
    );
    let after: ApprovalHistoryDetailResponse = admin
        .get(&format!("/admin/api/approvals/history/user/{}", bob_row.id))
        .await
        .json();
    assert!(after.entries.is_empty(), "{:?}", after.entries);
    let switches = audits(&admin)
        .await
        .into_iter()
        .filter(|a| a.action.starts_with("user.skill_access_"))
        .count();
    assert_eq!(switches, 2);
}
