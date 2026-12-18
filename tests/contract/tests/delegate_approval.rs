//! Deputy approvers (`docs/user-approval.md` §9 "대리 승인", ADR-0009).

use std::collections::BTreeSet;

use http::{Method, StatusCode};
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_api::openapi::render_openapi_json;
use synapse_lab_contract_tests::skill_fixtures::{
    build_valid_bundle_archive, setup_admin_and_users,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_domain::{format_unix_utc, Clock};
use synapse_lab_skill_package::sha256_hex;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const ALICE_PASSWORD: &str = "AliceSkillPass!26";
const BOB_PASSWORD: &str = "BobSkillPass!2026";
const APPLICANT_PASSWORD: &str = "ApplicantStrongPass!99";
const DELEGATES: &str = "/admin/api/delegates";
const SUMMARY: &str = "/admin/api/approvals/summary";
const HISTORY: &str = "/admin/api/approvals/history";
const QUEUE: &str = "/admin/api/approvals/skills";

struct World {
    server: TestServer,
    admin: TestClient,
    /// App clients.
    alice: TestClient,
    bob: TestClient,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let alice = server.client().with_bearer(alice.session.access_token);
    let bob = server.client().with_bearer(bob.session.access_token);
    World {
        server,
        admin,
        alice,
        bob,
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

async fn login_attempt(server: &TestServer, login_id: &str, password: &str) -> TestResponse {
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
    let resp = expect(
        login_attempt(server, login_id, password).await,
        StatusCode::OK,
    );
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn appoint(
    admin: &TestClient,
    kind: &str,
    login_id: &str,
    expires_at: Option<String>,
) -> TestResponse {
    admin
        .post_json(
            DELEGATES,
            &DelegateCreateRequest {
                kind: kind.into(),
                login_id: login_id.into(),
                expires_at,
            },
        )
        .await
}

async fn appointed(admin: &TestClient, kind: &str, login_id: &str) -> DelegateDto {
    expect(
        appoint(admin, kind, login_id, None).await,
        StatusCode::CREATED,
    )
    .json()
}

async fn deputies(admin: &TestClient) -> Vec<DelegateDto> {
    expect(admin.get(DELEGATES).await, StatusCode::OK)
        .json::<DelegateListResponse>()
        .items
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

fn transition(version: i64, reason: Option<&str>) -> AdminStateTransitionRequest {
    AdminStateTransitionRequest {
        version,
        reason: reason.map(str::to_owned),
    }
}

async fn signup(server: &TestServer, login_id: &str) {
    let form: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    expect(
        server
            .client()
            .post_json(
                "/v1/synapse-lab/signups",
                &SignupRequest {
                    login_id: login_id.into(),
                    password: APPLICANT_PASSWORD.into(),
                    name: "Applicant".into(),
                    department: Some("Engineering".into()),
                    email: Some("applicant@example.com".into()),
                    phone: Some("010-1234-5678".into()),
                    purpose: "Maintenance of the delivered project".into(),
                    group_id: None,
                    terms_version: form.terms_version,
                },
            )
            .await,
        StatusCode::ACCEPTED,
    );
}

struct Request {
    skill_id: String,
    version_id: String,
}

impl Request {
    fn console(&self) -> String {
        format!(
            "/admin/api/skills/{}/versions/{}",
            self.skill_id, self.version_id
        )
    }
}

async fn request_share(
    server: &TestServer,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
) -> Request {
    server.clock.advance(1);
    let res: SkillUploadReserveResponse = expect(
        client
            .post_json(
                "/v1/synapse-lab/skills/uploads",
                &SkillUploadReserveRequest {
                    skill_id: skill_id.map(str::to_owned),
                    name: name.into(),
                    ..Default::default()
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json();
    let archive = build_valid_bundle_archive(&res.skill_id, &res.version_id, name, "echo ok\n");
    expect(
        client
            .put_bytes(
                &format!("/v1/synapse-lab/skills/uploads/{}/content", res.upload_id),
                archive.clone(),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    expect(
        client
            .post_json(
                &format!("/v1/synapse-lab/skills/uploads/{}/finalize", res.upload_id),
                &SkillUploadFinalizeRequest {
                    archive_sha256: sha256_hex(&archive),
                    compressed_bytes: archive.len() as u64,
                    release_notes: None,
                },
            )
            .await,
        StatusCode::OK,
    );
    Request {
        skill_id: res.skill_id,
        version_id: res.version_id,
    }
}

async fn audit_count(server: &TestServer, action: &str) -> i64 {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE action = ?")
        .bind(action)
        .fetch_one(&server.db)
        .await
        .unwrap();
    n
}

/// TEST-DEL-001: only a system administrator who just re-entered the password appoints and
/// releases deputies, the target and end time are validated, and nothing changes unrecorded.
#[tokio::test]
async fn test_del_001_appointment_guards_and_records() {
    let w = world().await;
    let now = w.server.clock.now_unix();

    for (kind, login, expires, code) in [
        ("admin", "bob.dev", None, "validation_error"),
        ("user", "nobody.here", None, "invalid_delegate_target"),
        (
            "user",
            "bob.dev",
            Some(format_unix_utc(now)),
            "validation_error",
        ),
        (
            "user",
            "bob.dev",
            Some("2027-02-30T00:00:00Z".into()),
            "validation_error",
        ),
        (
            "user",
            "bob.dev",
            Some("tomorrow".into()),
            "validation_error",
        ),
    ] {
        refused(
            appoint(&w.admin, kind, login, expires).await,
            StatusCode::BAD_REQUEST,
            code,
        );
    }
    signup(&w.server, "wait.user").await;
    refused(
        appoint(&w.admin, "user", "wait.user", None).await,
        StatusCode::BAD_REQUEST,
        "invalid_delegate_target",
    );
    refused(
        appoint(&w.admin, "user", "sysadmin", None).await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
    );

    let first = appointed(&w.admin, "user", "Bob.Dev").await;
    assert_eq!(first.login_id, "bob.dev");
    assert_eq!(first.expires_at, None);
    assert_eq!(first.granted_by_login_id.as_deref(), Some("sysadmin"));
    refused(
        appoint(&w.admin, "user", "bob.dev", None).await,
        StatusCode::CONFLICT,
        "delegate_exists",
    );
    // One person may take both kinds, and a kind may have several deputies.
    appointed(&w.admin, "skill", "bob.dev").await;
    appointed(&w.admin, "user", "alice.dev").await;
    assert_eq!(deputies(&w.admin).await.len(), 3);

    // Deputies and other administrators cannot manage appointments.
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(bob.get(DELEGATES).await, StatusCode::FORBIDDEN, "forbidden");
    refused(
        appoint(&bob, "skill", "alice.dev", None).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    expect(w.alice.get(DELEGATES).await, StatusCode::UNAUTHORIZED);

    w.server.clock.advance(6 * 60);
    let release = format!("{DELEGATES}/{}", first.id);
    refused(
        appoint(&w.admin, "skill", "alice.dev", None).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    refused(
        w.admin.delete(&release).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    expect(
        w.admin
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );

    // A failing audit insert changes nothing.
    sqlx::query(
        "CREATE TRIGGER deny_delegate_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action LIKE 'approval_delegate.%' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&w.server.db)
    .await
    .unwrap();
    expect(
        appoint(&w.admin, "skill", "alice.dev", None).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    );
    expect(
        w.admin.delete(&release).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    );
    assert_eq!(deputies(&w.admin).await.len(), 3);
    sqlx::query("DROP TRIGGER deny_delegate_audit")
        .execute(&w.server.db)
        .await
        .unwrap();

    expect(w.admin.delete(&release).await, StatusCode::NO_CONTENT);
    refused(
        w.admin.delete(&release).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    assert_eq!(deputies(&w.admin).await.len(), 2);
    assert_eq!(audit_count(&w.server, "approval_delegate.grant").await, 3);
    assert_eq!(audit_count(&w.server, "approval_delegate.revoke").await, 1);
}

/// Every `/admin/api` operation of the contract, except signing in and out.
fn admin_operations() -> Vec<(String, String)> {
    let spec: Value = serde_json::from_str(&render_openapi_json().unwrap()).unwrap();
    let mut operations = Vec::new();
    for (path, item) in spec["paths"].as_object().unwrap() {
        if !path.starts_with("/admin/api/") || path.starts_with("/admin/api/auth/") {
            continue;
        }
        for method in item.as_object().unwrap().keys() {
            operations.push((method.to_uppercase(), path.clone()));
        }
    }
    operations
}

/// The operations a console session is not refused, probing each with harmless missing targets.
async fn admitted(client: &TestClient, history_target: &str) -> BTreeSet<String> {
    // Satisfies every request body, so that only authorization can refuse.
    let body = json!({
        "version": 1, "reason": "probe", "name": format!("probe-{history_target}"), "roles": [], "items": [],
        "assetDisposition": "dispose", "ownerLoginId": "probe.user", "kind": "user",
        "loginId": "probe.user", "userId": "usr_probe", "signupEnabled": true,
        "maxPendingSignups": 10, "revision": 1, "text": "t",
        "autoDeleteEnabled": true, "userApprovalRetentionDays": 90,
        "skillApprovalRetentionDays": 90, "readNotificationRetentionDays": 30,
        "unreadNotificationRetentionDays": 90, "active": true, "scope": "org", "allowed": false,
        "pattern": "probe", "sample": "probe", "days": 30, "methods": [],
        "host": "probe.example", "port": 25, "security": "NONE",
        "fromAddress": "probe@corp.example", "to": "probe@corp.example",
    })
    .to_string();
    let terms_body =
        json!({ "version": "probe", "text": "t", "revision": 1, "reason": "probe" }).to_string();
    let mut open = BTreeSet::new();
    for (method, path) in admin_operations() {
        let mut url = path.replace("{target_type}", history_target);
        while let Some(start) = url.find('{') {
            let end = url.find('}').unwrap();
            url.replace_range(start..=end, "missing");
        }
        if path.ends_with("/files") {
            url.push_str("?skill=s&path=p");
        }
        // Terms carry their name in `version`, a string; every other body's `version` is a number.
        let sent = if path.starts_with("/admin/api/terms") {
            terms_body.as_str()
        } else {
            body.as_str()
        };
        let resp = client
            .request(
                Method::from_bytes(method.as_bytes()).unwrap(),
                &url,
                (method != "GET").then_some(sent),
            )
            .await;
        if resp.status == StatusCode::FORBIDDEN {
            assert_eq!(
                resp.json::<ErrorBody>().code,
                "forbidden",
                "{method} {path}"
            );
        } else {
            assert!(
                matches!(
                    resp.status,
                    StatusCode::OK | StatusCode::CREATED | StatusCode::NOT_FOUND
                ),
                "{method} {path}: {} {}",
                resp.status,
                String::from_utf8_lossy(&resp.body)
            );
            open.insert(format!("{method} {path}"));
        }
    }
    open
}

fn set(operations: &[&str]) -> BTreeSet<String> {
    operations.iter().map(|s| (*s).to_owned()).collect()
}

/// A user-approval deputy also decides requests to activate an account (ADR-0047), reveals contact details, audited, of what it may read (ADR-0026),
/// plus the normal-user group routes available to every active console account (#96).
const USER_DEPUTY: [&str; 21] = [
    "GET /admin/api/users/device-reset-requests",
    "POST /admin/api/users/device-reset-requests/{request_id}/approve",
    "POST /admin/api/users/device-reset-requests/{request_id}/reject",
    "GET /admin/api/users/reactivation-requests",
    "POST /admin/api/users/reactivation-requests/{request_id}/approve",
    "POST /admin/api/users/reactivation-requests/{request_id}/reject",
    "GET /admin/api/approvals/summary",
    "GET /admin/api/approvals/user-queue",
    "GET /admin/api/users/{id}",
    "POST /admin/api/users/{id}/contact",
    "POST /admin/api/approvals/history/user/{user_id}/applications/{request_id}/contact",
    "POST /admin/api/users/{id}/approve",
    "POST /admin/api/users/{id}/reject",
    "POST /admin/api/users/bulk-approve",
    "GET /admin/api/approvals/history",
    "GET /admin/api/approvals/history/{target_type}/{target_id}",
    "GET /admin/api/groups",
    "GET /admin/api/groups/summary",
    "GET /admin/api/groups/requests",
    "POST /admin/api/groups/requests",
    "DELETE /admin/api/groups/requests/{request_id}",
];

const SKILL_DEPUTY: [&str; 15] = [
    "GET /admin/api/approvals/summary",
    "GET /admin/api/approvals/skills",
    "GET /admin/api/approvals/skill-queue",
    "GET /admin/api/skills/{id}",
    "GET /admin/api/skills/{id}/versions/{version_id}/files",
    "POST /admin/api/skills/{id}/versions/{version_id}/approve",
    "POST /admin/api/skills/{id}/versions/{version_id}/reject",
    "POST /admin/api/skills/bulk-approve",
    "GET /admin/api/approvals/history",
    "GET /admin/api/approvals/history/{target_type}/{target_id}",
    "GET /admin/api/groups",
    "GET /admin/api/groups/summary",
    "GET /admin/api/groups/requests",
    "POST /admin/api/groups/requests",
    "DELETE /admin/api/groups/requests/{request_id}",
];

/// TEST-DEL-002: of every administrator operation in the contract, a deputy reaches exactly the
/// ones that decide pending requests of its kind.
#[tokio::test]
async fn test_del_002_deputies_reach_only_their_operations() {
    let w = world().await;
    assert!(admin_operations().len() > 30, "the sweep sees the contract");

    appointed(&w.admin, "user", "alice.dev").await;
    appointed(&w.admin, "skill", "bob.dev").await;
    let users = console_login(&w.server, "alice.dev", ALICE_PASSWORD).await;
    let skills = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;

    assert_eq!(admitted(&users, "user").await, set(&USER_DEPUTY));
    assert_eq!(admitted(&skills, "skill").await, set(&SKILL_DEPUTY));
    // Neither reads the other kind's history.
    for (client, other) in [(&users, "skill"), (&skills, "user")] {
        refused(
            client.get(&format!("{HISTORY}/{other}/missing")).await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
        refused(
            client.get(&format!("{HISTORY}?targetType={other}")).await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
    }

    let me: AdminMeResponse = users.get("/admin/api/auth/me").await.json();
    assert!(me.roles.is_empty());
    assert_eq!(me.delegations, vec![ApiApprovalTargetType::User]);
}

/// TEST-DEL-003: a user deputy sees and decides pending signups only, and the decisions carry the
/// deputy's identity.
#[tokio::test]
async fn test_del_003_user_deputy_decides_pending_signups_only() {
    let w = world().await;
    appointed(&w.admin, "user", "bob.dev").await;
    for login in ["new.one", "new.two", "new.three"] {
        signup(&w.server, login).await;
    }
    let deputy = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;

    let summary: ApprovalSummaryResponse = deputy.get(SUMMARY).await.json();
    assert_eq!(
        (summary.pending_users, summary.pending_skills),
        (Some(3), None)
    );
    for hidden in ["/admin/api/users", "/admin/api/users?status=ACTIVE"] {
        refused(deputy.get(hidden).await, StatusCode::FORBIDDEN, "forbidden");
    }
    let queue: AdminUserListResponse = expect(
        deputy.get("/admin/api/users?status=PENDING").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(queue.items.len(), 3);

    let alice = user_row(&w.admin, "alice.dev").await;
    refused(
        deputy.get(&format!("/admin/api/users/{}", alice.id)).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    let one = user_row(&w.admin, "new.one").await;
    expect(
        deputy.get(&format!("/admin/api/users/{}", one.id)).await,
        StatusCode::OK,
    );
    expect(
        deputy
            .post_json(
                &format!("/admin/api/users/{}/approve", one.id),
                &transition(one.version, None),
            )
            .await,
        StatusCode::OK,
    );
    let two = user_row(&w.admin, "new.two").await;
    let reject_url = format!("/admin/api/users/{}/reject", two.id);
    refused(
        deputy
            .post_json(&reject_url, &transition(two.version, None))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    expect(
        deputy
            .post_json(&reject_url, &transition(two.version, Some("담당 아님")))
            .await,
        StatusCode::OK,
    );
    let three = user_row(&w.admin, "new.three").await;
    let bulk: BulkApproveResponse = expect(
        deputy
            .post_json(
                "/admin/api/users/bulk-approve",
                &BulkApproveRequest {
                    items: vec![
                        BulkApproveItemDto {
                            user_id: three.id.clone(),
                            version: three.version,
                        },
                        BulkApproveItemDto {
                            user_id: alice.id.clone(),
                            version: alice.version,
                        },
                    ],
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(bulk.results[0].ok);
    assert_eq!(bulk.results[1].error_code.as_deref(), Some("forbidden"));

    // `approve` on a revoked account would be a reinstatement.
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", alice.id),
                &transition(alice.version, Some("leave")),
            )
            .await,
        StatusCode::OK,
    );
    let alice = user_row(&w.admin, "alice.dev").await;
    for verb in ["approve", "reinstate", "revoke"] {
        refused(
            deputy
                .post_json(
                    &format!("/admin/api/users/{}/{verb}", alice.id),
                    &transition(alice.version, Some("x")),
                )
                .await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
    }
    assert_eq!(
        user_row(&w.admin, "alice.dev").await.status,
        ApiUserStatus::Revoked
    );

    let history: ApprovalHistoryListResponse = deputy.get(HISTORY).await.json();
    assert!(history
        .items
        .iter()
        .all(|i| i.target_type == ApiApprovalTargetType::User));
    let decided: Vec<_> = history
        .items
        .iter()
        .filter(|i| i.actor_login_id.as_deref() == Some("bob.dev"))
        .collect();
    assert_eq!(decided.len(), 3);
}

/// TEST-DEL-004: a skill deputy reviews and decides pending share requests only, including their
/// own, and every plaintext view and decision is recorded.
#[tokio::test]
async fn test_del_004_skill_deputy_decides_pending_requests_only() {
    let w = world().await;
    appointed(&w.admin, "skill", "bob.dev").await;
    let first = request_share(&w.server, &w.alice, "corp.deputy", None).await;
    let deputy = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    let detail_url = format!("/admin/api/skills/{}", first.skill_id);
    let file = "/files?skill=corp-review&path=SKILL.md";

    let summary: ApprovalSummaryResponse = deputy.get(SUMMARY).await.json();
    assert_eq!(
        (summary.pending_users, summary.pending_skills),
        (None, Some(1))
    );
    let queue: AdminSkillReviewListResponse = deputy.get(QUEUE).await.json();
    assert_eq!(queue.items.len(), 1);
    expect(deputy.get(&detail_url).await, StatusCode::OK);
    expect(
        deputy.get(&format!("{}{file}", first.console())).await,
        StatusCode::OK,
    );
    let approved: AdminSkillDetailResponse = expect(
        deputy
            .post_json(
                &format!("{}/approve", first.console()),
                &AdminSkillApproveRequest {
                    version: queue.items[0].version,
                    scope: None,
                    group_id: None,
                    target_group_ids: None,
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(approved.versions[0].status, ApiSkillVersionStatus::Active);
    assert_eq!(audit_count(&w.server, "skill.plaintext_view").await, 1);

    // Once nothing is pending the skill and its approved content are closed to the deputy.
    refused(
        deputy.get(&detail_url).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    refused(
        deputy.get(&format!("{}{file}", first.console())).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    for verb in ["block", "unblock"] {
        refused(
            deputy
                .post_json(
                    &format!("{}/{verb}", first.console()),
                    &transition(approved.versions[0].version, Some("x")),
                )
                .await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
    }

    // A pending update opens the skill again, without the older content.
    let second = request_share(&w.server, &w.alice, "corp.deputy", Some(&first.skill_id)).await;
    let seen: AdminSkillDetailResponse = deputy.get(&detail_url).await.json();
    refused(
        deputy.get(&format!("{}{file}", first.console())).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    let lock = seen
        .versions
        .iter()
        .find(|v| v.id == second.version_id)
        .unwrap()
        .version;
    expect(
        deputy
            .post_json(
                &format!("{}/reject", second.console()),
                &transition(lock, Some("설명 부족")),
            )
            .await,
        StatusCode::OK,
    );

    // A deputy may approve their own request, like any approver, and history shows both.
    let own = request_share(&w.server, &w.bob, "corp.own", None).await;
    let queue: AdminSkillReviewListResponse = deputy.get(QUEUE).await.json();
    expect(
        deputy
            .post_json(
                &format!("{}/approve", own.console()),
                &AdminSkillApproveRequest {
                    version: queue.items[0].version,
                    scope: None,
                    group_id: None,
                    target_group_ids: None,
                },
            )
            .await,
        StatusCode::OK,
    );
    let history: ApprovalHistoryListResponse = deputy.get(HISTORY).await.json();
    assert!(history
        .items
        .iter()
        .all(|i| i.target_type == ApiApprovalTargetType::Skill));
    assert_eq!(
        history.items[0].publisher_login_id.as_deref(),
        Some("bob.dev")
    );
    assert_eq!(history.items[0].actor_login_id.as_deref(), Some("bob.dev"));
}

/// TEST-DEL-005: an appointment stops counting at its end time or when released, from the next
/// request, without any scheduled job; a lapsed one can be made again.
#[tokio::test]
async fn test_del_005_expiry_and_release_apply_at_once() {
    let w = world().await;
    // Active users can sign in to the console (ADR-0044, #96), but without an appointment they
    // have no approval queue access.
    let plain = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(
        plain.get("/admin/api/users?status=PENDING").await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    let end = w.server.clock.now_unix() + 600;
    expect(
        appoint(&w.admin, "user", "bob.dev", Some(format_unix_utc(end))).await,
        StatusCode::CREATED,
    );
    let deputy = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    w.server.clock.advance(599);
    let active_summary: ApprovalSummaryResponse =
        expect(deputy.get(SUMMARY).await, StatusCode::OK).json();
    assert!(active_summary.pending_users.is_some());
    expect(
        deputy.get("/admin/api/users?status=PENDING").await,
        StatusCode::OK,
    );
    w.server.clock.advance(1);
    let expired_summary: ApprovalSummaryResponse =
        expect(deputy.get(SUMMARY).await, StatusCode::OK).json();
    assert_eq!(expired_summary.pending_users, None);
    refused(
        deputy.get("/admin/api/users?status=PENDING").await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );

    let admin = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    assert!(deputies(&admin).await.is_empty());
    let again = appointed(&admin, "user", "bob.dev").await;
    appointed(&admin, "skill", "bob.dev").await;
    let deputy = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    expect(
        admin.delete(&format!("{DELEGATES}/{}", again.id)).await,
        StatusCode::NO_CONTENT,
    );
    // The other kind is unaffected.
    let summary: ApprovalSummaryResponse = deputy.get(SUMMARY).await.json();
    assert_eq!(summary.pending_users, None);
    assert!(summary.pending_skills.is_some());
    // Deletion requests are not for deputies (ADR-0018).
    assert_eq!(summary.pending_skill_deletions, None);
    refused(
        deputy.get("/admin/api/users?status=PENDING").await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

/// TEST-DEL-006: a user administrator cannot change an account holding a role or an appointment by
/// any route, and revoking or deleting the account releases its appointments for good.
#[tokio::test]
async fn test_del_006_deputy_accounts_are_protected_and_released() {
    let w = world().await;
    let alice = user_row(&w.admin, "alice.dev").await;
    expect(
        w.admin
            .put_json(
                &format!("/admin/api/users/{}/roles", alice.id),
                &json!({ "version": alice.version, "roles": ["USER_ADMIN"] }),
            )
            .await,
        StatusCode::OK,
    );
    let user_admin = console_login(&w.server, "alice.dev", ALICE_PASSWORD).await;
    appointed(&w.admin, "skill", "bob.dev").await;

    let (admin_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE login_id = 'sysadmin'")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    let bob = user_row(&w.admin, "bob.dev").await;
    for target in [&bob.id, &admin_id] {
        let base = format!("/admin/api/users/{target}");
        let detail: AdminUserDetailResponse = w.admin.get(&base).await.json();
        let version = detail.version;
        for resp in [
            user_admin
                .patch_json(&base, &json!({ "version": version, "name": "Hijack" }))
                .await,
            user_admin
                .post_json(&format!("{base}/password-reset"), &json!({}))
                .await,
            user_admin
                .post_json(&format!("{base}/unlock"), &json!({}))
                .await,
            user_admin
                .post_json(&format!("{base}/revoke"), &transition(version, Some("x")))
                .await,
            user_admin.delete(&format!("{base}/sessions")).await,
            user_admin.delete(&format!("{base}/sessions/ses_any")).await,
        ] {
            refused(
                resp,
                StatusCode::FORBIDDEN,
                "privilege_escalation_forbidden",
            );
        }
    }
    // The protected account still signs in with its own password.
    expect(w.bob.get("/v1/synapse-lab/skills").await, StatusCode::OK);

    // Revocation releases the appointment, and reinstatement does not bring it back.
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", bob.id),
                &transition(bob.version, Some("leave")),
            )
            .await,
        StatusCode::OK,
    );
    assert!(deputies(&w.admin).await.is_empty());
    let revoked = user_row(&w.admin, "bob.dev").await;
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/reinstate", bob.id),
                &transition(revoked.version, None),
            )
            .await,
        StatusCode::OK,
    );
    assert!(deputies(&w.admin).await.is_empty());
    let bob_reinstated = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    let me: AdminMeResponse = bob_reinstated.get("/admin/api/auth/me").await.json();
    assert!(me.delegations.is_empty());
    refused(
        bob_reinstated.get("/admin/api/users?status=PENDING").await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );

    // So does deletion.
    appointed(&w.admin, "user", "bob.dev").await;
    let bob = user_row(&w.admin, "bob.dev").await;
    expect(
        w.admin
            .delete_json(
                &format!("/admin/api/users/{}", bob.id),
                &AdminUserDeleteRequest {
                    version: bob.version,
                    reason: "퇴사".into(),
                    asset_disposition: AssetDisposition::Dispose,
                    transfer_to_user_id: None,
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    assert!(deputies(&w.admin).await.is_empty());
    assert_eq!(audit_count(&w.server, "approval_delegate.revoke").await, 2);
}
