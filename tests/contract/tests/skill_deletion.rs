//! Skill deletion by request and approval (`docs/skill-registry-design.md` 4.6, 5.8, 9.3;
//! ADR-0018).

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use adehone_contract_tests::{TestClient, TestResponse, TestServer};
use adehone_skill_package::sha256_hex;
use http::StatusCode;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const QUEUE: &str = "/admin/api/approvals/skill-deletions";
const SUMMARY: &str = "/admin/api/approvals/summary";
const SCRIPT: &str = "#!/bin/sh\necho DELETABLE\n";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    bob: TestClient,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser { session: a, .. } = alice;
    let ActiveUser { session: b, .. } = bob;
    World {
        alice: server.client().with_bearer(a.access_token),
        bob: server.client().with_bearer(b.access_token),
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

struct Published {
    skill_id: String,
    version_id: String,
}

async fn publish(w: &World, client: &TestClient, name: &str, skill_id: Option<&str>) -> Published {
    w.server.clock.advance(1);
    let reservation: SkillUploadReserveResponse = expect(
        client
            .post_json(
                "/v1/adehone/skills/uploads",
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
    let archive =
        build_valid_bundle_archive(&reservation.skill_id, &reservation.version_id, name, SCRIPT);
    expect(
        client
            .put_bytes(
                &format!(
                    "/v1/adehone/skills/uploads/{}/content",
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
                    "/v1/adehone/skills/uploads/{}/finalize",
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

async fn publish_approved(w: &World, client: &TestClient, name: &str) -> Published {
    let published = publish(w, client, name, None).await;
    w.server.clock.advance(1);
    approve_version(&w.admin, &published.skill_id, &published.version_id).await;
    published
}

async fn ask(client: &TestClient, skill_id: &str, reason: &str) -> TestResponse {
    client
        .post_json(
            &format!("/v1/adehone/skills/{skill_id}/deletion-requests"),
            &SkillDeletionRequestCreate {
                reason: reason.into(),
            },
        )
        .await
}

async fn detail(client: &TestClient, skill_id: &str) -> SkillDetailResponse {
    expect(
        client.get(&format!("/v1/adehone/skills/{skill_id}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn queue(admin: &TestClient) -> AdminSkillDeletionRequestListResponse {
    expect(admin.get(QUEUE).await, StatusCode::OK).json()
}

fn decide_url(skill_id: &str, request_id: &str, action: &str) -> String {
    format!("/admin/api/skills/{skill_id}/deletion-requests/{request_id}/{action}")
}

fn decision(version: i64, reason: Option<&str>) -> AdminStateTransitionRequest {
    AdminStateTransitionRequest {
        version,
        reason: reason.map(str::to_owned),
    }
}

async fn timeline(admin: &TestClient, skill_id: &str) -> ApprovalHistoryDetailResponse {
    expect(
        admin
            .get(&format!("/admin/api/approvals/history/skill/{skill_id}"))
            .await,
        StatusCode::OK,
    )
    .json()
}

async fn notifications(client: &TestClient) -> Vec<NotificationDto> {
    expect(
        client.get("/v1/adehone/notifications").await,
        StatusCode::OK,
    )
    .json::<NotificationListResponse>()
    .items
}

async fn count(w: &World, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&w.server.db)
        .await
        .unwrap()
}

/// TEST-DLR-001: only the owner asks, once at a time, for a skill with an approved version; a
/// pending request keeps the skill in use but blocks new versions; the owner can withdraw it;
/// the owner's direct deletion is gone.
#[tokio::test]
async fn test_dlr_001_owner_requests_and_withdraws() {
    let w = world().await;
    let skill = publish_approved(&w, &w.alice, "corp.removable").await;
    let url = format!("/v1/adehone/skills/{}", skill.skill_id);

    // Not the owner, an empty or overlong reason, a skill nobody approved.
    refused(
        ask(&w.bob, &skill.skill_id, "not mine").await,
        StatusCode::FORBIDDEN,
        "not_skill_owner",
    );
    refused(
        ask(&w.alice, &skill.skill_id, "  ").await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        ask(&w.alice, &skill.skill_id, &"x".repeat(501)).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    let unapproved = publish(&w, &w.alice, "corp.unapproved", None).await;
    refused(
        ask(&w.alice, &unapproved.skill_id, "too early").await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    assert!(detail(&w.alice, &skill.skill_id)
        .await
        .deletion_request
        .is_none());

    w.server.clock.advance(1);
    let created: SkillDeletionRequestResponse = expect(
        ask(&w.alice, &skill.skill_id, "더 이상 유지하지 않습니다").await,
        StatusCode::CREATED,
    )
    .json();
    assert_eq!(created.request.status, ApiDeletionRequestStatus::Pending);
    refused(
        ask(&w.alice, &skill.skill_id, "again").await,
        StatusCode::CONFLICT,
        "deletion_request_pending",
    );

    // Only the owner sees the request; the skill stays in use but takes no new version.
    let mine = detail(&w.alice, &skill.skill_id).await;
    assert_eq!(mine.deletion_request.unwrap().id, created.request.id);
    assert!(detail(&w.bob, &skill.skill_id)
        .await
        .deletion_request
        .is_none());
    expect(
        w.bob
            .get(&format!("{url}/versions/{}/content", skill.version_id))
            .await,
        StatusCode::OK,
    );
    refused(
        w.alice
            .post_json(
                "/v1/adehone/skills/uploads",
                &SkillUploadReserveRequest {
                    skill_id: Some(skill.skill_id.clone()),
                    name: "corp.removable".into(),
                    ..Default::default()
                },
            )
            .await,
        StatusCode::CONFLICT,
        "skill_deletion_pending",
    );
    // The skill administrator's own deletion stays available through the console.
    assert_eq!(queue(&w.admin).await.items.len(), 1);

    // Another user cannot withdraw; the owner can, once.
    let withdraw = format!("{url}/deletion-requests/{}", created.request.id);
    refused(
        w.bob.delete(&withdraw).await,
        StatusCode::FORBIDDEN,
        "not_skill_owner",
    );
    expect(w.alice.delete(&withdraw).await, StatusCode::NO_CONTENT);
    refused(
        w.alice.delete(&withdraw).await,
        StatusCode::CONFLICT,
        "deletion_request_closed",
    );
    refused(
        w.alice
            .delete(&format!("{url}/deletion-requests/sdr_missing"))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    let after = detail(&w.alice, &skill.skill_id).await;
    assert_eq!(
        after.deletion_request.unwrap().status,
        ApiDeletionRequestStatus::Withdrawn
    );
    assert!(queue(&w.admin).await.items.is_empty());
    publish(&w, &w.alice, "corp.removable", Some(&skill.skill_id)).await;

    // The owner has no direct deletion any more.
    assert_eq!(
        w.alice.delete(&url).await.status,
        StatusCode::METHOD_NOT_ALLOWED
    );
    let flow = timeline(&w.admin, &skill.skill_id).await;
    let actions: Vec<_> = flow.entries.iter().map(|e| e.action).collect();
    assert!(actions.contains(&ApiApprovalAction::DeleteRequested));
    assert!(actions.contains(&ApiApprovalAction::DeleteRequestWithdrawn));
    for action in ["skill.delete_request", "skill.delete_withdraw"] {
        assert_eq!(
            count(
                &w,
                &format!("SELECT COUNT(*) FROM audit_logs WHERE action = '{action}'")
            )
            .await,
            1,
            "{action}"
        );
    }
}

/// TEST-DLR-002: approving a deletion request needs a recent re-authentication and the version
/// the administrator saw, then deletes the skill like a direct deletion does and tells the
/// owner; the state, history, audit and notification all land together.
#[tokio::test]
async fn test_dlr_002_approval_deletes_the_skill() {
    let w = world().await;
    let skill = publish_approved(&w, &w.alice, "corp.doomed").await;
    let pending = publish(&w, &w.alice, "corp.doomed", Some(&skill.skill_id)).await;
    let share: SkillShareSummaryDto = expect(
        w.alice
            .post_json(
                &format!("/v1/adehone/skills/{}/shares", skill.skill_id),
                &SkillShareCreateRequest {
                    pinned_version_id: Some(skill.version_id.clone()),
                    expires_in_hours: None,
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json();
    w.server.clock.advance(1);
    let request: SkillDeletionRequestResponse = expect(
        ask(&w.alice, &skill.skill_id, "정리").await,
        StatusCode::CREATED,
    )
    .json();

    let summary: ApprovalSummaryResponse = w.admin.get(SUMMARY).await.json();
    assert_eq!(summary.pending_skill_deletions, Some(1));
    assert_eq!(summary.pending_skills, Some(1));
    let listed = queue(&w.admin).await;
    assert_eq!(listed.total, 1);
    let item = &listed.items[0];
    assert_eq!(item.id, request.request.id);
    assert_eq!(item.skill_name, "corp.doomed");
    assert_eq!(item.owner_login_id, "alice.dev");
    assert_eq!(item.requested_by_login_id.as_deref(), Some("alice.dev"));
    assert_eq!(item.reason, "정리");
    assert_eq!(item.latest_version_number, Some(1));
    assert!(item.has_pending_version);
    let skills: AdminSkillListResponse = w.admin.get("/admin/api/skills").await.json();
    assert_eq!(
        skills.items[0].pending_deletion_request_id.as_deref(),
        Some(item.id.as_str())
    );

    let url = decide_url(&skill.skill_id, &item.id, "approve");
    // The login's re-authentication has lapsed by now.
    w.server.clock.advance(301);
    refused(
        w.admin.post_json(&url, &decision(item.version, None)).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;
    refused(
        w.admin
            .post_json(&url, &decision(item.version + 1, None))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    refused(
        w.admin
            .post_json(
                &decide_url(&skill.skill_id, "sdr_missing", "approve"),
                &decision(1, None),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    // Nothing changed so far.
    assert_eq!(
        count(&w, "SELECT COUNT(*) FROM skills WHERE deleted_at IS NULL").await,
        1
    );

    w.server.clock.advance(1);
    expect(
        w.admin
            .post_json(&url, &decision(item.version, Some("승인합니다")))
            .await,
        StatusCode::NO_CONTENT,
    );
    // Deciding again finds no skill any more.
    refused(
        w.admin
            .post_json(&url, &decision(item.version + 1, None))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    // The skill is gone for everyone, its waiting version withdrawn, its share link revoked.
    refused(
        w.alice
            .get(&format!("/v1/adehone/skills/{}", skill.skill_id))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    assert!(
        expect(w.bob.get("/v1/adehone/skills").await, StatusCode::OK)
            .json::<SkillListResponse>()
            .items
            .is_empty()
    );
    let (status, withdrawn): (String, i64) = sqlx::query_as(
        "SELECT status, (SELECT COUNT(*) FROM skill_versions WHERE id = ? AND status = 'WITHDRAWN') \
         FROM skill_deletion_requests WHERE id = ?",
    )
    .bind(&pending.version_id)
    .bind(&item.id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(status, "APPROVED");
    assert_eq!(withdrawn, 1);
    assert_eq!(
        count(
            &w,
            &format!(
                "SELECT COUNT(*) FROM skill_shares WHERE id = '{}' AND revoked_at IS NOT NULL",
                share.id
            )
        )
        .await,
        1
    );
    // The name is free again.
    publish(&w, &w.bob, "corp.doomed", None).await;

    let flow = timeline(&w.admin, &skill.skill_id).await;
    assert!(flow.target_deleted);
    let last = flow.entries.last().unwrap();
    assert_eq!(last.action, ApiApprovalAction::Deleted);
    assert_eq!(last.actor_login_id.as_deref(), Some("sysadmin"));
    assert_eq!(last.reason.as_deref(), Some("승인합니다"));
    assert!(flow
        .entries
        .iter()
        .any(|e| e.action == ApiApprovalAction::DeleteRequested));
    assert_eq!(
        count(
            &w,
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'skill.delete_approve'"
        )
        .await,
        1
    );
    let notices = notifications(&w.alice).await;
    let approved: Vec<_> = notices
        .iter()
        .filter(|n| n.kind == "skill.deletion_approved")
        .collect();
    assert_eq!(approved.len(), 1);
    assert_eq!(
        approved[0]
            .reference
            .as_ref()
            .and_then(|r| r.skill_id.as_deref()),
        Some(skill.skill_id.as_str())
    );
    let summary: ApprovalSummaryResponse = w.admin.get(SUMMARY).await.json();
    assert_eq!(summary.pending_skill_deletions, Some(0));
}

/// TEST-DLR-003: rejecting needs a reason and keeps the skill; the owner reads the reason, can ask
/// again, and a direct deletion by an administrator settles a request that is still open.
#[tokio::test]
async fn test_dlr_003_rejection_keeps_the_skill() {
    let w = world().await;
    let skill = publish_approved(&w, &w.alice, "corp.kept").await;
    w.server.clock.advance(1);
    let first: SkillDeletionRequestResponse = expect(
        ask(&w.alice, &skill.skill_id, "정리").await,
        StatusCode::CREATED,
    )
    .json();
    let item = queue(&w.admin).await.items.remove(0);
    let url = decide_url(&skill.skill_id, &first.request.id, "reject");

    refused(
        w.admin.post_json(&url, &decision(item.version, None)).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    w.server.clock.advance(1);
    expect(
        w.admin
            .post_json(&url, &decision(item.version, Some("아직 사용 중입니다")))
            .await,
        StatusCode::NO_CONTENT,
    );
    refused(
        w.admin
            .post_json(&url, &decision(item.version + 1, Some("again")))
            .await,
        StatusCode::CONFLICT,
        "deletion_request_closed",
    );

    let mine = detail(&w.alice, &skill.skill_id).await;
    let seen = mine.deletion_request.unwrap();
    assert_eq!(seen.status, ApiDeletionRequestStatus::Rejected);
    assert_eq!(seen.decision_reason.as_deref(), Some("아직 사용 중입니다"));
    let notice = notifications(&w.alice)
        .await
        .into_iter()
        .find(|n| n.kind == "skill.deletion_rejected")
        .expect("rejection notice");
    assert!(notice.body.contains("아직 사용 중입니다"));
    assert!(queue(&w.admin).await.items.is_empty());

    // The decision is in the history list, and the owner may ask again.
    let list: ApprovalHistoryListResponse = expect(
        w.admin
            .get("/admin/api/approvals/history?targetType=skill&action=DELETE_REQUEST_REJECTED")
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].reason.as_deref(), Some("아직 사용 중입니다"));
    refused(
        w.admin
            .get("/admin/api/approvals/history?action=DELETE_REQUESTED")
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    w.server.clock.advance(1);
    let second: SkillDeletionRequestResponse = expect(
        ask(&w.alice, &skill.skill_id, "다시 요청").await,
        StatusCode::CREATED,
    )
    .json();

    // An administrator's own deletion settles the open request.
    let (version,): (i64,) = sqlx::query_as("SELECT version FROM skills WHERE id = ?")
        .bind(&skill.skill_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    reauth(&w.admin).await;
    expect(
        w.admin
            .delete_json(
                &format!("/admin/api/skills/{}", skill.skill_id),
                &decision(version, Some("관리자 직접 폐기")),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM skill_deletion_requests WHERE id = ?")
            .bind(&second.request.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(status, "APPROVED");
    assert!(queue(&w.admin).await.items.is_empty());
}

/// TEST-DLR-004: an owner who is an administrator may approve their own request (ADR-0018), and
/// the notification still reaches them as the owner.
#[tokio::test]
async fn test_dlr_004_an_administrator_may_approve_their_own_request() {
    let w = world().await;
    let auth: AuthLoginResponse = expect(
        w.server
            .client()
            .post_json(
                "/v1/adehone/auth/login",
                &LoginRequest {
                    login_id: "sysadmin".into(),
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    let owner = w.server.client().with_bearer(auth.session.access_token);
    let skill = publish_approved(&w, &owner, "corp.admin-owned").await;
    w.server.clock.advance(1);
    let request: SkillDeletionRequestResponse = expect(
        ask(&owner, &skill.skill_id, "내가 만든 스킬 정리").await,
        StatusCode::CREATED,
    )
    .json();
    let item = queue(&w.admin).await.items.remove(0);
    assert_eq!(item.id, request.request.id);
    assert_eq!(item.owner_login_id, "sysadmin");

    reauth(&w.admin).await;
    expect(
        w.admin
            .post_json(
                &decide_url(&skill.skill_id, &item.id, "approve"),
                &decision(item.version, None),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    assert_eq!(
        notifications(&owner)
            .await
            .iter()
            .filter(|n| n.kind == "skill.deletion_approved")
            .count(),
        1
    );
}
