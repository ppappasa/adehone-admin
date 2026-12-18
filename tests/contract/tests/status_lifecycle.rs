//! Active / inactive / removed states, automatic deactivation and activation requests
//! (issue #88, ADR-0047).

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_skill_package::sha256_hex;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const ALICE_PASSWORD: &str = "AliceSkillPass!26";
const BOB_PASSWORD: &str = "BobSkillPass!2026";
const DAY: i64 = 86_400;

async fn world() -> (TestServer, TestClient, ActiveUser, ActiveUser) {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    (server, admin, alice, bob)
}

/// The server's hourly pass over unused accounts.
async fn sweep(server: &TestServer) {
    server.run_inactivity_sweep().await;
}

/// Moves the clock, keeping the system administrator recently used so that the console client
/// created afterwards works.
async fn pass_days(server: &TestServer, days: i64) -> TestClient {
    server.clock.advance(days * DAY);
    console_login(server, "sysadmin", ADMIN_PASSWORD).await
}

async fn app_login_response(server: &TestServer, login_id: &str, password: &str) -> TestResponse {
    server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: login_id.into(),
                password: password.into(),
                device_id: None,
            },
        )
        .await
}

async fn console_login_response(
    server: &TestServer,
    login_id: &str,
    password: &str,
) -> TestResponse {
    server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: password.into(),
            },
        )
        .await
}

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = console_login_response(server, login_id, password).await;
    expect(&resp, StatusCode::OK);
    let cookie = resp.extract_cookie_pair().expect("admin cookie");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

#[track_caller]
fn expect(resp: &TestResponse, status: StatusCode) {
    assert_eq!(
        resp.status,
        status,
        "{}",
        String::from_utf8_lossy(&resp.body)
    );
}

#[track_caller]
fn expect_code(resp: &TestResponse, status: StatusCode, code: &str) -> ErrorBody {
    expect(resp, status);
    let body: ErrorBody = resp.json();
    assert_eq!(body.code, code);
    body
}

async fn user_detail(admin: &TestClient, user_id: &str) -> AdminUserDetailResponse {
    let resp = admin.get(&format!("/admin/api/users/{user_id}")).await;
    expect(&resp, StatusCode::OK);
    resp.json()
}

async fn request_reactivation(server: &TestServer, login_id: &str, password: &str) -> TestResponse {
    server
        .client()
        .post_json(
            "/v1/synapse-lab/reactivation-requests",
            &ReactivationRequestCreate {
                login_id: login_id.into(),
                password: password.into(),
                reason: "Back from a long assignment".into(),
            },
        )
        .await
}

async fn reactivation_requests(admin: &TestClient) -> AdminReactivationRequestListResponse {
    let resp = admin.get("/admin/api/users/reactivation-requests").await;
    expect(&resp, StatusCode::OK);
    resp.json()
}

async fn decide_reactivation(
    admin: &TestClient,
    request: &AdminReactivationRequestDto,
    decision: &str,
    reason: Option<&str>,
) -> TestResponse {
    admin
        .post_json(
            &format!(
                "/admin/api/users/reactivation-requests/{}/{decision}",
                request.id
            ),
            &AdminReactivationDecision {
                version: request.version,
                reason: reason.map(str::to_owned),
            },
        )
        .await
}

async fn create_group(admin: &TestClient, name: &str, leader: Option<&str>) -> GroupDetailResponse {
    let resp = admin
        .post_json(
            "/admin/api/groups",
            &GroupCreateRequest {
                name: name.into(),
                description: None,
                leader_user_id: leader.map(str::to_owned),
            },
        )
        .await;
    expect(&resp, StatusCode::CREATED);
    resp.json()
}

async fn add_member(admin: &TestClient, group_id: &str, user_id: &str) {
    let resp = admin
        .post_json(
            &format!("/admin/api/groups/{group_id}/members"),
            &GroupMemberAddRequest {
                user_id: user_id.into(),
            },
        )
        .await;
    expect(&resp, StatusCode::OK);
}

fn bearer(server: &TestServer, user: &ActiveUser) -> TestClient {
    server
        .client()
        .with_bearer(user.session.access_token.clone())
}

/// Publishes `name` as `user` and has the administrator approve it.
async fn publish_skill(
    server: &TestServer,
    admin: &TestClient,
    user: &ActiveUser,
    name: &str,
) -> (String, String) {
    let client = bearer(server, user);
    let reserve = client
        .post_json(
            "/v1/synapse-lab/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: name.into(),
                base_version_id: None,
                contribution_policy: None,
                target_scope: None,
                target_group_ids: None,
            },
        )
        .await;
    expect(&reserve, StatusCode::CREATED);
    let reserved: SkillUploadReserveResponse = reserve.json();
    let archive = build_valid_bundle_archive(
        &reserved.skill_id,
        &reserved.version_id,
        name,
        "#!/bin/sh\necho ok\n",
    );
    let put = client
        .put_bytes(
            &format!(
                "/v1/synapse-lab/skills/uploads/{}/content",
                reserved.upload_id
            ),
            archive.clone(),
        )
        .await;
    expect(&put, StatusCode::NO_CONTENT);
    let fin = client
        .post_json(
            &format!(
                "/v1/synapse-lab/skills/uploads/{}/finalize",
                reserved.upload_id
            ),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: None,
            },
        )
        .await;
    expect(&fin, StatusCode::OK);
    approve_version(admin, &reserved.skill_id, &reserved.version_id).await;
    (reserved.skill_id, reserved.version_id)
}

/// TEST-LIFE-001: an account unused past the period becomes inactive, is told so only after the
/// password matched, asks to be activated, and works again once approved.
#[tokio::test]
async fn test_life_001_unused_account_is_deactivated_and_reactivated_on_request() {
    let (server, _, alice, _) = world().await;
    let admin = pass_days(&server, 31).await;
    sweep(&server).await;

    let detail = user_detail(&admin, &alice.id).await;
    assert_eq!(detail.status, ApiUserStatus::Revoked);
    assert_eq!(detail.revoked_reason, Some(ApiRevokedReason::Inactivity));

    expect_code(
        &app_login_response(&server, "alice.dev", "WrongPassword!26").await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    let dormant = expect_code(
        &app_login_response(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::FORBIDDEN,
        "account_dormant",
    );
    assert_eq!(dormant.details.unwrap()["requestPending"], false);
    expect_code(
        &console_login_response(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::FORBIDDEN,
        "account_dormant",
    );
    assert!(!bearer(&server, &alice)
        .get("/v1/synapse-lab/me")
        .await
        .status
        .is_success());

    let accepted = request_reactivation(&server, "alice.dev", ALICE_PASSWORD).await;
    expect(&accepted, StatusCode::ACCEPTED);
    expect_code(
        &request_reactivation(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::CONFLICT,
        "reactivation_request_pending",
    );
    let dormant = expect_code(
        &app_login_response(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::FORBIDDEN,
        "account_dormant",
    );
    assert_eq!(dormant.details.unwrap()["requestPending"], true);

    let pending = reactivation_requests(&admin).await;
    assert_eq!(pending.total, 1);
    assert_eq!(pending.items[0].user_id, alice.id);
    expect(
        &decide_reactivation(&admin, &pending.items[0], "approve", None).await,
        StatusCode::NO_CONTENT,
    );
    expect_code(
        &decide_reactivation(&admin, &pending.items[0], "approve", None).await,
        StatusCode::CONFLICT,
        "reactivation_request_closed",
    );
    expect(
        &app_login_response(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::OK,
    );
    // The period starts over.
    sweep(&server).await;
    assert_eq!(
        user_detail(&admin, &alice.id).await.status,
        ApiUserStatus::Active
    );

    let history: ApprovalHistoryDetailResponse = admin
        .get(&format!("/admin/api/approvals/history/user/{}", alice.id))
        .await
        .json();
    let actions: Vec<ApiApprovalAction> = history.entries.iter().map(|e| e.action).collect();
    for action in [
        ApiApprovalAction::AutoDeactivated,
        ApiApprovalAction::ReactivationRequested,
    ] {
        assert!(actions.contains(&action), "{action:?} in {actions:?}");
    }
    let (audited,): (i64,) = sqlx::query_as(
        r#"SELECT COUNT(DISTINCT action) FROM audit_logs WHERE target_id = ? AND action IN
           ('user.auto_deactivate', 'user.reactivation_request', 'user.reactivation_approve')"#,
    )
    .bind(&alice.id)
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!(audited, 3);
}

/// TEST-LIFE-002: a rejection reason is shown at the next sign-in, and an account an
/// administrator made inactive has no activation request.
#[tokio::test]
async fn test_life_002_rejection_and_administrator_deactivation() {
    let (server, _, _, bob) = world().await;
    let admin = pass_days(&server, 31).await;
    sweep(&server).await;

    expect(
        &request_reactivation(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::ACCEPTED,
    );
    let pending = reactivation_requests(&admin).await;
    expect_code(
        &decide_reactivation(&admin, &pending.items[0], "reject", None).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    expect(
        &decide_reactivation(
            &admin,
            &pending.items[0],
            "reject",
            Some("Ask your manager"),
        )
        .await,
        StatusCode::NO_CONTENT,
    );
    let dormant = expect_code(
        &app_login_response(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::FORBIDDEN,
        "account_dormant",
    );
    let details = dormant.details.unwrap();
    assert_eq!(details["requestPending"], false);
    assert_eq!(details["rejectionReason"], "Ask your manager");

    // An administrator reinstates bob and then makes them inactive by hand.
    let bob_detail = user_detail(&admin, &bob.id).await;
    let activated = admin
        .post_json(
            &format!("/admin/api/users/{}/reinstate", bob.id),
            &AdminStateTransitionRequest {
                version: bob_detail.version,
                reason: Some("Returned".into()),
            },
        )
        .await;
    expect(&activated, StatusCode::OK);
    let bob_detail = user_detail(&admin, &bob.id).await;
    assert_eq!(bob_detail.revoked_reason, None);
    let revoked = admin
        .post_json(
            &format!("/admin/api/users/{}/revoke", bob.id),
            &AdminStateTransitionRequest {
                version: bob_detail.version,
                reason: Some("Left the project".into()),
            },
        )
        .await;
    expect(&revoked, StatusCode::OK);
    assert_eq!(
        user_detail(&admin, &bob.id).await.revoked_reason,
        Some(ApiRevokedReason::Admin)
    );
    expect_code(
        &app_login_response(&server, "bob.dev", BOB_PASSWORD).await,
        StatusCode::FORBIDDEN,
        "account_revoked",
    );
    expect_code(
        &request_reactivation(&server, "bob.dev", BOB_PASSWORD).await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );
}

/// TEST-LIFE-003: token refresh counts as use; the last system administrator and group leaders
/// are never made inactive.
#[tokio::test]
async fn test_life_003_use_and_exemptions_keep_accounts_active() {
    let (server, admin, alice, bob) = world().await;
    create_group(&admin, "Platform", Some(&bob.id)).await;

    server.clock.advance(20 * DAY);
    let refreshed = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/refresh",
            &RefreshRequest {
                refresh_token: alice.session.refresh_token.clone(),
                device_id: None,
            },
        )
        .await;
    expect(&refreshed, StatusCode::OK);

    let admin = pass_days(&server, 20).await;
    sweep(&server).await;
    for id in [&alice.id, &bob.id] {
        assert_eq!(user_detail(&admin, id).await.status, ApiUserStatus::Active);
    }

    server.clock.advance(400 * DAY);
    sweep(&server).await;
    // Signing in is still possible for the only system administrator.
    let admin = console_login(&server, "sysadmin", ADMIN_PASSWORD).await;
    assert_eq!(
        user_detail(&admin, &alice.id).await.status,
        ApiUserStatus::Revoked
    );
    assert_eq!(
        user_detail(&admin, &bob.id).await.status,
        ApiUserStatus::Active
    );
}

/// TEST-LIFE-004: a group leader decides the activation requests of their own members only.
#[tokio::test]
async fn test_life_004_group_leader_scope() {
    let (server, admin, alice, bob) = world().await;
    let group = create_group(&admin, "Platform", Some(&bob.id)).await;
    add_member(&admin, &group.group.id, &alice.id).await;
    let other = create_group(&admin, "Design", None).await;
    add_member(&admin, &other.group.id, &alice.id).await;

    server.clock.advance(31 * DAY);
    sweep(&server).await;
    expect(
        &request_reactivation(&server, "alice.dev", ALICE_PASSWORD).await,
        StatusCode::ACCEPTED,
    );

    let leader = console_login(&server, "bob.dev", BOB_PASSWORD).await;
    let pending = reactivation_requests(&leader).await;
    assert_eq!(pending.total, 1);

    // Once alice is only in a group bob does not lead, the request is unknown to bob.
    sqlx::query("DELETE FROM group_members WHERE group_id = ? AND user_id = ?")
        .bind(&group.group.id)
        .bind(&alice.id)
        .execute(&server.db)
        .await
        .unwrap();
    assert_eq!(reactivation_requests(&leader).await.total, 0);
    expect(
        &decide_reactivation(&leader, &pending.items[0], "approve", None).await,
        StatusCode::NOT_FOUND,
    );

    sqlx::query("INSERT INTO group_members (group_id, user_id, added_at) VALUES (?, ?, ?)")
        .bind(&group.group.id)
        .bind(&alice.id)
        .bind("2026-12-01T00:00:00Z")
        .execute(&server.db)
        .await
        .unwrap();
    expect(
        &decide_reactivation(&leader, &pending.items[0], "approve", None).await,
        StatusCode::NO_CONTENT,
    );
}

/// TEST-LIFE-005: the period is one of four values, changed by a system administrator with a
/// reason and a recent password check, and applies to existing accounts.
#[tokio::test]
async fn test_life_005_inactivity_settings() {
    let (server, admin, alice, _) = world().await;
    let current: InactivitySettingsDto = admin.get("/admin/api/settings/inactivity").await.json();
    assert_eq!(current.days, 30);

    let update = |version: i64, days: u32, reason: &str| InactivitySettingsUpdateRequest {
        version,
        days,
        reason: reason.into(),
    };
    // Past the recent-password window.
    server.clock.advance(3_600);
    let admin_client = console_login(&server, "sysadmin", ADMIN_PASSWORD).await;
    server.clock.advance(20 * 60);
    let stale = admin_client
        .put_json(
            "/admin/api/settings/inactivity",
            &update(current.version, 15, "Tighten"),
        )
        .await;
    assert_eq!(stale.status, StatusCode::FORBIDDEN);
    expect(
        &admin_client
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let invalid = admin_client
        .put_json(
            "/admin/api/settings/inactivity",
            &update(current.version, 45, "Tighten"),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    let no_reason = admin_client
        .put_json(
            "/admin/api/settings/inactivity",
            &update(current.version, 15, " "),
        )
        .await;
    assert_eq!(no_reason.status, StatusCode::BAD_REQUEST);
    let saved = admin_client
        .put_json(
            "/admin/api/settings/inactivity",
            &update(current.version, 15, "Tighten"),
        )
        .await;
    expect(&saved, StatusCode::OK);
    assert_eq!(saved.json::<InactivitySettingsDto>().days, 15);
    let conflict = admin_client
        .put_json(
            "/admin/api/settings/inactivity",
            &update(current.version, 60, "Again"),
        )
        .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);

    let admin = pass_days(&server, 16).await;
    sweep(&server).await;
    assert_eq!(
        user_detail(&admin, &alice.id).await.status,
        ApiUserStatus::Revoked
    );
}

/// TEST-LIFE-006: an inactive skill takes no new installs, stays usable by whoever already has
/// it, and returns when activated.
#[tokio::test]
async fn test_life_006_inactive_skill_blocks_new_installs_only() {
    let (server, admin, alice, bob) = world().await;
    let (skill_id, version_id) = publish_skill(&server, &admin, &alice, "lint-helper").await;
    let content = format!("/v1/synapse-lab/skills/{skill_id}/versions/{version_id}/content");

    let detail: AdminSkillDetailResponse = admin
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .json();
    let state = |version: i64, reason: &str| AdminEntityStateRequest {
        version,
        reason: reason.into(),
    };
    expect(
        &admin
            .post_json(
                &format!("/admin/api/skills/{skill_id}/disable"),
                &state(detail.skill.version, "Under review"),
            )
            .await,
        StatusCode::NO_CONTENT,
    );

    let catalog: SkillListResponse = bearer(&server, &bob)
        .get("/v1/synapse-lab/skills")
        .await
        .json();
    assert!(catalog.items.iter().all(|s| s.id != skill_id));
    expect(
        &bearer(&server, &bob)
            .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
            .await,
        StatusCode::NOT_FOUND,
    );
    assert!(!bearer(&server, &bob)
        .get(&content)
        .await
        .status
        .is_success());
    // The owner holds it.
    expect(&bearer(&server, &alice).get(&content).await, StatusCode::OK);
    let status: SkillStatusResponse = bearer(&server, &bob)
        .post_json(
            "/v1/synapse-lab/skills/status",
            &SkillStatusRequest {
                items: vec![SkillStatusQueryItem {
                    skill_id: skill_id.clone(),
                    version_id: version_id.clone(),
                }],
            },
        )
        .await
        .json();
    assert_eq!(status.items[0].skill_state, ApiSkillState::Disabled);

    let detail: AdminSkillDetailResponse = admin
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .json();
    expect(
        &admin
            .post_json(
                &format!("/admin/api/skills/{skill_id}/enable"),
                &state(detail.skill.version, "Reviewed"),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    expect(&bearer(&server, &bob).get(&content).await, StatusCode::OK);
}

/// TEST-LIFE-007: an inactive group is not offered at sign-up and its leader has no role, while
/// members and leader are kept and come back on activation.
#[tokio::test]
async fn test_life_007_inactive_group() {
    let (server, admin, alice, bob) = world().await;
    let group = create_group(&admin, "Platform", Some(&bob.id)).await;
    add_member(&admin, &group.group.id, &alice.id).await;
    let detail: GroupDetailResponse = admin
        .get(&format!("/admin/api/groups/{}", group.group.id))
        .await
        .json();

    let disabled = admin
        .post_json(
            &format!("/admin/api/groups/{}/disable", group.group.id),
            &AdminEntityStateRequest {
                version: detail.group.version,
                reason: "Reorganisation".into(),
            },
        )
        .await;
    expect(&disabled, StatusCode::OK);
    let disabled: GroupDetailResponse = disabled.json();
    assert_eq!(disabled.group.status, ApiGroupStatus::Disabled);
    assert_eq!(disabled.group.member_count, 2);

    let form: serde_json::Value = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    assert!(!form.to_string().contains(&group.group.id));
    let listed: GroupListResponse = admin.get("/admin/api/groups?status=disabled").await.json();
    assert_eq!(listed.total, 1);
    let stopped = console_login_response(&server, "bob.dev", BOB_PASSWORD).await;
    expect(&stopped, StatusCode::OK);
    assert!(stopped.json::<AdminMeResponse>().leader_groups.is_empty());

    let enabled = admin
        .post_json(
            &format!("/admin/api/groups/{}/enable", group.group.id),
            &json!({ "version": disabled.group.version, "reason": "Back" }),
        )
        .await;
    expect(&enabled, StatusCode::OK);
    let restored = console_login_response(&server, "bob.dev", BOB_PASSWORD).await;
    expect(&restored, StatusCode::OK);
    assert_eq!(restored.json::<AdminMeResponse>().leader_groups.len(), 1);
}
