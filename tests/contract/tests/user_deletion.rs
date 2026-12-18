//! Account deletion requests: the account holder asks, a system administrator decides
//! (`docs/user-approval.md` 4, 6, 9; ADR-0027).

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{setup_admin_and_users, ActiveUser};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const ME_REQUEST: &str = "/v1/synapse-lab/me/deletion-request";
const QUEUE: &str = "/admin/api/approvals/user-deletions";
const SUMMARY: &str = "/admin/api/approvals/summary";
const HISTORY: &str = "/admin/api/approvals/history";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    alice_id: String,
    bob_id: String,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser {
        session: a,
        id: alice_id,
    } = alice;
    let ActiveUser { id: bob_id, .. } = bob;
    World {
        alice: server.client().with_bearer(a.access_token),
        alice_id,
        bob_id,
        server,
        admin,
    }
}

#[track_caller]
fn expect(resp: TestResponse, status: StatusCode) -> TestResponse {
    assert_eq!(
        resp.status,
        status,
        "body: {}",
        String::from_utf8_lossy(&resp.body)
    );
    resp
}

#[track_caller]
fn refused(resp: TestResponse, status: StatusCode, code: &str) {
    assert_eq!(expect(resp, status).json::<ErrorBody>().code, code);
}

async fn reauth(admin: &TestClient) {
    expect(
        admin
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
}

async fn ask(client: &TestClient, reason: &str) -> UserDeletionRequestDto {
    expect(
        client
            .post_json(
                ME_REQUEST,
                &UserDeletionRequestCreate {
                    reason: reason.into(),
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json::<UserDeletionRequestResponse>()
    .request
}

async fn own(client: &TestClient) -> Option<UserDeletionRequestDto> {
    expect(client.get(ME_REQUEST).await, StatusCode::OK)
        .json::<UserDeletionRequestStateResponse>()
        .request
}

async fn queue(admin: &TestClient) -> AdminUserDeletionRequestListResponse {
    expect(admin.get(QUEUE).await, StatusCode::OK).json()
}

async fn summary(admin: &TestClient) -> ApprovalSummaryResponse {
    expect(admin.get(SUMMARY).await, StatusCode::OK).json()
}

fn decision(version: i64, reason: Option<&str>) -> AdminStateTransitionRequest {
    AdminStateTransitionRequest {
        version,
        reason: reason.map(str::to_owned),
    }
}

fn approval(version: i64, disposition: AssetDisposition) -> AdminUserDeletionApproveRequest {
    AdminUserDeletionApproveRequest {
        version,
        reason: None,
        asset_disposition: disposition,
        transfer_to_user_id: None,
    }
}

fn approve_path(user_id: &str, request_id: &str) -> String {
    format!("/admin/api/users/{user_id}/deletion-requests/{request_id}/approve")
}

fn reject_path(user_id: &str, request_id: &str) -> String {
    format!("/admin/api/users/{user_id}/deletion-requests/{request_id}/reject")
}

async fn timeline(admin: &TestClient, user_id: &str) -> Vec<ApiApprovalAction> {
    expect(
        admin.get(&format!("{HISTORY}/user/{user_id}")).await,
        StatusCode::OK,
    )
    .json::<ApprovalHistoryDetailResponse>()
    .entries
    .into_iter()
    .map(|e| e.action)
    .collect()
}

async fn user_row(admin: &TestClient, login_id: &str) -> AdminUserListItemDto {
    let list: AdminUserListResponse = admin
        .get(&format!("/admin/api/users?q={login_id}"))
        .await
        .json();
    list.items
        .into_iter()
        .find(|u| u.login_id == login_id)
        .expect("user exists")
}

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = expect(
        server
            .client()
            .post_json(
                "/admin/api/auth/login",
                &AdminLoginRequest {
                    login_id: login_id.into(),
                    password: password.into(),
                },
            )
            .await,
        StatusCode::OK,
    );
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// TEST-UDR-001: an `ACTIVE` account holder asks with a mandatory reason, one request at a time,
/// keeps using the account meanwhile, and only system administrators see and count the queue.
#[tokio::test]
async fn test_udr_001_request_queue_and_count() {
    let w = world().await;
    assert_eq!(summary(&w.admin).await.pending_user_deletions, Some(0));
    assert!(own(&w.alice).await.is_none());

    refused(
        w.alice
            .post_json(ME_REQUEST, &json!({ "reason": "   " }))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.alice
            .post_json(ME_REQUEST, &json!({ "reason": "x".repeat(501) }))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    let request = ask(&w.alice, "  Leaving the company  ").await;
    assert_eq!(request.status, ApiDeletionRequestStatus::Pending);
    assert_eq!(request.reason, "Leaving the company");
    refused(
        w.alice
            .post_json(
                ME_REQUEST,
                &UserDeletionRequestCreate {
                    reason: "again".into(),
                },
            )
            .await,
        StatusCode::CONFLICT,
        "deletion_request_pending",
    );
    assert_eq!(own(&w.alice).await.unwrap().id, request.id);

    // The account stays in use while the request waits.
    expect(w.alice.get("/v1/synapse-lab/me").await, StatusCode::OK);

    let listed = queue(&w.admin).await;
    assert_eq!(listed.total, 1);
    let item = &listed.items[0];
    assert_eq!(item.id, request.id);
    assert_eq!(item.user_id, w.alice_id);
    assert_eq!(item.login_id, "alice.dev");
    assert_eq!(item.user_status, ApiUserStatus::Active);
    assert_eq!(item.reason, "Leaving the company");
    assert_eq!((item.owned_skill_count, item.owned_artifact_count), (0, 0));
    assert_eq!(summary(&w.admin).await.pending_user_deletions, Some(1));
    assert_eq!(
        expect(w.admin.get(&format!("{QUEUE}?q=ALI")).await, StatusCode::OK)
            .json::<AdminUserDeletionRequestListResponse>()
            .total,
        1
    );
    assert_eq!(
        expect(
            w.admin.get(&format!("{QUEUE}?q=bob.dev")).await,
            StatusCode::OK
        )
        .json::<AdminUserDeletionRequestListResponse>()
        .total,
        0
    );

    // An app token never opens the admin queue.
    refused(
        w.alice.get(QUEUE).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );

    // A user administrator decides signups but not deletions.
    reauth(&w.admin).await;
    let bob = user_row(&w.admin, "bob.dev").await;
    expect(
        w.admin
            .put_json(
                &format!("/admin/api/users/{}/roles", bob.id),
                &json!({ "version": bob.version, "roles": [ApiAdminRole::UserAdmin] }),
            )
            .await,
        StatusCode::OK,
    );
    let user_admin = console_login(&w.server, "bob.dev", "BobSkillPass!2026").await;
    refused(
        user_admin.get(QUEUE).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    let counts = summary(&user_admin).await;
    assert!(counts.pending_users.is_some());
    assert_eq!(counts.pending_user_deletions, None);
    refused(
        user_admin
            .post_json(
                &reject_path(&w.alice_id, &request.id),
                &decision(item.version, Some("no")),
            )
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

/// TEST-UDR-002: the account holder withdraws a pending request once, and may ask again after.
#[tokio::test]
async fn test_udr_002_withdraw() {
    let w = world().await;
    let request = ask(&w.alice, "Changed teams").await;
    let path = format!("{ME_REQUEST}/{}", request.id);
    expect(w.alice.delete(&path).await, StatusCode::NO_CONTENT);
    refused(
        w.alice.delete(&path).await,
        StatusCode::CONFLICT,
        "deletion_request_closed",
    );
    refused(
        w.alice.delete(&format!("{ME_REQUEST}/udr_unknown")).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    let withdrawn = own(&w.alice).await.unwrap();
    assert_eq!(withdrawn.status, ApiDeletionRequestStatus::Withdrawn);
    assert!(withdrawn.closed_at.is_some());
    assert_eq!(queue(&w.admin).await.total, 0);
    assert_eq!(summary(&w.admin).await.pending_user_deletions, Some(0));

    refused(
        w.admin
            .post_json(
                &reject_path(&w.alice_id, &request.id),
                &decision(2, Some("late")),
            )
            .await,
        StatusCode::CONFLICT,
        "deletion_request_closed",
    );

    w.server.clock.advance(1);
    let again = ask(&w.alice, "Changed teams after all").await;
    assert_ne!(again.id, request.id);
    let steps = timeline(&w.admin, &w.alice_id).await;
    assert!(steps.ends_with(&[
        ApiApprovalAction::DeleteRequested,
        ApiApprovalAction::DeleteRequestWithdrawn,
        ApiApprovalAction::DeleteRequested,
    ]));
}

/// TEST-UDR-003: a rejection needs a reason, keeps the account, tells the holder why, and shows
/// in the decision history.
#[tokio::test]
async fn test_udr_003_reject() {
    let w = world().await;
    let request = ask(&w.alice, "Please remove me").await;
    let item = queue(&w.admin).await.items.remove(0);
    refused(
        w.admin
            .post_json(
                &reject_path(&w.alice_id, &request.id),
                &decision(item.version, None),
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                &reject_path(&w.alice_id, &request.id),
                &decision(item.version + 1, Some("stale")),
            )
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    w.server.clock.advance(1);
    expect(
        w.admin
            .post_json(
                &reject_path(&w.alice_id, &request.id),
                &decision(item.version, Some("Project still running")),
            )
            .await,
        StatusCode::NO_CONTENT,
    );

    let rejected = own(&w.alice).await.unwrap();
    assert_eq!(rejected.status, ApiDeletionRequestStatus::Rejected);
    assert_eq!(
        rejected.decision_reason.as_deref(),
        Some("Project still running")
    );
    expect(w.alice.get("/v1/synapse-lab/me").await, StatusCode::OK);

    let notices: NotificationListResponse = expect(
        w.alice.get("/v1/synapse-lab/notifications").await,
        StatusCode::OK,
    )
    .json();
    let notice = notices
        .items
        .iter()
        .find(|n| n.kind == "user.deletion_rejected")
        .expect("rejection notice");
    assert!(notice.body.contains("Project still running"));

    let steps = timeline(&w.admin, &w.alice_id).await;
    assert!(steps.ends_with(&[
        ApiApprovalAction::DeleteRequested,
        ApiApprovalAction::DeleteRequestRejected,
    ]));
    let decisions: ApprovalHistoryListResponse = expect(
        w.admin
            .get(&format!(
                "{HISTORY}?targetType=user&action=DELETE_REQUEST_REJECTED"
            ))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(decisions.total, 1);
    assert_eq!(decisions.items[0].target_id, w.alice_id);
    assert_eq!(
        decisions.items[0].reason.as_deref(),
        Some("Project still running")
    );
    refused(
        w.admin
            .get(&format!("{HISTORY}?action=DELETE_REQUESTED"))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
}

/// TEST-UDR-004: an approval needs a recent re-authentication and the request's version, then
/// deletes the account as a direct deletion does, with the owned content handled as chosen.
#[tokio::test]
async fn test_udr_004_approve_deletes_account() {
    let w = world().await;
    let request = ask(&w.alice, "Leaving").await;
    let item = queue(&w.admin).await.items.remove(0);
    let path = approve_path(&w.alice_id, &request.id);

    // The login's re-authentication has lapsed by now.
    w.server.clock.advance(301);
    refused(
        w.admin
            .post_json(&path, &approval(item.version, AssetDisposition::Dispose))
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;
    refused(
        w.admin
            .post_json(&path, &approval(item.version, AssetDisposition::Transfer))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                &path,
                &AdminUserDeletionApproveRequest {
                    transfer_to_user_id: Some(w.alice_id.clone()),
                    ..approval(item.version, AssetDisposition::Transfer)
                },
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                &path,
                &approval(item.version + 1, AssetDisposition::Dispose),
            )
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    // Nothing above changed anything.
    assert_eq!(queue(&w.admin).await.total, 1);

    w.server.clock.advance(1);
    expect(
        w.admin
            .post_json(
                &path,
                &AdminUserDeletionApproveRequest {
                    reason: Some("Confirmed with the team lead".into()),
                    transfer_to_user_id: Some(w.bob_id.clone()),
                    ..approval(item.version, AssetDisposition::Transfer)
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );

    // The session is gone with the account, and the login ID stays reserved.
    refused(
        w.alice.get("/v1/synapse-lab/me").await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );
    assert_eq!(queue(&w.admin).await.total, 0);
    assert_eq!(summary(&w.admin).await.pending_user_deletions, Some(0));
    refused(
        w.admin
            .post_json(&path, &approval(item.version, AssetDisposition::Dispose))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    let detail: ApprovalHistoryDetailResponse = expect(
        w.admin.get(&format!("{HISTORY}/user/{}", w.alice_id)).await,
        StatusCode::OK,
    )
    .json();
    assert!(detail.target_deleted);
    let last = detail.entries.last().unwrap();
    assert_eq!(last.action, ApiApprovalAction::Deleted);
    assert_eq!(last.reason.as_deref(), Some("Confirmed with the team lead"));
    let before = &detail.entries[detail.entries.len() - 2];
    assert_eq!(before.action, ApiApprovalAction::DeleteRequested);
    assert_eq!(before.reason.as_deref(), Some("Leaving"));

    let (status,): (String,) =
        sqlx::query_as("SELECT status FROM user_deletion_requests WHERE id = ?")
            .bind(&request.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(status, "APPROVED");
    let (audits,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs WHERE action = 'user.delete_approve' AND target_id = ?",
    )
    .bind(&w.alice_id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

/// TEST-UDR-005: nobody decides a request for their own account, and a deputy for users cannot
/// decide deletion requests at all.
#[tokio::test]
async fn test_udr_005_self_and_deputy_refused() {
    let w = world().await;
    // The system administrator asks to delete their own account from the app.
    let login: AuthLoginResponse = expect(
        w.server
            .client()
            .post_json(
                "/v1/synapse-lab/auth/login",
                &LoginRequest {
                    login_id: "sysadmin".into(),
                    password: ADMIN_PASSWORD.into(),
                    device_id: None,
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    let own_app = w.server.client().with_bearer(login.session.access_token);
    let request = ask(&own_app, "Testing my own request").await;
    let admin_id = queue(&w.admin)
        .await
        .items
        .into_iter()
        .find(|i| i.id == request.id)
        .unwrap();
    reauth(&w.admin).await;
    refused(
        w.admin
            .post_json(
                &approve_path(&admin_id.user_id, &request.id),
                &approval(admin_id.version, AssetDisposition::Dispose),
            )
            .await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
    );
    refused(
        w.admin
            .post_json(
                &reject_path(&admin_id.user_id, &request.id),
                &decision(admin_id.version, Some("mine")),
            )
            .await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
    );

    // Bob decides users as a deputy, which never covers deletion requests.
    expect(
        w.admin
            .post_json(
                "/admin/api/delegates",
                &DelegateCreateRequest {
                    kind: "user".into(),
                    login_id: "bob.dev".into(),
                    expires_at: None,
                },
            )
            .await,
        StatusCode::CREATED,
    );
    let deputy = console_login(&w.server, "bob.dev", "BobSkillPass!2026").await;
    let counts = summary(&deputy).await;
    assert!(counts.pending_users.is_some());
    assert_eq!(counts.pending_user_deletions, None);
    refused(deputy.get(QUEUE).await, StatusCode::FORBIDDEN, "forbidden");
    let alice_request = ask(&w.alice, "Leaving").await;
    refused(
        deputy
            .post_json(
                &reject_path(&w.alice_id, &alice_request.id),
                &decision(1, Some("no")),
            )
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

/// TEST-UDR-006: a direct deletion closes a pending request, a pending request blocks history
/// deletion, and retention removes rejected requests but never the account.
#[tokio::test]
async fn test_udr_006_direct_delete_history_and_retention() {
    let w = world().await;
    let request = ask(&w.alice, "Leaving").await;
    let alice = user_row(&w.admin, "alice.dev").await;
    reauth(&w.admin).await;
    refused(
        w.admin
            .delete_json(
                &format!("{HISTORY}/user/{}", w.alice_id),
                &json!({ "version": alice.version, "reason": "cleanup" }),
            )
            .await,
        StatusCode::CONFLICT,
        "pending_review_exists",
    );
    let item = queue(&w.admin).await.items.remove(0);
    expect(
        w.admin
            .post_json(
                &reject_path(&w.alice_id, &request.id),
                &decision(item.version, Some("Not now")),
            )
            .await,
        StatusCode::NO_CONTENT,
    );

    // Retention removes the rejected request after the period; the account stays.
    w.server.clock.advance(91 * 86_400);
    let report = w.server.run_retention().await;
    let admin = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    assert_eq!(report.user_deletion_requests_deleted, 1);
    let steps = timeline(&admin, &w.alice_id).await;
    assert!(!steps.contains(&ApiApprovalAction::DeleteRequested));
    assert_eq!(
        user_row(&admin, "alice.dev").await.status,
        ApiUserStatus::Active
    );

    // A direct deletion fulfils a pending request. The app session lapsed meanwhile, and after
    // 91 days unused the account needs the sign-in to count as recent (ADR-0047).
    sqlx::query("UPDATE users SET last_active_at = ? WHERE id = ?")
        .bind(synapse_lab_domain::format_unix_utc(
            synapse_lab_domain::Clock::now_unix(&*w.server.clock),
        ))
        .bind(&w.alice_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    let login: AuthLoginResponse = expect(
        w.server
            .client()
            .post_json(
                "/v1/synapse-lab/auth/login",
                &LoginRequest {
                    login_id: "alice.dev".into(),
                    password: "AliceSkillPass!26".into(),
                    device_id: None,
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    let alice_app = w.server.client().with_bearer(login.session.access_token);
    assert!(own(&alice_app).await.is_none());
    let pending = ask(&alice_app, "Leaving for real").await;
    reauth(&admin).await;
    let alice = user_row(&admin, "alice.dev").await;
    expect(
        admin
            .delete_json(
                &format!("/admin/api/users/{}", w.alice_id),
                &AdminUserDeleteRequest {
                    version: alice.version,
                    reason: "Offboarded".into(),
                    asset_disposition: AssetDisposition::Dispose,
                    transfer_to_user_id: None,
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let (status,): (String,) =
        sqlx::query_as("SELECT status FROM user_deletion_requests WHERE id = ?")
            .bind(&pending.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(status, "APPROVED");
    assert_eq!(queue(&admin).await.total, 0);
}

/// TEST-UDR-007: the signup queue tells a first signup from a resubmission.
#[tokio::test]
async fn test_udr_007_signup_kind_filter() {
    let w = world().await;
    let form: SignupSettingsResponse = w
        .server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    for login_id in ["carol", "dave"] {
        expect(
            w.server
                .client()
                .post_json(
                    "/v1/synapse-lab/signups",
                    &SignupRequest {
                        login_id: login_id.into(),
                        password: "ApplicantStrongPass!99".into(),
                        name: "Applicant".into(),
                        department: None,
                        email: Some("applicant@example.com".into()),
                        phone: Some("010-1234-5678".into()),
                        purpose: "Engineering skill sharing".into(),
                        group_id: None,
                        terms_version: form.terms_version.clone(),
                    },
                )
                .await,
            StatusCode::ACCEPTED,
        );
    }
    let dave = user_row(&w.admin, "dave").await;
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/reject", dave.id),
                &decision(dave.version, Some("Missing team")),
            )
            .await,
        StatusCode::OK,
    );
    w.server.clock.advance(1);
    expect(
        w.server
            .client()
            .post_json(
                "/v1/synapse-lab/signups/resubmit",
                &json!({
                    "loginId": "dave",
                    "currentPassword": "ApplicantStrongPass!99",
                    "name": "Applicant",
                    "email": "applicant@example.com",
                    "phone": "010-1234-5678",
                    "purpose": "Engineering skill sharing",
                    "termsVersion": form.terms_version,
                }),
            )
            .await,
        StatusCode::ACCEPTED,
    );

    let logins = |res: AdminUserListResponse| -> Vec<(String, bool)> {
        res.items
            .into_iter()
            .map(|u| (u.login_id, u.resubmitted))
            .collect()
    };
    let all: AdminUserListResponse = expect(
        w.admin.get("/admin/api/users?status=PENDING").await,
        StatusCode::OK,
    )
    .json();
    let mut all = logins(all);
    all.sort();
    assert_eq!(all, vec![("carol".into(), false), ("dave".into(), true)]);
    let signups: AdminUserListResponse = expect(
        w.admin
            .get("/admin/api/users?status=PENDING&kind=signup")
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(signups.total, 1);
    assert_eq!(logins(signups), vec![("carol".into(), false)]);
    let resubmits: AdminUserListResponse = expect(
        w.admin
            .get("/admin/api/users?status=PENDING&kind=resubmit")
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(logins(resubmits), vec![("dave".into(), true)]);
    refused(
        w.admin
            .get("/admin/api/users?status=PENDING&kind=deletion")
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
}
