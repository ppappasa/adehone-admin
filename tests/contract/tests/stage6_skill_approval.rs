//! Stage 6 skill share approval (`docs/content-sharing.md` §3, `docs/user-approval.md` §9,
//! ADR-0007 and ADR-0008).

use http::{Method, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, collect_blob_files, setup_admin_and_users,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_domain::Clock;
use synapse_lab_skill_package::sha256_hex;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const ALICE_PASSWORD: &str = "AliceSkillPass!26";
const BOB_PASSWORD: &str = "BobSkillPass!2026";
const SCRIPT: &str = "#!/bin/sh\necho REVIEWED_SCRIPT\n";
const DAY: i64 = 86_400;
const QUEUE: &str = "/admin/api/approvals/skills";
const SUMMARY: &str = "/admin/api/approvals/summary";
const HISTORY: &str = "/admin/api/approvals/history";

struct World {
    server: TestServer,
    admin: TestClient,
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

#[derive(Clone)]
struct Request {
    skill_id: String,
    version_id: String,
}

impl Request {
    fn app(&self) -> String {
        format!(
            "/v1/synapse-lab/skills/{}/versions/{}",
            self.skill_id, self.version_id
        )
    }

    fn console(&self) -> String {
        format!(
            "/admin/api/skills/{}/versions/{}",
            self.skill_id, self.version_id
        )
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

async fn reserve(client: &TestClient, name: &str, skill_id: Option<&str>) -> TestResponse {
    client
        .post_json(
            "/v1/synapse-lab/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: skill_id.map(str::to_owned),
                name: name.into(),
                ..Default::default()
            },
        )
        .await
}

/// Uploads the reserved bundle and returns the finalize response.
async fn finalize(
    client: &TestClient,
    reservation: &SkillUploadReserveResponse,
    name: &str,
) -> TestResponse {
    let archive =
        build_valid_bundle_archive(&reservation.skill_id, &reservation.version_id, name, SCRIPT);
    expect(
        client
            .put_bytes(
                &format!(
                    "/v1/synapse-lab/skills/uploads/{}/content",
                    reservation.upload_id
                ),
                archive.clone(),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    client
        .post_json(
            &format!(
                "/v1/synapse-lab/skills/uploads/{}/finalize",
                reservation.upload_id
            ),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: Some("release".into()),
            },
        )
        .await
}

/// Publishes one second after the previous event, so ordering is deterministic.
async fn request_share(
    server: &TestServer,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
) -> Request {
    server.clock.advance(1);
    let reservation: SkillUploadReserveResponse =
        expect(reserve(client, name, skill_id).await, StatusCode::CREATED).json();
    let version: SkillVersionDto =
        expect(finalize(client, &reservation, name).await, StatusCode::OK).json();
    assert_eq!(version.status, ApiSkillVersionStatus::Pending);
    Request {
        skill_id: reservation.skill_id,
        version_id: reservation.version_id,
    }
}

async fn console_detail(admin: &TestClient, skill_id: &str) -> AdminSkillDetailResponse {
    expect(
        admin.get(&format!("/admin/api/skills/{skill_id}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn lock_of(admin: &TestClient, request: &Request) -> i64 {
    console_detail(admin, &request.skill_id)
        .await
        .versions
        .iter()
        .find(|v| v.id == request.version_id)
        .expect("version")
        .version
}

async fn approve(admin: &TestClient, request: &Request) -> TestResponse {
    let version = lock_of(admin, request).await;
    admin
        .post_json(
            &format!("{}/approve", request.console()),
            &AdminSkillApproveRequest {
                version,
                scope: None,
                group_id: None,
                target_group_ids: None,
            },
        )
        .await
}

fn transition(version: i64, reason: Option<&str>) -> AdminStateTransitionRequest {
    AdminStateTransitionRequest {
        version,
        reason: reason.map(str::to_owned),
    }
}

async fn reject(server: &TestServer, admin: &TestClient, request: &Request, reason: &str) {
    server.clock.advance(1);
    let version = lock_of(admin, request).await;
    expect(
        admin
            .post_json(
                &format!("{}/reject", request.console()),
                &transition(version, Some(reason)),
            )
            .await,
        StatusCode::OK,
    );
}

/// Downloads the version: the server delivers the archive plaintext when it may.
async fn fetch(client: &TestClient, request: &Request) -> TestResponse {
    client.get(&format!("{}/content", request.app())).await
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

async fn app_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    // These accounts stay in use across the clock jumps; only records age here (ADR-0047).
    sqlx::query("UPDATE users SET last_active_at = ? WHERE login_id = ?")
        .bind(synapse_lab_domain::format_unix_utc(server.clock.now_unix()))
        .bind(login_id)
        .execute(&server.db)
        .await
        .unwrap();
    let auth: AuthLoginResponse = expect(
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
            .await,
        StatusCode::OK,
    )
    .json();
    server.client().with_bearer(auth.session.access_token)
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

/// A console session for `login_id` holding exactly `role`.
async fn role_session(
    server: &TestServer,
    admin: &TestClient,
    login_id: &str,
    password: &str,
    role: &str,
) -> TestClient {
    let user = user_row(admin, login_id).await;
    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&user.id)
        .execute(&server.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO admin_roles (user_id, role, granted_at) VALUES (?, ?, '2026-12-01T00:00:00Z')",
    )
    .bind(&user.id)
    .bind(role)
    .execute(&server.db)
    .await
    .unwrap();
    console_login(server, login_id, password).await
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

async fn delete_with<T: Serialize>(client: &TestClient, path: &str, body: &T) -> TestResponse {
    client
        .request(
            Method::DELETE,
            path,
            Some(&serde_json::to_string(body).unwrap()),
        )
        .await
}

async fn history(admin: &TestClient, query: &str) -> ApprovalHistoryListResponse {
    expect(
        admin.get(&format!("{HISTORY}{query}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn timeline(admin: &TestClient, skill_id: &str) -> ApprovalHistoryDetailResponse {
    expect(
        admin.get(&format!("{HISTORY}/skill/{skill_id}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn count(server: &TestServer, sql: &str) -> i64 {
    let (n,): (i64,) = sqlx::query_as(sql).fetch_one(&server.db).await.unwrap();
    n
}

async fn audit_count(server: &TestServer, action: &str) -> i64 {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE action = ?")
        .bind(action)
        .fetch_one(&server.db)
        .await
        .unwrap();
    n
}

/// TEST-APR-004: an unapproved version cannot be obtained by any path, its owner can follow it,
/// and the console can read it only through the audited plaintext view.
#[tokio::test]
async fn test_apr_004_unapproved_version_is_unreachable() {
    let w = world().await;
    let request = request_share(&w.server, &w.alice, "corp.hidden", None).await;
    let skill_url = format!("/v1/synapse-lab/skills/{}", request.skill_id);

    // Another user sees nothing at all, by any route.
    let catalog: SkillListResponse = w.bob.get("/v1/synapse-lab/skills").await.json();
    assert!(catalog.items.is_empty());
    let mine: SkillListResponse = w.bob.get("/v1/synapse-lab/skills?mine=true").await.json();
    assert!(mine.items.is_empty());
    for resp in [
        w.bob.get(&skill_url).await,
        w.bob.get(&format!("{}/content", request.app())).await,
        fetch(&w.bob, &request).await,
        reserve(&w.bob, "corp.hidden", Some(&request.skill_id)).await,
        w.bob
            .post_json(&format!("{}/withdraw", request.app()), &json!({}))
            .await,
        w.bob
            .post_json(
                &format!("{skill_url}/deletion-requests"),
                &json!({ "reason": "peek" }),
            )
            .await,
    ] {
        refused(resp, StatusCode::NOT_FOUND, "not_found");
    }

    // The owner follows the request but gets neither content nor key.
    let own: SkillListResponse = w.alice.get("/v1/synapse-lab/skills?mine=true").await.json();
    assert_eq!(own.items.len(), 1);
    assert_eq!(own.items[0].latest_version_id, None);
    let latest = own.items[0].latest_request.as_ref().expect("own request");
    assert_eq!(latest.status, ApiSkillVersionStatus::Pending);
    assert_eq!(latest.version_id, request.version_id);
    let catalog: SkillListResponse = w.alice.get("/v1/synapse-lab/skills").await.json();
    assert!(
        catalog.items.is_empty(),
        "the shared catalog is the same for the owner"
    );
    let detail: SkillDetailResponse = w.alice.get(&skill_url).await.json();
    assert_eq!(detail.versions[0].status, ApiSkillVersionStatus::Pending);
    refused(
        w.alice.get(&format!("{}/content", request.app())).await,
        StatusCode::FORBIDDEN,
        "version_not_approved",
    );
    refused(
        fetch(&w.alice, &request).await,
        StatusCode::FORBIDDEN,
        "version_not_approved",
    );
    // Administrators are bound by the same rules on the app API.
    let admin_app = app_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    refused(
        fetch(&admin_app, &request).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    assert_eq!(audit_count(&w.server, "skill.key_issue").await, 0);

    // The console reads the content through the audited plaintext view.
    let file: AdminSkillFileContentResponse = expect(
        w.admin
            .get(&format!(
                "{}/files?skill=corp-review&path=scripts%2Fcheck.sh",
                request.console()
            ))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(file.content.as_deref(), Some(SCRIPT));
    assert_eq!(audit_count(&w.server, "skill.plaintext_view").await, 1);
    let console = console_detail(&w.admin, &request.skill_id).await;
    assert_eq!(console.skill.pending_version_count, 1);
    assert_eq!(console.skill.approved_version_count, 0);
    assert_eq!(console.versions[0].status, ApiSkillVersionStatus::Pending);
    assert_eq!(
        console.versions[0].published_by_login_id.as_deref(),
        Some("alice.dev")
    );
    assert_eq!(console.versions[0].skills[0].files[0].sha256.len(), 64);
}

/// TEST-APR-005: approval shares with every approved user, rejection needs a reason the owner can
/// read, requests can be withdrawn, one is pending per skill, earlier approved versions stay
/// usable, and an administrator may approve their own request with both identities recorded.
#[tokio::test]
async fn test_apr_005_decisions_and_request_lifecycle() {
    let w = world().await;
    let v1 = request_share(&w.server, &w.alice, "corp.flow", None).await;
    let skill_url = format!("/v1/synapse-lab/skills/{}", v1.skill_id);

    // There is no limit on how many skills one user has waiting; the limit is per skill.
    for i in 0..3 {
        request_share(&w.server, &w.alice, &format!("corp.extra-{i}"), None).await;
    }
    refused(
        reserve(&w.alice, "corp.flow", Some(&v1.skill_id)).await,
        StatusCode::CONFLICT,
        "skill_review_pending",
    );

    refused(
        w.admin
            .post_json(
                &format!("{}/approve", v1.console()),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: Some("group".into()),
                    group_id: None,
                    target_group_ids: None,
                },
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                &format!("{}/reject", v1.console()),
                &transition(1, Some(" ")),
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                &format!("{}/block", v1.console()),
                &transition(1, Some("not approved yet")),
            )
            .await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );

    // Default approval: no scope designated, so every approved user receives a key.
    w.server.clock.advance(1);
    let approved: AdminSkillDetailResponse =
        expect(approve(&w.admin, &v1).await, StatusCode::OK).json();
    assert_eq!(approved.versions[0].status, ApiSkillVersionStatus::Active);
    expect(fetch(&w.bob, &v1).await, StatusCode::OK);
    let catalog: SkillListResponse = w.bob.get("/v1/synapse-lab/skills").await.json();
    assert_eq!(catalog.items.len(), 1);
    assert_eq!(catalog.items[0].visibility, "org");
    assert!(catalog.items[0].latest_request.is_none());
    refused(
        approve(&w.admin, &v1).await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );

    // A pending second version changes nothing for other users.
    let v2 = request_share(&w.server, &w.alice, "corp.flow", Some(&v1.skill_id)).await;
    let seen: SkillDetailResponse = w.bob.get(&skill_url).await.json();
    assert_eq!(seen.versions.len(), 1);
    expect(fetch(&w.bob, &v1).await, StatusCode::OK);
    refused(fetch(&w.bob, &v2).await, StatusCode::NOT_FOUND, "not_found");

    // Rejection: the owner reads the reason, nobody else sees the version.
    reject(&w.server, &w.admin, &v2, "스크립트 설명 필요").await;
    let own: SkillDetailResponse = w.alice.get(&skill_url).await.json();
    assert_eq!(own.versions[0].status, ApiSkillVersionStatus::Rejected);
    assert_eq!(
        own.versions[0].rejection_reason.as_deref(),
        Some("스크립트 설명 필요")
    );
    let mine: SkillListResponse = w
        .alice
        .get("/v1/synapse-lab/skills?mine=true&q=flow")
        .await
        .json();
    assert_eq!(
        mine.items[0]
            .latest_request
            .as_ref()
            .unwrap()
            .rejection_reason
            .as_deref(),
        Some("스크립트 설명 필요")
    );
    assert_eq!(
        mine.items[0].latest_version_id.as_deref(),
        Some(v1.version_id.as_str())
    );
    let seen = w.bob.get(&skill_url).await;
    assert!(!String::from_utf8_lossy(&seen.body).contains("스크립트 설명 필요"));
    expect(fetch(&w.bob, &v1).await, StatusCode::OK);
    refused(
        approve(&w.admin, &v2).await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );

    // Withdrawal ends a request and invalidates a decision made on the older state.
    let v3 = request_share(&w.server, &w.alice, "corp.flow", Some(&v1.skill_id)).await;
    refused(
        w.bob
            .post_json(&format!("{}/withdraw", v1.app()), &json!({}))
            .await,
        StatusCode::FORBIDDEN,
        "not_skill_owner",
    );
    let seen_lock = lock_of(&w.admin, &v3).await;
    w.server.clock.advance(1);
    let withdrawn: SkillVersionDto = expect(
        w.alice
            .post_json(&format!("{}/withdraw", v3.app()), &json!({}))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(withdrawn.status, ApiSkillVersionStatus::Withdrawn);
    refused(
        w.admin
            .post_json(
                &format!("{}/approve", v3.console()),
                &AdminSkillApproveRequest {
                    version: seen_lock,
                    scope: Some("org".into()),
                    group_id: None,
                    target_group_ids: None,
                },
            )
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    refused(
        w.alice
            .post_json(&format!("{}/withdraw", v3.app()), &json!({}))
            .await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );

    // An owner who is not ACTIVE cannot be approved, but can be rejected.
    let v4 = request_share(&w.server, &w.alice, "corp.flow", Some(&v1.skill_id)).await;
    let alice_row = user_row(&w.admin, "alice.dev").await;
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", alice_row.id),
                &transition(alice_row.version, Some("leave")),
            )
            .await,
        StatusCode::OK,
    );
    refused(
        approve(&w.admin, &v4).await,
        StatusCode::CONFLICT,
        "owner_not_active",
    );
    reject(&w.server, &w.admin, &v4, "게시자 철회").await;

    // An administrator publishes through the same process and may approve it.
    let admin_app = app_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    let own = request_share(&w.server, &admin_app, "corp.by-admin", None).await;
    w.server.clock.advance(1);
    expect(approve(&w.admin, &own).await, StatusCode::OK);
    let flow = timeline(&w.admin, &own.skill_id).await;
    let steps: Vec<_> = flow
        .entries
        .iter()
        .map(|e| (e.action, e.actor_login_id.as_deref()))
        .collect();
    assert_eq!(
        steps,
        vec![
            (ApiApprovalAction::Requested, Some("sysadmin")),
            (ApiApprovalAction::Approved, Some("sysadmin")),
        ]
    );
    let list = history(&w.admin, "?targetType=skill&q=by-admin").await;
    assert_eq!(
        list.items[0].publisher_login_id.as_deref(),
        Some("sysadmin")
    );
    assert_eq!(list.items[0].actor_login_id.as_deref(), Some("sysadmin"));

    for (action, times) in [
        ("skill.version_approve", 2),
        ("skill.version_reject", 2),
        ("skill.version_withdraw", 1),
    ] {
        assert_eq!(audit_count(&w.server, action).await, times, "{action}");
    }
}

/// TEST-APR-006: only one of two concurrent decisions succeeds, and a state change that cannot be
/// recorded in both the history and the audit log does not happen.
#[tokio::test]
async fn test_apr_006_concurrent_decisions_and_atomic_records() {
    let w = world().await;
    let request = request_share(&w.server, &w.alice, "corp.race", None).await;
    let other = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    let version = lock_of(&w.admin, &request).await;
    let approve_url = format!("{}/approve", request.console());
    let reject_url = format!("{}/reject", request.console());
    let approve_body = AdminSkillApproveRequest {
        version,
        scope: None,
        group_id: None,
        target_group_ids: None,
    };
    let reject_body = transition(version, Some("no"));
    let (a, b) = tokio::join!(
        w.admin.post_json(&approve_url, &approve_body),
        other.post_json(&reject_url, &reject_body),
    );
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    assert_eq!(
        count(
            &w.server,
            "SELECT COUNT(*) FROM skill_review_history WHERE action IN ('APPROVED', 'REJECTED')"
        )
        .await,
        1
    );

    for (table, column) in [
        ("audit_logs", "NEW.action LIKE 'skill.%'"),
        ("skill_review_history", "1"),
    ] {
        sqlx::query(&format!(
            "CREATE TRIGGER deny_publish_{table} BEFORE INSERT ON {table} WHEN {column} \
             BEGIN SELECT RAISE(ABORT, 'denied'); END"
        ))
        .execute(&w.server.db)
        .await
        .unwrap();

        let blobs_before = collect_blob_files(&w.server.blob_dir).len();
        let name = format!("corp.atomic-{}", table.replace('_', "-"));
        let reservation: SkillUploadReserveResponse =
            expect(reserve(&w.alice, &name, None).await, StatusCode::CREATED).json();
        expect(
            finalize(&w.alice, &reservation, &name).await,
            StatusCode::INTERNAL_SERVER_ERROR,
        );
        let (skills,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM skills WHERE id = ?")
            .bind(&reservation.skill_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
        assert_eq!(skills, 0, "{table}: nothing is stored");
        assert_eq!(
            collect_blob_files(&w.server.blob_dir).len(),
            blobs_before + 1,
            "{table}: only the staged upload remains"
        );

        sqlx::query(&format!("DROP TRIGGER deny_publish_{table}"))
            .execute(&w.server.db)
            .await
            .unwrap();
        w.server.clock.advance(1);
        expect(
            finalize(&w.alice, &reservation, &name).await,
            StatusCode::OK,
        );
        let pending = Request {
            skill_id: reservation.skill_id,
            version_id: reservation.version_id,
        };

        sqlx::query(&format!(
            "CREATE TRIGGER deny_decision_{table} BEFORE INSERT ON {table} WHEN {column} \
             BEGIN SELECT RAISE(ABORT, 'denied'); END"
        ))
        .execute(&w.server.db)
        .await
        .unwrap();
        expect(
            approve(&w.admin, &pending).await,
            StatusCode::INTERNAL_SERVER_ERROR,
        );
        let lock = lock_of(&w.admin, &pending).await;
        expect(
            w.admin
                .post_json(
                    &format!("{}/reject", pending.console()),
                    &transition(lock, Some("no")),
                )
                .await,
            StatusCode::INTERNAL_SERVER_ERROR,
        );
        expect(
            w.alice
                .post_json(&format!("{}/withdraw", pending.app()), &json!({}))
                .await,
            StatusCode::INTERNAL_SERVER_ERROR,
        );
        let state = console_detail(&w.admin, &pending.skill_id).await;
        assert_eq!(state.versions[0].status, ApiSkillVersionStatus::Pending);
        assert_eq!(state.versions[0].version, lock);
        refused(
            fetch(&w.bob, &pending).await,
            StatusCode::NOT_FOUND,
            "not_found",
        );
        sqlx::query(&format!("DROP TRIGGER deny_decision_{table}"))
            .execute(&w.server.db)
            .await
            .unwrap();
    }
}

/// TEST-APR-007: the queue, pending count and skill history follow the role table, auditors only
/// read, polling the count never keeps a session alive, and filters and pages are exact.
#[tokio::test]
async fn test_apr_007_queue_counts_history_and_roles() {
    let w = world().await;
    let first = request_share(&w.server, &w.alice, "corp.queue-a", None).await;
    w.server.clock.advance(1);
    expect(approve(&w.admin, &first).await, StatusCode::OK);
    let update = request_share(&w.server, &w.alice, "corp.queue-a", Some(&first.skill_id)).await;
    let second = request_share(&w.server, &w.alice, "corp.queue-b", None).await;

    let queue: AdminSkillReviewListResponse = w.admin.get(QUEUE).await.json();
    let rows: Vec<_> = queue
        .items
        .iter()
        .map(|i| (i.version_id.as_str(), i.request_kind))
        .collect();
    assert_eq!(
        rows,
        vec![
            (second.version_id.as_str(), ApiSkillRequestKind::NewSkill),
            (update.version_id.as_str(), ApiSkillRequestKind::NewVersion),
        ]
    );
    assert!(queue.items[0].has_scripts);
    assert_eq!(queue.items[0].owner_login_id, "alice.dev");
    assert_eq!(queue.items[0].owner_status, ApiUserStatus::Active);
    let found: AdminSkillReviewListResponse =
        w.admin.get(&format!("{QUEUE}?q=QUEUE-B")).await.json();
    assert_eq!(found.items.len(), 1);

    // 60 more pending requests: the count is exact and pages visit each request once.
    let alice_row = user_row(&w.admin, "alice.dev").await;
    for i in 0..60 {
        let skill = format!("pkg_seed_{:02}", (i * 37) % 60);
        sqlx::query("INSERT INTO skills (id, owner_id, name, created_at) VALUES (?, ?, ?, ?)")
            .bind(&skill)
            .bind(&alice_row.id)
            .bind(format!("seed.skill-{i:02}"))
            .bind("2026-10-01T00:00:00Z")
            .execute(&w.server.db)
            .await
            .unwrap();
        sqlx::query(
            r#"INSERT INTO skill_versions
               (id, skill_id, bundle_digest, archive_sha256, blob_sha256, compressed_bytes,
                manifest_json, wrapped_key_json, status, created_at)
               SELECT ?, ?, bundle_digest, archive_sha256, blob_sha256, compressed_bytes,
                      manifest_json, wrapped_key_json, 'PENDING', ?
               FROM skill_versions WHERE id = ?"#,
        )
        .bind(format!("ver_seed_{:02}", (i * 23) % 60))
        .bind(&skill)
        .bind(format!("2026-10-{:02}T00:00:00Z", 1 + i / 10))
        .bind(&first.version_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    }
    let summary: ApprovalSummaryResponse = w.admin.get(SUMMARY).await.json();
    assert_eq!(summary.pending_skills, Some(62));
    let page: AdminSkillReviewListResponse = w.admin.get(QUEUE).await.json();
    assert_eq!(page.items.len(), 50);
    let rest: AdminSkillReviewListResponse = w
        .admin
        .get(&format!("{QUEUE}?cursor={}", page.next_cursor.unwrap()))
        .await
        .json();
    assert_eq!(rest.next_cursor, None);
    // Every page states the whole queue's size.
    assert_eq!((page.total, rest.total), (62, 62));
    // Filters narrow the total: the request kinds split the queue, and a day holds ten seeds.
    let of = |kind: &'static str| {
        let admin = w.admin.clone();
        async move {
            admin
                .get(&format!("{QUEUE}?kind={kind}"))
                .await
                .json::<AdminSkillReviewListResponse>()
                .total
        }
    };
    let (new_skill, new_version) = (of("new_skill").await, of("new_version").await);
    assert_eq!(new_skill + new_version, 62);
    assert!(
        new_skill >= 60,
        "the seeded skills have no approved version"
    );
    let day: AdminSkillReviewListResponse = w
        .admin
        .get(&format!(
            "{QUEUE}?from=2026-10-03T00:00:00Z&to=2026-10-03T23:59:59Z"
        ))
        .await
        .json();
    assert_eq!((day.items.len(), day.total), (10, 10));
    for bad in ["kind=old", "from=yesterday"] {
        assert_eq!(
            w.admin.get(&format!("{QUEUE}?{bad}")).await.status,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    let unique: std::collections::HashSet<_> = page
        .items
        .iter()
        .chain(&rest.items)
        .map(|i| i.version_id.clone())
        .collect();
    assert_eq!(unique.len(), 62);

    // Blocking and unblocking are history too.
    reject(&w.server, &w.admin, &second, "설명 부족").await;
    w.server.clock.advance(1);
    let lock = lock_of(&w.admin, &first).await;
    expect(
        w.admin
            .post_json(
                &format!("{}/block", first.console()),
                &transition(lock, Some("취약점")),
            )
            .await,
        StatusCode::OK,
    );
    w.server.clock.advance(1);
    expect(
        w.admin
            .post_json(
                &format!("{}/unblock", first.console()),
                &transition(lock + 1, None),
            )
            .await,
        StatusCode::OK,
    );

    use ApiApprovalAction::{Approved, Blocked, Rejected, Requested, Unblocked};
    let skills = history(&w.admin, "?targetType=skill").await;
    let actions: Vec<_> = skills.items.iter().map(|i| i.action).collect();
    assert_eq!(actions, vec![Unblocked, Blocked, Rejected, Approved]);
    assert_eq!(skills.items[0].target_type, ApiApprovalTargetType::Skill);
    assert_eq!(skills.items[0].target_name.as_deref(), Some("corp.queue-a"));
    assert_eq!(
        skills.items[0].version_id.as_deref(),
        Some(first.version_id.as_str())
    );
    assert_eq!(
        skills.items[0].publisher_login_id.as_deref(),
        Some("alice.dev")
    );
    assert_eq!(skills.items[0].target_login_id, None);
    assert_eq!(
        history(&w.admin, "?targetType=skill&action=BLOCKED")
            .await
            .items
            .len(),
        1
    );
    assert_eq!(history(&w.admin, "?q=queue-b").await.items.len(), 1);

    // Without a target type, a system administrator sees users and skills together, newest first.
    let all = history(&w.admin, "").await;
    assert_eq!(
        all.items.len(),
        6,
        "two user approvals and four skill decisions"
    );
    assert!(all
        .items
        .windows(2)
        .all(|p| p[0].created_at >= p[1].created_at));

    let flow = timeline(&w.admin, &first.skill_id).await;
    assert_eq!(flow.target_type, ApiApprovalTargetType::Skill);
    assert_eq!(flow.name.as_deref(), Some("corp.queue-a"));
    assert!(flow.user.is_none());
    let target = flow.skill.as_ref().unwrap();
    assert_eq!(target.owner_login_id.as_deref(), Some("alice.dev"));
    assert_eq!(target.department.as_deref(), Some("Engineering"));
    assert_eq!(target.versions.len(), 2);
    let steps: Vec<_> = flow.entries.iter().map(|e| e.action).collect();
    assert_eq!(
        steps,
        vec![Requested, Approved, Requested, Blocked, Unblocked]
    );

    // Roles: SkillAdmin decides and reads skill history; auditors only read; UserAdmin neither.
    let skill_admin =
        role_session(&w.server, &w.admin, "bob.dev", BOB_PASSWORD, "SKILL_ADMIN").await;
    expect(skill_admin.get(QUEUE).await, StatusCode::OK);
    let own: ApprovalSummaryResponse = skill_admin.get(SUMMARY).await.json();
    assert_eq!((own.pending_users, own.pending_skills), (None, Some(61)));
    assert!(history(&skill_admin, "")
        .await
        .items
        .iter()
        .all(|i| i.target_type == ApiApprovalTargetType::Skill));
    refused(
        skill_admin.get(&format!("{HISTORY}?targetType=user")).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    w.server.clock.advance(1);
    expect(approve(&skill_admin, &update).await, StatusCode::OK);

    let waiting = request_share(&w.server, &w.alice, "corp.queue-c", None).await;
    let auditor = role_session(&w.server, &w.admin, "bob.dev", BOB_PASSWORD, "AUDITOR").await;
    assert!(!history(&auditor, "?targetType=skill")
        .await
        .items
        .is_empty());
    expect(
        auditor
            .get(&format!("{HISTORY}/skill/{}", first.skill_id))
            .await,
        StatusCode::OK,
    );
    let none: ApprovalSummaryResponse = auditor.get(SUMMARY).await.json();
    assert_eq!(none.pending_skills, None);
    let user_admin = role_session(&w.server, &w.admin, "bob.dev", BOB_PASSWORD, "USER_ADMIN").await;
    refused(
        user_admin.get(&format!("{HISTORY}?targetType=skill")).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    refused(
        user_admin
            .get(&format!("{HISTORY}/skill/{}", first.skill_id))
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    assert!(history(&user_admin, "")
        .await
        .items
        .iter()
        .all(|i| i.target_type == ApiApprovalTargetType::User));
    for (role, client) in [
        (
            "AUDITOR",
            role_session(&w.server, &w.admin, "bob.dev", BOB_PASSWORD, "AUDITOR").await,
        ),
        (
            "USER_ADMIN",
            role_session(&w.server, &w.admin, "bob.dev", BOB_PASSWORD, "USER_ADMIN").await,
        ),
    ] {
        refused(client.get(QUEUE).await, StatusCode::FORBIDDEN, "forbidden");
        for (verb, body) in [
            ("approve", json!({ "version": 1 })),
            ("reject", json!({ "version": 1, "reason": "x" })),
        ] {
            let resp = client
                .post_json(&format!("{}/{verb}", waiting.console()), &body)
                .await;
            assert_eq!(resp.status, StatusCode::FORBIDDEN, "{role} {verb}");
        }
    }
    // App tokens never reach the console routes.
    expect(w.alice.get(QUEUE).await, StatusCode::UNAUTHORIZED);

    // Polling the count right up to the idle limit does not extend the session.
    let idle = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    w.server.clock.advance(30 * 60 - 60);
    expect(idle.get(SUMMARY).await, StatusCode::OK);
    w.server.clock.advance(61);
    expect(idle.get(SUMMARY).await, StatusCode::UNAUTHORIZED);
}

/// TEST-APR-008: deleting a skill takes its pending request out of the queue and records the
/// deletion; transferring it keeps the request with the new owner and the original publisher.
#[tokio::test]
async fn test_apr_008_deletion_and_transfer_of_pending_requests() {
    let w = world().await;
    let by_admin = request_share(&w.server, &w.alice, "corp.admin-del", None).await;
    let moved = request_share(&w.server, &w.alice, "corp.moved", None).await;

    w.server.clock.advance(1);
    reauth(&w.admin).await;
    let skill = console_detail(&w.admin, &by_admin.skill_id).await.skill;
    expect(
        delete_with(
            &w.admin,
            &format!("/admin/api/skills/{}", by_admin.skill_id),
            &transition(skill.version, Some("중복 게시")),
        )
        .await,
        StatusCode::NO_CONTENT,
    );
    let queue: AdminSkillReviewListResponse = w.admin.get(QUEUE).await.json();
    assert_eq!(queue.items.len(), 1);
    for (request, action) in [(&by_admin, ApiApprovalAction::Deleted)] {
        let flow = timeline(&w.admin, &request.skill_id).await;
        assert!(flow.target_deleted);
        assert_eq!(flow.entries.last().unwrap().action, action);
        assert_eq!(
            flow.skill.unwrap().versions[0].status,
            ApiSkillVersionStatus::Withdrawn
        );
    }
    // The administrator's deletion is a decision; the owner's own appears in the timeline only.
    let list = history(&w.admin, "?targetType=skill&action=DELETED").await;
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].reason.as_deref(), Some("중복 게시"));
    assert!(list.items[0].target_deleted);

    // Owner change: the request stays, the new owner handles it, the publisher is still alice.
    let skill = console_detail(&w.admin, &moved.skill_id).await.skill;
    expect(
        w.admin
            .patch_json(
                &format!("/admin/api/skills/{}/owner", moved.skill_id),
                &AdminSkillOwnerUpdateRequest {
                    version: skill.version,
                    owner_login_id: "bob.dev".into(),
                },
            )
            .await,
        StatusCode::OK,
    );
    // Visibility follows the publisher (ADR-0017): the new owner can neither see nor withdraw
    // the previous owner's pending version.
    refused(
        w.bob
            .post_json(&format!("{}/withdraw", moved.app()), &json!({}))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    let queue: AdminSkillReviewListResponse = w.admin.get(QUEUE).await.json();
    assert_eq!(queue.items[0].owner_login_id, "bob.dev");
    assert!(queue.items[0].is_contribution);
    reject(&w.server, &w.admin, &moved, "새 소유자 확인용").await;
    let seen: SkillDetailResponse = w
        .alice
        .get(&format!("/v1/synapse-lab/skills/{}", moved.skill_id))
        .await
        .json();
    assert_eq!(
        seen.versions[0].rejection_reason.as_deref(),
        Some("새 소유자 확인용")
    );
    let flow = timeline(&w.admin, &moved.skill_id).await;
    assert_eq!(flow.entries[0].actor_login_id.as_deref(), Some("alice.dev"));
    let list = history(&w.admin, "?q=corp.moved").await;
    assert_eq!(
        list.items[0].publisher_login_id.as_deref(),
        Some("alice.dev")
    );

    // Disposing an account withdraws the pending requests of its skills.
    let disposed = request_share(&w.server, &w.bob, "corp.moved", Some(&moved.skill_id)).await;
    w.server.clock.advance(1);
    reauth(&w.admin).await;
    let bob_row = user_row(&w.admin, "bob.dev").await;
    expect(
        delete_with(
            &w.admin,
            &format!("/admin/api/users/{}", bob_row.id),
            &AdminUserDeleteRequest {
                version: bob_row.version,
                reason: "퇴사".into(),
                asset_disposition: AssetDisposition::Dispose,
                transfer_to_user_id: None,
            },
        )
        .await,
        StatusCode::NO_CONTENT,
    );
    let queue: AdminSkillReviewListResponse = w.admin.get(QUEUE).await.json();
    assert!(queue.items.is_empty());
    let flow = timeline(&w.admin, &disposed.skill_id).await;
    assert_eq!(
        flow.entries.last().unwrap().action,
        ApiApprovalAction::Deleted
    );
    assert_eq!(flow.skill.unwrap().owner_login_id, None);
}

/// TEST-APR-009: versions from before approval existed keep working; they have no backfilled
/// history.
#[tokio::test]
async fn test_apr_009_versions_without_history_keep_working() {
    let w = world().await;
    let legacy = request_share(&w.server, &w.alice, "corp.legacy", None).await;
    approve_version(&w.admin, &legacy.skill_id, &legacy.version_id).await;
    // Reduce it to what an upgraded installation holds.
    for sql in [
        "DELETE FROM skill_review_history",
        "UPDATE skill_versions SET published_by = NULL",
    ] {
        sqlx::query(sql).execute(&w.server.db).await.unwrap();
    }

    expect(fetch(&w.bob, &legacy).await, StatusCode::OK);
    assert!(timeline(&w.admin, &legacy.skill_id)
        .await
        .entries
        .is_empty());
    let lock = lock_of(&w.admin, &legacy).await;
    expect(
        w.admin
            .post_json(
                &format!("{}/block", legacy.console()),
                &transition(lock, Some("점검")),
            )
            .await,
        StatusCode::OK,
    );
    let list = history(&w.admin, "?targetType=skill").await;
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].publisher_login_id, None);
}

const BULK_APPROVE: &str = "/admin/api/skills/bulk-approve";

fn bulk_item(request: &Request, version: i64) -> AdminSkillBulkApproveItemDto {
    AdminSkillBulkApproveItemDto {
        skill_id: request.skill_id.clone(),
        version_id: request.version_id.clone(),
        version,
        group_id: None,
    }
}

/// TEST-APR-010: bulk approval decides each version on its own, answers with one outcome per
/// item in request order, and records each like a single approval under its own audit action.
#[tokio::test]
async fn test_apr_010_bulk_approval_outcomes_per_version() {
    let w = world().await;
    let ok_a = request_share(&w.server, &w.alice, "corp.bulk-a", None).await;
    let ok_b = request_share(&w.server, &w.alice, "corp.bulk-b", None).await;
    let stale = request_share(&w.server, &w.alice, "corp.bulk-stale", None).await;
    let decided = request_share(&w.server, &w.alice, "corp.bulk-decided", None).await;
    let inactive = request_share(&w.server, &w.bob, "corp.bulk-inactive", None).await;
    let mut items = Vec::new();
    for request in [&ok_a, &stale, &decided, &inactive, &ok_b] {
        items.push(bulk_item(request, lock_of(&w.admin, request).await));
    }
    items[1].version += 7;
    items.push(AdminSkillBulkApproveItemDto {
        skill_id: ok_a.skill_id.clone(),
        version_id: "ver_missing".into(),
        version: 1,
        group_id: None,
    });

    // Only those who decide skill requests may use it, and one call holds one page at most.
    let user_admin = role_session(&w.server, &w.admin, "bob.dev", BOB_PASSWORD, "USER_ADMIN").await;
    refused(
        user_admin
            .post_json(
                BULK_APPROVE,
                &AdminSkillBulkApproveRequest {
                    items: items.clone(),
                },
            )
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    refused(
        w.admin
            .post_json(
                BULK_APPROVE,
                &AdminSkillBulkApproveRequest {
                    items: vec![bulk_item(&ok_a, 1); 51],
                },
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(
        audit_count(&w.server, "skill.version_bulk_approve").await,
        0
    );

    reject(&w.server, &w.admin, &decided, "중복").await;
    items[2].version += 1;
    let bob_row = user_row(&w.admin, "bob.dev").await;
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/revoke", bob_row.id),
                &transition(bob_row.version, Some("leave")),
            )
            .await,
        StatusCode::OK,
    );

    w.server.clock.advance(1);
    let res: AdminSkillBulkApproveResponse = expect(
        w.admin
            .post_json(
                BULK_APPROVE,
                &AdminSkillBulkApproveRequest {
                    items: items.clone(),
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    let outcomes: Vec<_> = res
        .results
        .iter()
        .map(|r| (r.version_id.as_str(), r.ok, r.error_code.as_deref()))
        .collect();
    assert_eq!(
        outcomes,
        vec![
            (ok_a.version_id.as_str(), true, None),
            (stale.version_id.as_str(), false, Some("version_conflict")),
            (
                decided.version_id.as_str(),
                false,
                Some("invalid_status_transition")
            ),
            (
                inactive.version_id.as_str(),
                false,
                Some("owner_not_active")
            ),
            (ok_b.version_id.as_str(), true, None),
            ("ver_missing", false, Some("not_found")),
        ]
    );

    // Approved versions are shared; refused ones keep waiting, untouched.
    for (request, status) in [
        (&ok_a, ApiSkillVersionStatus::Active),
        (&ok_b, ApiSkillVersionStatus::Active),
        (&stale, ApiSkillVersionStatus::Pending),
        (&decided, ApiSkillVersionStatus::Rejected),
        (&inactive, ApiSkillVersionStatus::Pending),
    ] {
        let detail = console_detail(&w.admin, &request.skill_id).await;
        assert_eq!(detail.versions[0].status, status, "{}", detail.skill.name);
    }
    expect(fetch(&w.alice, &ok_b).await, StatusCode::OK);
    let flow = timeline(&w.admin, &ok_a.skill_id).await;
    let steps: Vec<_> = flow
        .entries
        .iter()
        .map(|e| (e.action, e.actor_login_id.as_deref()))
        .collect();
    assert_eq!(
        steps,
        vec![
            (ApiApprovalAction::Requested, Some("alice.dev")),
            (ApiApprovalAction::Approved, Some("sysadmin")),
        ]
    );
    assert_eq!(
        audit_count(&w.server, "skill.version_bulk_approve").await,
        2
    );
    assert_eq!(audit_count(&w.server, "skill.version_approve").await, 0);
    let queue: AdminSkillReviewListResponse =
        expect(w.admin.get(QUEUE).await, StatusCode::OK).json();
    assert_eq!(queue.total, 2);
}

/// TEST-RET-005: automatic deletion removes only rejected and withdrawn versions past the period,
/// with their key, ciphertext and history; a skill left without versions frees its name.
#[tokio::test]
async fn test_ret_005_expired_skill_requests_are_deleted() {
    let w = world().await;
    let kept = request_share(&w.server, &w.alice, "corp.kept", None).await;
    w.server.clock.advance(1);
    expect(approve(&w.admin, &kept).await, StatusCode::OK);
    let rejected = request_share(&w.server, &w.alice, "corp.kept", Some(&kept.skill_id)).await;
    reject(&w.server, &w.admin, &rejected, "no").await;
    let gone = request_share(&w.server, &w.alice, "corp.gone", None).await;
    w.server.clock.advance(1);
    expect(
        w.alice
            .post_json(&format!("{}/withdraw", gone.app()), &json!({}))
            .await,
        StatusCode::OK,
    );
    let waiting = request_share(&w.server, &w.alice, "corp.waiting", None).await;
    let blocked = request_share(&w.server, &w.alice, "corp.blocked", None).await;
    w.server.clock.advance(1);
    expect(approve(&w.admin, &blocked).await, StatusCode::OK);
    let lock = lock_of(&w.admin, &blocked).await;
    expect(
        w.admin
            .post_json(
                &format!("{}/block", blocked.console()),
                &transition(lock, Some("취약점")),
            )
            .await,
        StatusCode::OK,
    );
    assert_eq!(collect_blob_files(&w.server.blob_dir).len(), 5);

    // Not yet due.
    w.server.clock.advance(89 * DAY);
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 0);

    // A reservation open at deletion time must not bring the removed skill back.
    w.server.clock.advance(2 * DAY);
    let alice = app_login(&w.server, "alice.dev", ALICE_PASSWORD).await;
    let open: SkillUploadReserveResponse = expect(
        reserve(&alice, "corp.gone", Some(&gone.skill_id)).await,
        StatusCode::CREATED,
    )
    .json();

    let admin = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    let disabled = settings(&admin, false).await;
    assert!(!disabled.auto_delete_enabled);
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 0);
    settings(&admin, true).await;

    // A failing audit insert deletes nothing.
    sqlx::query(
        "CREATE TRIGGER deny_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action = 'approval_history.auto_delete' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&w.server.db)
    .await
    .unwrap();
    let before = count(&w.server, "SELECT COUNT(*) FROM skill_versions").await;
    assert!(w.server.try_retention().await.is_err());
    assert_eq!(
        count(&w.server, "SELECT COUNT(*) FROM skill_versions").await,
        before
    );
    sqlx::query("DROP TRIGGER deny_audit")
        .execute(&w.server.db)
        .await
        .unwrap();

    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 2);
    let after = console_detail(&admin, &kept.skill_id).await;
    assert_eq!(after.versions.len(), 1);
    assert_eq!(after.versions[0].id, kept.version_id);
    let flow = timeline(&admin, &kept.skill_id).await;
    assert!(flow
        .entries
        .iter()
        .all(|e| e.version_id.as_deref() == Some(kept.version_id.as_str())));
    expect(
        admin
            .get(&format!("/admin/api/skills/{}", gone.skill_id))
            .await,
        StatusCode::NOT_FOUND,
    );
    expect(
        admin
            .get(&format!("{HISTORY}/skill/{}", gone.skill_id))
            .await,
        StatusCode::NOT_FOUND,
    );
    for survivor in [&waiting, &blocked] {
        assert_eq!(
            console_detail(&admin, &survivor.skill_id)
                .await
                .versions
                .len(),
            1
        );
    }
    // Kept, waiting and blocked ciphertext remain.
    assert_eq!(collect_blob_files(&w.server.blob_dir).len(), 3);
    assert_eq!(
        audit_count(&w.server, "approval_history.auto_delete").await,
        2
    );

    let resp = alice
        .put_bytes(
            &format!("/v1/synapse-lab/skills/uploads/{}/content", open.upload_id),
            b"late upload".to_vec(),
        )
        .await;
    refused(resp, StatusCode::CONFLICT, "upload_already_closed");
    // The freed name can be published again.
    request_share(&w.server, &alice, "corp.gone", None).await;
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 0);
}

async fn settings(admin: &TestClient, auto_delete: bool) -> AdminSettingsDto {
    change_settings(admin, |body| body["autoDeleteEnabled"] = json!(auto_delete)).await
}

/// Saves the current settings with `change` applied to the request body.
async fn change_settings(admin: &TestClient, change: impl FnOnce(&mut Value)) -> AdminSettingsDto {
    let current: AdminSettingsDto = admin.get("/admin/api/settings").await.json();
    let mut body: Value = serde_json::to_value(&current).unwrap();
    change(&mut body);
    expect(
        admin.put_json("/admin/api/settings", &body).await,
        StatusCode::OK,
    )
    .json()
}

/// TEST-RET-008 (skill side): skill versions and skill deletion requests follow the skill approval
/// period alone; the user approval period and the notification periods do not touch them.
#[tokio::test]
async fn test_ret_008_skill_records_follow_the_skill_approval_period() {
    let w = world().await;
    let kept = request_share(&w.server, &w.alice, "corp.kept", None).await;
    w.server.clock.advance(1);
    expect(approve(&w.admin, &kept).await, StatusCode::OK);
    let rejected = request_share(&w.server, &w.alice, "corp.kept", Some(&kept.skill_id)).await;
    reject(&w.server, &w.admin, &rejected, "no").await;

    // 40 days old: the user approval period is far shorter and the notifications shorter still,
    // but the skill period (90 by default) has not passed. The console session does not outlive
    // the wait, so each wait ends with a new sign-in.
    w.server.clock.advance(40 * DAY);
    let admin = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    change_settings(&admin, |body| {
        body["userApprovalRetentionDays"] = json!(1);
        body["readNotificationRetentionDays"] = json!(1);
        body["unreadNotificationRetentionDays"] = json!(1);
    })
    .await;
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 0);

    // Lengthening the user period changes nothing for skills either.
    change_settings(&admin, |body| {
        body["userApprovalRetentionDays"] = json!(365)
    })
    .await;
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 0);

    // Only the skill period decides, and the audit entry records the period that applied.
    let saved = change_settings(&admin, |body| {
        body["skillApprovalRetentionDays"] = json!(30)
    })
    .await;
    assert_eq!(saved.skill_approval_retention_days, 30);
    assert_eq!(saved.user_approval_retention_days, 365);
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 1);
    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'approval_history.auto_delete'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata["retentionDays"], 30);

    // The switch still gates the skill period.
    let alice = app_login(&w.server, "alice.dev", ALICE_PASSWORD).await;
    let second = request_share(&w.server, &alice, "corp.kept", Some(&kept.skill_id)).await;
    reject(&w.server, &admin, &second, "no").await;
    w.server.clock.advance(31 * DAY);
    let admin = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    settings(&admin, false).await;
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 0);
    settings(&admin, true).await;
    assert_eq!(w.server.run_retention().await.skill_versions_deleted, 1);
}

/// TEST-RET-006: a system administrator deletes a skill's decision history after re-entering the
/// password: approved skills keep their approved versions, never-approved skills disappear, and a
/// pending request or a failed audit insert deletes nothing.
#[tokio::test]
async fn test_ret_006_manual_skill_history_deletion() {
    let w = world().await;
    let approved = request_share(&w.server, &w.alice, "corp.history", None).await;
    w.server.clock.advance(1);
    expect(approve(&w.admin, &approved).await, StatusCode::OK);
    let rejected = request_share(
        &w.server,
        &w.alice,
        "corp.history",
        Some(&approved.skill_id),
    )
    .await;
    reject(&w.server, &w.admin, &rejected, "no").await;
    let never = request_share(&w.server, &w.alice, "corp.never", None).await;

    let url = |skill: &str| format!("{HISTORY}/skill/{skill}");
    let body = |version: i64, reason: &str| ApprovalHistoryDeleteRequest {
        version,
        reason: reason.into(),
    };
    let lock = timeline(&w.admin, &approved.skill_id).await.version;

    w.server.clock.advance(6 * 60);
    let admin = console_login(&w.server, "sysadmin", ADMIN_PASSWORD).await;
    w.server.clock.advance(6 * 60);
    refused(
        delete_with(&admin, &url(&approved.skill_id), &body(lock, "정리")).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    for role in ["SKILL_ADMIN", "AUDITOR"] {
        let other = role_session(&w.server, &admin, "bob.dev", BOB_PASSWORD, role).await;
        refused(
            delete_with(&other, &url(&approved.skill_id), &body(lock, "정리")).await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
    }
    reauth(&admin).await;
    refused(
        delete_with(&admin, &url(&approved.skill_id), &body(lock, "  ")).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        delete_with(&admin, &url(&approved.skill_id), &body(lock - 1, "정리")).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    let pending_lock = timeline(&admin, &never.skill_id).await.version;
    refused(
        delete_with(&admin, &url(&never.skill_id), &body(pending_lock, "정리")).await,
        StatusCode::CONFLICT,
        "pending_review_exists",
    );
    refused(
        delete_with(&admin, &url("pkg_missing"), &body(1, "정리")).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    sqlx::query(
        "CREATE TRIGGER deny_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action = 'approval_history.delete' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&w.server.db)
    .await
    .unwrap();
    expect(
        delete_with(&admin, &url(&approved.skill_id), &body(lock, "정리")).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    );
    assert_eq!(timeline(&admin, &approved.skill_id).await.entries.len(), 4);
    assert_eq!(collect_blob_files(&w.server.blob_dir).len(), 3);
    sqlx::query("DROP TRIGGER deny_audit")
        .execute(&w.server.db)
        .await
        .unwrap();

    // Approved skill: history and the rejected version go; sharing keeps working.
    expect(
        delete_with(&admin, &url(&approved.skill_id), &body(lock, "정리")).await,
        StatusCode::NO_CONTENT,
    );
    let after = timeline(&admin, &approved.skill_id).await;
    assert!(after.entries.is_empty());
    assert_eq!(after.skill.unwrap().versions.len(), 1);
    assert_eq!(collect_blob_files(&w.server.blob_dir).len(), 2);
    let bob = app_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    expect(fetch(&bob, &approved).await, StatusCode::OK);
    refused(
        delete_with(
            &admin,
            &url(&approved.skill_id),
            &body(after.version, "again"),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    // Never approved: the skill, its data and its history go, and the name is free.
    reject(&w.server, &admin, &never, "no").await;
    let lock = timeline(&admin, &never.skill_id).await.version;
    expect(
        delete_with(&admin, &url(&never.skill_id), &body(lock, "정리")).await,
        StatusCode::NO_CONTENT,
    );
    expect(
        admin.get(&url(&never.skill_id)).await,
        StatusCode::NOT_FOUND,
    );
    assert_eq!(collect_blob_files(&w.server.blob_dir).len(), 1);
    let alice = app_login(&w.server, "alice.dev", ALICE_PASSWORD).await;
    request_share(&w.server, &alice, "corp.never", None).await;

    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'approval_history.delete' AND target_id = ?",
    )
    .bind(&never.skill_id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata["scope"], "skill");
    assert_eq!(metadata["reason"], "정리");
}
