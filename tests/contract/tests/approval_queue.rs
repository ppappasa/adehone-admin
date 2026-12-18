//! Merged approval queues (issue #61): the console's "all" view of the skill and user queues
//! lists deletion requests together with share requests and sign-ups, newest first, only to
//! those who decide them.
//!
//! TEST-QUE-001: the skill queue merges share and deletion requests; deputies get share requests
//! only.
//! TEST-QUE-002: the user queue merges sign-ups and account deletion requests; only system
//! administrators get deletion requests.
//! TEST-QUE-003: paging a merged queue serves every row exactly once, newest first.
//! TEST-QUE-004: skill deletion requests are approved in bulk after one re-authentication.
//! TEST-QUE-005: account deletion requests are approved in bulk, disposing of owned content.

use std::collections::HashSet;

use http::StatusCode;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_skill_package::sha256_hex;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const SKILL_BULK: &str = "/admin/api/skills/deletion-requests/bulk-approve";
const USER_BULK: &str = "/admin/api/users/deletion-requests/bulk-approve";
const SKILL_QUEUE: &str = "/admin/api/approvals/skill-queue";
const USER_QUEUE: &str = "/admin/api/approvals/user-queue";
const SCRIPT: &str = "#!/bin/sh\necho QUEUED\n";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    bob: TestClient,
    alice_id: String,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser {
        session: a,
        id: alice_id,
    } = alice;
    let ActiveUser { session: b, .. } = bob;
    World {
        alice: server.client().with_bearer(a.access_token),
        bob: server.client().with_bearer(b.access_token),
        alice_id,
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

async fn make_deputy(w: &World, kind: &str) -> TestClient {
    expect(
        w.admin
            .post_json(
                "/admin/api/delegates",
                &DelegateCreateRequest {
                    kind: kind.into(),
                    login_id: "bob.dev".into(),
                    expires_at: None,
                },
            )
            .await,
        StatusCode::CREATED,
    );
    console_login(&w.server, "bob.dev", "BobSkillPass!2026").await
}

struct Published {
    skill_id: String,
    version_id: String,
}

async fn publish(w: &World, client: &TestClient, name: &str) -> Published {
    w.server.clock.advance(1);
    let reservation: SkillUploadReserveResponse = expect(
        client
            .post_json(
                "/v1/synapse-lab/skills/uploads",
                &SkillUploadReserveRequest {
                    name: name.into(),
                    ..Default::default()
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json();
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
    expect(
        client
            .post_json(
                &format!(
                    "/v1/synapse-lab/skills/uploads/{}/finalize",
                    reservation.upload_id
                ),
                &SkillUploadFinalizeRequest {
                    archive_sha256: sha256_hex(&archive),
                    compressed_bytes: archive.len() as u64,
                    release_notes: None,
                },
            )
            .await,
        StatusCode::OK,
    );
    Published {
        skill_id: reservation.skill_id,
        version_id: reservation.version_id,
    }
}

async fn skill_queue(client: &TestClient, query: &str) -> AdminSkillQueueListResponse {
    expect(
        client.get(&format!("{SKILL_QUEUE}{query}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn user_queue(client: &TestClient, query: &str) -> AdminUserQueueListResponse {
    expect(
        client.get(&format!("{USER_QUEUE}{query}")).await,
        StatusCode::OK,
    )
    .json()
}

/// Each row carries exactly the payload its kind names, and its time is that payload's time.
#[track_caller]
fn skill_rows(list: &AdminSkillQueueListResponse) -> Vec<(ApiSkillQueueEntryKind, String)> {
    list.items
        .iter()
        .map(
            |row| match (row.kind, &row.version_request, &row.deletion_request) {
                (ApiSkillQueueEntryKind::Version, Some(v), None) => {
                    assert_eq!(row.requested_at, v.requested_at);
                    (row.kind, v.skill_name.clone())
                }
                (ApiSkillQueueEntryKind::Deletion, None, Some(d)) => {
                    assert_eq!(row.requested_at, d.requested_at);
                    (row.kind, d.skill_name.clone())
                }
                other => panic!("row payload does not match its kind: {other:?}"),
            },
        )
        .collect()
}

#[track_caller]
fn user_rows(list: &AdminUserQueueListResponse) -> Vec<(ApiUserQueueEntryKind, String)> {
    list.items
        .iter()
        .map(|row| match (row.kind, &row.user, &row.deletion_request) {
            (ApiUserQueueEntryKind::Signup, Some(u), None) => {
                assert_eq!(row.requested_at, u.created_at);
                assert_eq!(u.status, ApiUserStatus::Pending);
                (row.kind, u.login_id.clone())
            }
            (ApiUserQueueEntryKind::Deletion, None, Some(d)) => {
                assert_eq!(row.requested_at, d.requested_at);
                (row.kind, d.login_id.clone())
            }
            other => panic!("row payload does not match its kind: {other:?}"),
        })
        .collect()
}

/// TEST-QUE-001
#[tokio::test]
async fn test_que_001_skill_queue_merges_share_and_deletion_requests() {
    let w = world().await;
    let alpha = publish(&w, &w.alice, "corp.alpha").await;
    w.server.clock.advance(1);
    approve_version(&w.admin, &alpha.skill_id, &alpha.version_id).await;
    publish(&w, &w.bob, "corp.beta").await;
    w.server.clock.advance(1);
    expect(
        w.alice
            .post_json(
                &format!(
                    "/v1/synapse-lab/skills/{}/deletion-requests",
                    alpha.skill_id
                ),
                &SkillDeletionRequestCreate {
                    reason: "No longer maintained".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    );

    use ApiSkillQueueEntryKind::{Deletion, Version};
    let all = skill_queue(&w.admin, "").await;
    assert_eq!(
        skill_rows(&all),
        [
            (Deletion, "corp.alpha".into()),
            (Version, "corp.beta".into())
        ]
    );
    assert_eq!(all.total, 2);
    assert_eq!(all.next_cursor, None);

    // The search and the period narrow both kinds, and the total with them.
    let beta = skill_queue(&w.admin, "?q=BETA").await;
    assert_eq!(skill_rows(&beta), [(Version, "corp.beta".into())]);
    assert_eq!(beta.total, 1);
    let by_owner = skill_queue(&w.admin, "?q=alice").await;
    assert_eq!(skill_rows(&by_owner), [(Deletion, "corp.alpha".into())]);
    let latest = &all.items[0].requested_at;
    let since = skill_queue(&w.admin, &format!("?from={latest}")).await;
    assert_eq!(skill_rows(&since), [(Deletion, "corp.alpha".into())]);
    refused(
        w.admin.get(&format!("{SKILL_QUEUE}?cursor=nope")).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    // A skill deputy decides share requests only, so it never sees deletion requests.
    let deputy = make_deputy(&w, "skill").await;
    let theirs = skill_queue(&deputy, "").await;
    assert_eq!(skill_rows(&theirs), [(Version, "corp.beta".into())]);
    assert_eq!(theirs.total, 1);

    // App tokens never work on the admin API.
    refused(
        w.alice.get(SKILL_QUEUE).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
}

/// TEST-QUE-002
#[tokio::test]
async fn test_que_002_user_queue_merges_signups_and_account_deletion_requests() {
    let w = world().await;
    let form: SignupSettingsResponse = w
        .server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    w.server.clock.advance(1);
    expect(
        w.server
            .client()
            .post_json(
                "/v1/synapse-lab/signups",
                &SignupRequest {
                    login_id: "carol.new".into(),
                    password: "CarolStrongPass!99".into(),
                    name: "Carol New".into(),
                    department: None,
                    email: Some("carol@example.com".into()),
                    phone: Some("010-2222-3333".into()),
                    purpose: "Queue verification".into(),
                    group_id: None,
                    terms_version: form.terms_version,
                },
            )
            .await,
        StatusCode::ACCEPTED,
    );
    w.server.clock.advance(1);
    expect(
        w.alice
            .post_json(
                "/v1/synapse-lab/me/deletion-request",
                &UserDeletionRequestCreate {
                    reason: "Leaving the project".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    );

    use ApiUserQueueEntryKind::{Deletion, Signup};
    let all = user_queue(&w.admin, "").await;
    assert_eq!(
        user_rows(&all),
        [(Deletion, "alice.dev".into()), (Signup, "carol.new".into())]
    );
    assert_eq!(all.total, 2);
    let deletion = all.items[0].deletion_request.as_ref().unwrap();
    assert_eq!(deletion.user_id, w.alice_id);
    assert_eq!(deletion.reason, "Leaving the project");

    let carol = user_queue(&w.admin, "?q=Carol").await;
    assert_eq!(user_rows(&carol), [(Signup, "carol.new".into())]);
    assert_eq!(carol.total, 1);

    // A user deputy decides sign-ups only (ADR-0009, ADR-0027).
    let deputy = make_deputy(&w, "user").await;
    let theirs = user_queue(&deputy, "").await;
    assert_eq!(user_rows(&theirs), [(Signup, "carol.new".into())]);
    assert_eq!(theirs.total, 1);
    // A user deputy does not decide skills at all.
    refused(
        deputy.get(SKILL_QUEUE).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

/// TEST-QUE-003: rows of both kinds share timestamps and carry IDs whose order differs from
/// insertion order; walking the cursor serves each once, newest first, with a constant total.
#[tokio::test]
async fn test_que_003_merged_paging_serves_every_row_once() {
    const EACH: usize = 60;
    let server = TestServer::spawn().await;
    let (admin, _, _) = setup_admin_and_users(&server).await;
    let stamp = |i: usize| format!("2026-10-{:02}T00:00:00Z", 1 + i / 7);
    let mut expected = HashSet::new();
    for i in 0..EACH {
        let pending = format!("usr_q{:03}", (i * 37) % EACH);
        sqlx::query(
            "INSERT INTO users (id, login_id, name, status, created_at) VALUES (?, ?, 'Seed', 'PENDING', ?)",
        )
        .bind(&pending)
        .bind(format!("seed.pending{i:03}"))
        .bind(stamp(i))
        .execute(&server.db)
        .await
        .unwrap();
        expected.insert(pending);

        let leaving = format!("usr_l{i:03}");
        sqlx::query(
            "INSERT INTO users (id, login_id, name, status, created_at) VALUES (?, ?, 'Seed', 'ACTIVE', '2026-09-01T00:00:00Z')",
        )
        .bind(&leaving)
        .bind(format!("seed.leaving{i:03}"))
        .execute(&server.db)
        .await
        .unwrap();
        let request = format!("udr_q{:03}", (i * 41) % EACH);
        sqlx::query(
            "INSERT INTO user_deletion_requests (id, user_id, reason, created_at) VALUES (?, ?, 'Seed', ?)",
        )
        .bind(&request)
        .bind(&leaving)
        .bind(stamp(EACH - 1 - i))
        .execute(&server.db)
        .await
        .unwrap();
        expected.insert(request);
    }

    let mut served: Vec<(String, String)> = Vec::new();
    let mut cursor: Option<String> = None;
    for page in 0.. {
        assert!(page < 10, "paging did not end");
        let query = cursor.map(|c| format!("?cursor={c}")).unwrap_or_default();
        let list = user_queue(&admin, &query).await;
        assert_eq!(list.total, 2 * EACH as u64, "every page states the total");
        served.extend(list.items.into_iter().map(|row| {
            let id = match (row.user, row.deletion_request) {
                (Some(u), None) => u.id,
                (None, Some(d)) => d.id,
                other => panic!("row payload does not match its kind: {other:?}"),
            };
            (row.requested_at, id)
        }));
        match list.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }

    let ids: HashSet<&String> = served.iter().map(|(_, id)| id).collect();
    assert_eq!(ids.len(), served.len(), "a row was served twice");
    assert_eq!(
        ids.into_iter().cloned().collect::<HashSet<_>>(),
        expected,
        "a row was never served"
    );
    assert!(
        served.windows(2).all(|pair| pair[0] >= pair[1]),
        "rows are not newest first"
    );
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

async fn count(server: &TestServer, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&server.db).await.unwrap()
}

async fn approved_skill(w: &World, client: &TestClient, name: &str) -> Published {
    let published = publish(w, client, name).await;
    w.server.clock.advance(1);
    approve_version(&w.admin, &published.skill_id, &published.version_id).await;
    published
}

async fn ask_skill_deletion(w: &World, client: &TestClient, skill_id: &str) {
    w.server.clock.advance(1);
    expect(
        client
            .post_json(
                &format!("/v1/synapse-lab/skills/{skill_id}/deletion-requests"),
                &SkillDeletionRequestCreate {
                    reason: "No longer maintained".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    );
}

async fn ask_account_deletion(w: &World, client: &TestClient) {
    w.server.clock.advance(1);
    expect(
        client
            .post_json(
                "/v1/synapse-lab/me/deletion-request",
                &UserDeletionRequestCreate {
                    reason: "Leaving the project".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    );
}

/// TEST-QUE-004: one re-authentication covers the whole request; each item is decided like a
/// single approval and refused on its own; deputies and stale items are refused.
#[tokio::test]
async fn test_que_004_skill_deletions_are_approved_in_bulk() {
    let w = world().await;
    let alpha = approved_skill(&w, &w.alice, "corp.alpha").await;
    let beta = approved_skill(&w, &w.bob, "corp.beta").await;
    let gamma = approved_skill(&w, &w.alice, "corp.gamma").await;
    for (client, skill) in [(&w.alice, &alpha), (&w.bob, &beta), (&w.alice, &gamma)] {
        ask_skill_deletion(&w, client, &skill.skill_id).await;
    }
    let queue: AdminSkillDeletionRequestListResponse = expect(
        w.admin.get("/admin/api/approvals/skill-deletions").await,
        StatusCode::OK,
    )
    .json();
    let item = |skill: &Published, stale: bool| {
        let row = queue
            .items
            .iter()
            .find(|r| r.skill_id == skill.skill_id)
            .unwrap();
        AdminSkillDeletionBulkApproveItemDto {
            skill_id: row.skill_id.clone(),
            request_id: row.id.clone(),
            version: if stale { row.version + 7 } else { row.version },
        }
    };
    let body = AdminSkillDeletionBulkApproveRequest {
        items: vec![
            item(&alpha, false),
            item(&beta, false),
            item(&gamma, true),
            AdminSkillDeletionBulkApproveItemDto {
                skill_id: alpha.skill_id.clone(),
                request_id: "sdr_missing".into(),
                version: 1,
            },
        ],
    };

    // Irreversible, so a recent password re-entry is required before anything happens; the
    // one made while setting up has lapsed.
    w.server.clock.advance(301);
    refused(
        w.admin.post_json(SKILL_BULK, &body).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;
    let deputy = make_deputy(&w, "skill").await;
    refused(
        deputy.post_json(SKILL_BULK, &body).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    let too_many = AdminSkillDeletionBulkApproveRequest {
        items: (0..51).map(|_| item(&alpha, false)).collect(),
    };
    refused(
        w.admin.post_json(SKILL_BULK, &too_many).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    let answer: AdminSkillDeletionBulkApproveResponse =
        expect(w.admin.post_json(SKILL_BULK, &body).await, StatusCode::OK).json();
    let outcomes: Vec<(bool, Option<String>)> = answer
        .results
        .iter()
        .map(|r| (r.ok, r.error_code.clone()))
        .collect();
    assert_eq!(outcomes[0], (true, None));
    assert_eq!(outcomes[1], (true, None));
    assert!(!outcomes[2].0 && outcomes[2].1.is_some(), "{outcomes:?}");
    assert_eq!(outcomes[3], (false, Some("not_found".into())));

    // Approved items are deleted, audited as a bulk decision and notified; the stale one waits.
    for (skill, gone) in [(&alpha, 1), (&beta, 1), (&gamma, 0)] {
        let sql = format!(
            "SELECT COUNT(*) FROM skills WHERE id = '{}' AND deleted_at IS NOT NULL",
            skill.skill_id
        );
        assert_eq!(count(&w.server, &sql).await, gone, "{}", skill.skill_id);
    }
    assert_eq!(
        count(
            &w.server,
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'skill.delete_bulk_approve'"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &w.server,
            "SELECT COUNT(*) FROM notifications WHERE kind = 'skill.deletion_approved'"
        )
        .await,
        2
    );
    let left = skill_queue(&w.admin, "").await;
    assert_eq!(
        skill_rows(&left),
        [(ApiSkillQueueEntryKind::Deletion, "corp.gamma".into())]
    );
}

/// TEST-QUE-005: only a system administrator approves account deletions in bulk; owned content
/// is disposed of; one's own account is refused per item.
#[tokio::test]
async fn test_que_005_account_deletions_are_approved_in_bulk() {
    let w = world().await;
    let owned = approved_skill(&w, &w.alice, "corp.owned").await;
    ask_account_deletion(&w, &w.alice).await;
    ask_account_deletion(&w, &w.bob).await;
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
    ask_account_deletion(&w, &own_app).await;

    let queue: AdminUserDeletionRequestListResponse = expect(
        w.admin.get("/admin/api/approvals/user-deletions").await,
        StatusCode::OK,
    )
    .json();
    let items: Vec<AdminUserDeletionBulkApproveItemDto> = queue
        .items
        .iter()
        .map(|r| AdminUserDeletionBulkApproveItemDto {
            user_id: r.user_id.clone(),
            request_id: r.id.clone(),
            version: r.version,
        })
        .collect();
    assert_eq!(items.len(), 3);
    let body = AdminUserDeletionBulkApproveRequest { items };

    w.server.clock.advance(301);
    refused(
        w.admin.post_json(USER_BULK, &body).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;
    let deputy = make_deputy(&w, "user").await;
    refused(
        deputy.post_json(USER_BULK, &body).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    let answer: AdminUserDeletionBulkApproveResponse =
        expect(w.admin.post_json(USER_BULK, &body).await, StatusCode::OK).json();
    for (row, result) in queue.items.iter().zip(&answer.results) {
        assert_eq!(result.request_id, row.id);
        if row.login_id == "sysadmin" {
            assert_eq!(
                (result.ok, result.error_code.as_deref()),
                (false, Some("self_action_forbidden"))
            );
        } else {
            assert!(result.ok, "{result:?}");
        }
    }

    // Both accounts are gone, the owned skill with them, and the decision is audited as bulk.
    let ids: Vec<String> = queue
        .items
        .iter()
        .filter(|r| r.login_id != "sysadmin")
        .map(|r| format!("'{}'", r.user_id))
        .collect();
    let sql = format!(
        "SELECT COUNT(*) FROM users WHERE id IN ({}) AND status = 'DELETED'",
        ids.join(", ")
    );
    assert_eq!(count(&w.server, &sql).await, 2);
    let sql = format!(
        "SELECT COUNT(*) FROM skills WHERE id = '{}' AND deleted_at IS NOT NULL",
        owned.skill_id
    );
    assert_eq!(count(&w.server, &sql).await, 1);
    assert_eq!(
        count(
            &w.server,
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'user.delete_bulk_approve' AND json_extract(metadata_json, '$.assetDisposition') = 'dispose'"
        )
        .await,
        2
    );
    let left = user_queue(&w.admin, "").await;
    assert_eq!(
        user_rows(&left),
        [(ApiUserQueueEntryKind::Deletion, "sysadmin".into())]
    );
}
