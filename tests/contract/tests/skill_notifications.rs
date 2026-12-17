//! The remaining skill notifications and the retention of notifications and closed deletion
//! requests (`docs/skill-registry-design.md` 7, 8; ADR-0008, ADR-0019).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_domain::{format_unix_utc, Clock};
use synapse_lab_skill_package::sha256_hex;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const SCRIPT: &str = "#!/bin/sh\necho NOTICE\n";
const DAY: i64 = 86_400;

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    bob: TestClient,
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
    let ActiveUser {
        session: b,
        id: bob_id,
    } = bob;
    World {
        alice: server.client().with_bearer(a.access_token),
        bob: server.client().with_bearer(b.access_token),
        server,
        admin,
        alice_id,
        bob_id,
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

struct Published {
    skill_id: String,
    version_id: String,
}

async fn publish(w: &World, client: &TestClient, name: &str, skill_id: Option<&str>) -> Published {
    w.server.clock.advance(1);
    let reservation: SkillUploadReserveResponse = expect(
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

async fn approve(w: &World, p: &Published) {
    w.server.clock.advance(1);
    approve_version(&w.admin, &p.skill_id, &p.version_id).await;
}

async fn admin_detail(w: &World, skill_id: &str) -> AdminSkillDetailResponse {
    expect(
        w.admin.get(&format!("/admin/api/skills/{skill_id}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn version_lock(w: &World, p: &Published) -> i64 {
    admin_detail(w, &p.skill_id)
        .await
        .versions
        .iter()
        .find(|v| v.id == p.version_id)
        .unwrap()
        .version
}

async fn version_action(w: &World, p: &Published, action: &str, reason: Option<&str>) {
    let lock = version_lock(w, p).await;
    w.server.clock.advance(1);
    expect(
        w.admin
            .post_json(
                &format!(
                    "/admin/api/skills/{}/versions/{}/{action}",
                    p.skill_id, p.version_id
                ),
                &AdminStateTransitionRequest {
                    version: lock,
                    reason: reason.map(str::to_owned),
                },
            )
            .await,
        StatusCode::OK,
    );
}

async fn notifications(client: &TestClient) -> Vec<NotificationDto> {
    expect(
        client.get("/v1/synapse-lab/notifications").await,
        StatusCode::OK,
    )
    .json::<NotificationListResponse>()
    .items
}

fn of_kind<'a>(items: &'a [NotificationDto], kind: &str) -> Vec<&'a NotificationDto> {
    items.iter().filter(|n| n.kind == kind).collect()
}

#[track_caller]
fn refers_to(n: &NotificationDto, skill_id: &str, version_id: Option<&str>) {
    let reference = n.reference.as_ref().expect("reference");
    assert_eq!(reference.ref_type, "skill");
    assert_eq!(reference.skill_id.as_deref(), Some(skill_id));
    assert_eq!(reference.version_id.as_deref(), version_id);
}

async fn set_policy(w: &World, skill_id: &str) {
    expect(
        w.alice
            .patch_json(
                &format!("/v1/synapse-lab/skills/{skill_id}/policy"),
                &SkillPolicyUpdateRequest {
                    contribution_policy: ApiContributionPolicy::Open,
                },
            )
            .await,
        StatusCode::OK,
    );
}

async fn count(w: &World, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&w.server.db)
        .await
        .unwrap()
}

/// TEST-NTF-004: the publisher hears of approval and rejection; a block reaches the publisher and
/// the owner once each; unblocking is silent; the owner never hears of a rejected contribution.
#[tokio::test]
async fn test_ntf_004_version_decisions_notify_publisher_and_owner() {
    let w = world().await;
    let v1 = publish(&w, &w.alice, "corp.notice", None).await;
    approve(&w, &v1).await;

    let alice = notifications(&w.alice).await;
    assert_eq!(alice.len(), 1, "the owner is the publisher of v1");
    assert_eq!(alice[0].kind, "skill.version_approved");
    assert_eq!(alice[0].title, "스킬이 승인되었습니다");
    assert!(
        alice[0].body.contains("corp.notice v1"),
        "{}",
        alice[0].body
    );
    refers_to(&alice[0], &v1.skill_id, Some(&v1.version_id));

    // Bob's contribution is rejected: only Bob hears of it, with the reason.
    set_policy(&w, &v1.skill_id).await;
    let rejected = publish(&w, &w.bob, "corp.notice", Some(&v1.skill_id)).await;
    version_action(&w, &rejected, "reject", Some("설명이 부족합니다")).await;
    let bob = notifications(&w.bob).await;
    assert_eq!(bob.len(), 1);
    assert_eq!(bob[0].kind, "skill.version_rejected");
    assert!(bob[0].body.contains("설명이 부족합니다"), "{}", bob[0].body);
    refers_to(&bob[0], &v1.skill_id, Some(&rejected.version_id));
    assert_eq!(notifications(&w.alice).await.len(), 1);

    // An approved contribution: Bob hears of the approval, Alice of the contribution.
    let accepted = publish(&w, &w.bob, "corp.notice", Some(&v1.skill_id)).await;
    approve(&w, &accepted).await;
    let bob = notifications(&w.bob).await;
    let approved = of_kind(&bob, "skill.version_approved");
    assert_eq!(approved.len(), 1);
    assert!(approved[0].body.contains("corp.notice v2"));
    let alice = notifications(&w.alice).await;
    assert_eq!(alice.len(), 2);
    assert_eq!(of_kind(&alice, "skill.contribution_approved").len(), 1);

    // Blocking Bob's version tells Bob and Alice once each, with the reason.
    version_action(&w, &accepted, "block", Some("보안 검토 필요")).await;
    for client in [&w.alice, &w.bob] {
        let items = notifications(client).await;
        let blocked = of_kind(&items, "skill.version_blocked");
        assert_eq!(blocked.len(), 1);
        assert!(blocked[0].body.contains("corp.notice v2"));
        assert!(blocked[0].body.contains("보안 검토 필요"));
        refers_to(blocked[0], &v1.skill_id, Some(&accepted.version_id));
    }

    // Blocking Alice's own version tells her once; unblocking tells nobody.
    version_action(&w, &v1, "block", Some("만료된 의존성")).await;
    let alice = notifications(&w.alice).await;
    assert_eq!(of_kind(&alice, "skill.version_blocked").len(), 2);
    let (alice_before, bob_before) = (alice.len(), notifications(&w.bob).await.len());
    version_action(&w, &v1, "unblock", None).await;
    version_action(&w, &accepted, "unblock", None).await;
    assert_eq!(notifications(&w.alice).await.len(), alice_before);
    assert_eq!(notifications(&w.bob).await.len(), bob_before);

    // Each notice is in the same transaction as its decision: one per decision, no more.
    assert_eq!(
        count(&w, "SELECT COUNT(*) FROM notifications").await,
        (alice_before + bob_before) as i64
    );
}

/// TEST-NTF-005: an owner change tells both owners; a direct deletion tells the owner with the
/// reason; an account deletion that transfers skills tells the new owner, and one that disposes
/// of them tells nobody.
#[tokio::test]
async fn test_ntf_005_owner_change_deletion_and_account_cleanup() {
    let w = world().await;
    let moved = publish(&w, &w.alice, "corp.moved", None).await;
    approve(&w, &moved).await;
    let kept = publish(&w, &w.alice, "corp.kept", None).await;
    approve(&w, &kept).await;

    // The console moves corp.moved to Bob.
    w.server.clock.advance(1);
    let lock = admin_detail(&w, &moved.skill_id).await.skill.version;
    expect(
        w.admin
            .patch_json(
                &format!("/admin/api/skills/{}/owner", moved.skill_id),
                &AdminSkillOwnerUpdateRequest {
                    version: lock,
                    owner_login_id: "bob.dev".into(),
                },
            )
            .await,
        StatusCode::OK,
    );
    for (client, words) in [(&w.alice, "다른 사용자로"), (&w.bob, "소유자로 지정")] {
        let items = notifications(client).await;
        let changed = of_kind(&items, "skill.owner_changed");
        assert_eq!(changed.len(), 1);
        assert!(changed[0].body.contains("corp.moved"));
        assert!(changed[0].body.contains(words), "{}", changed[0].body);
        refers_to(changed[0], &moved.skill_id, None);
    }

    // A direct deletion tells the current owner, Bob, with the reason.
    w.server.clock.advance(1);
    let lock = admin_detail(&w, &moved.skill_id).await.skill.version;
    expect(
        w.admin
            .delete_json(
                &format!("/admin/api/skills/{}", moved.skill_id),
                &AdminStateTransitionRequest {
                    version: lock,
                    reason: Some("라이선스 문제".into()),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let bob = notifications(&w.bob).await;
    let deleted = of_kind(&bob, "skill.deleted_by_admin");
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].title, "스킬이 관리자에 의해 폐기되었습니다");
    assert!(deleted[0].body.contains("corp.moved") && deleted[0].body.contains("라이선스 문제"));
    refers_to(deleted[0], &moved.skill_id, None);
    assert!(of_kind(&notifications(&w.alice).await, "skill.deleted_by_admin").is_empty());

    // Deleting Alice's account hands corp.kept to Bob, who is told; Alice's inbox goes with her.
    w.server.clock.advance(1);
    let bob_before = notifications(&w.bob).await.len();
    let version: i64 = sqlx::query_scalar("SELECT version FROM users WHERE id = ?")
        .bind(&w.alice_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    expect(
        w.admin
            .delete_json(
                &format!("/admin/api/users/{}", w.alice_id),
                &AdminUserDeleteRequest {
                    version,
                    reason: "퇴사".into(),
                    asset_disposition: AssetDisposition::Transfer,
                    transfer_to_user_id: Some(w.bob_id.clone()),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let bob = notifications(&w.bob).await;
    assert_eq!(bob.len(), bob_before + 1);
    assert_eq!(bob[0].kind, "skill.owner_changed");
    assert!(bob[0].body.contains("corp.kept") && bob[0].body.contains("소유자로 지정"));
    refers_to(&bob[0], &kept.skill_id, None);

    // Deleting Bob's account while disposing of his skills writes no notification at all.
    w.server.clock.advance(1);
    let version: i64 = sqlx::query_scalar("SELECT version FROM users WHERE id = ?")
        .bind(&w.bob_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    expect(
        w.admin
            .delete_json(
                &format!("/admin/api/users/{}", w.bob_id),
                &AdminUserDeleteRequest {
                    version,
                    reason: "퇴사".into(),
                    asset_disposition: AssetDisposition::Dispose,
                    transfer_to_user_id: None,
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE created_at = ?")
        .bind(format_unix_utc(w.server.clock.now_unix()))
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(after, 0, "no notification for a disposal");
}

async fn insert_notice(w: &World, id: &str, created_days_ago: i64, read_days_ago: Option<i64>) {
    let now = w.server.clock.now_unix();
    sqlx::query(
        r#"INSERT INTO notifications (id, user_id, kind, title, body, created_at, read_at)
           VALUES (?, ?, 'skill.version_approved', 't', 'b', ?, ?)"#,
    )
    .bind(id)
    .bind(&w.alice_id)
    .bind(format_unix_utc(now - created_days_ago * DAY))
    .bind(read_days_ago.map(|d| format_unix_utc(now - d * DAY)))
    .execute(&w.server.db)
    .await
    .unwrap();
}

async fn remaining_notices(w: &World) -> Vec<String> {
    sqlx::query_scalar("SELECT id FROM notifications ORDER BY id")
        .fetch_all(&w.server.db)
        .await
        .unwrap()
}

/// The console signs in again after the clock jumps by months.
async fn console_login(w: &World) -> TestClient {
    let resp = expect(
        w.server
            .client()
            .post_json(
                "/admin/api/auth/login",
                &AdminLoginRequest {
                    login_id: "sysadmin".into(),
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await,
        StatusCode::OK,
    );
    let cookie = resp.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = resp.json();
    w.server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn set_auto_delete(admin: &TestClient, enabled: bool) {
    let current: AdminSettingsDto =
        expect(admin.get("/admin/api/settings").await, StatusCode::OK).json();
    let mut body: Value = serde_json::to_value(&current).unwrap();
    body["autoDeleteEnabled"] = json!(enabled);
    expect(
        admin.put_json("/admin/api/settings", &body).await,
        StatusCode::OK,
    );
}

/// Saves the current settings with `change` applied to the request body.
async fn change_settings(admin: &TestClient, change: impl FnOnce(&mut Value)) {
    let current: AdminSettingsDto =
        expect(admin.get("/admin/api/settings").await, StatusCode::OK).json();
    let mut body: Value = serde_json::to_value(&current).unwrap();
    change(&mut body);
    expect(
        admin.put_json("/admin/api/settings", &body).await,
        StatusCode::OK,
    );
}

/// TEST-NTF-006: by default read notifications go 30 days after reading and unread ones 90 days
/// after creation, even with automatic deletion switched off; a pass that deletes something leaves
/// one system audit entry with the count, and an empty pass leaves none. The periods follow the
/// settings, and shortening one applies to notifications already stored.
#[tokio::test]
async fn test_ntf_006_notification_retention() {
    let w = world().await;
    set_auto_delete(&w.admin, false).await;
    insert_notice(&w, "ntf_read_old", 40, Some(31)).await;
    insert_notice(&w, "ntf_read_recent", 100, Some(29)).await;
    insert_notice(&w, "ntf_unread_old", 91, None).await;
    insert_notice(&w, "ntf_unread_recent", 89, None).await;

    let report = w.server.run_retention().await;
    assert_eq!(report.notifications_deleted, 2);
    assert_eq!(
        remaining_notices(&w).await,
        vec!["ntf_read_recent", "ntf_unread_recent"]
    );
    let audits: Vec<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT actor_id, target_type, metadata_json FROM audit_logs WHERE action = 'notification.auto_delete'",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audits.len(), 1);
    assert!(audits[0].0.is_none(), "the system is the actor");
    assert_eq!(audits[0].1, "notification");
    let metadata: Value = serde_json::from_str(&audits[0].2).unwrap();
    assert_eq!(metadata["count"], 2);
    assert_eq!(metadata["readDays"], 30);
    assert_eq!(metadata["unreadDays"], 90);

    // Nothing more to delete: no new audit entry.
    assert_eq!(w.server.run_retention().await.notifications_deleted, 0);
    assert_eq!(
        count(
            &w,
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'notification.auto_delete'"
        )
        .await,
        1
    );

    // The boundaries move with the clock.
    w.server.clock.advance(2 * DAY);
    assert_eq!(w.server.run_retention().await.notifications_deleted, 2);
    assert!(remaining_notices(&w).await.is_empty());

    // The periods are settings: each applies on its own, with deletion still switched off. The
    // console session did not outlive the two days.
    let admin = console_login(&w).await;
    insert_notice(&w, "ntf_read_10", 100, Some(10)).await;
    insert_notice(&w, "ntf_read_3", 100, Some(3)).await;
    insert_notice(&w, "ntf_unread_40", 40, None).await;
    insert_notice(&w, "ntf_unread_20", 20, None).await;
    assert_eq!(w.server.run_retention().await.notifications_deleted, 0);
    change_settings(&admin, |body| {
        body["readNotificationRetentionDays"] = json!(5)
    })
    .await;
    assert_eq!(w.server.run_retention().await.notifications_deleted, 1);
    assert_eq!(
        remaining_notices(&w).await,
        vec!["ntf_read_3", "ntf_unread_20", "ntf_unread_40"]
    );
    change_settings(&admin, |body| {
        body["unreadNotificationRetentionDays"] = json!(30);
    })
    .await;
    assert_eq!(w.server.run_retention().await.notifications_deleted, 1);
    assert_eq!(
        remaining_notices(&w).await,
        vec!["ntf_read_3", "ntf_unread_20"]
    );
    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'notification.auto_delete' ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata["readDays"], 5);
    assert_eq!(metadata["unreadDays"], 30);

    // The approval periods do not touch notifications.
    change_settings(&admin, |body| {
        body["userApprovalRetentionDays"] = json!(1);
        body["skillApprovalRetentionDays"] = json!(1);
    })
    .await;
    assert_eq!(w.server.run_retention().await.notifications_deleted, 0);
}

async fn ask(w: &World, skill_id: &str) -> SkillDeletionRequestDto {
    w.server.clock.advance(1);
    expect(
        w.alice
            .post_json(
                &format!("/v1/synapse-lab/skills/{skill_id}/deletion-requests"),
                &SkillDeletionRequestCreate {
                    reason: "정리".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json::<SkillDeletionRequestResponse>()
    .request
}

async fn reject_request(w: &World, skill_id: &str, request_id: &str) {
    w.server.clock.advance(1);
    let lock: i64 = sqlx::query_scalar("SELECT version FROM skill_deletion_requests WHERE id = ?")
        .bind(request_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/skills/{skill_id}/deletion-requests/{request_id}/reject"),
                &AdminStateTransitionRequest {
                    version: lock,
                    reason: Some("아직 사용 중".into()),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
}

async fn request_ids(w: &World) -> Vec<(String, String)> {
    sqlx::query_as("SELECT id, status FROM skill_deletion_requests ORDER BY created_at")
        .fetch_all(&w.server.db)
        .await
        .unwrap()
}

async fn history_for(w: &World, request_id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM skill_review_history WHERE request_id = ?")
        .bind(request_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap()
}

/// TEST-RET-007: rejected and withdrawn deletion requests go with their history once the
/// retention period after closing passes, only while automatic deletion is on; pending requests
/// and the skill itself stay, and each deletion leaves a system audit entry.
#[tokio::test]
async fn test_ret_007_closed_deletion_requests_are_deleted() {
    let w = world().await;
    let skill = publish(&w, &w.alice, "corp.retained", None).await;
    approve(&w, &skill).await;

    let rejected = ask(&w, &skill.skill_id).await;
    reject_request(&w, &skill.skill_id, &rejected.id).await;
    let withdrawn = ask(&w, &skill.skill_id).await;
    w.server.clock.advance(1);
    expect(
        w.alice
            .delete(&format!(
                "/v1/synapse-lab/skills/{}/deletion-requests/{}",
                skill.skill_id, withdrawn.id
            ))
            .await,
        StatusCode::NO_CONTENT,
    );
    let pending = ask(&w, &skill.skill_id).await;
    assert_eq!(history_for(&w, &rejected.id).await, 2);
    assert_eq!(history_for(&w, &withdrawn.id).await, 2);
    assert_eq!(history_for(&w, &pending.id).await, 1);

    // Before the period passes nothing goes; with deletion off nothing goes either.
    w.server.clock.advance(89 * DAY);
    assert_eq!(w.server.run_retention().await.deletion_requests_deleted, 0);
    set_auto_delete(&console_login(&w).await, false).await;
    w.server.clock.advance(2 * DAY);
    assert_eq!(w.server.run_retention().await.deletion_requests_deleted, 0);
    assert_eq!(request_ids(&w).await.len(), 3);

    // Switched back on, both closed requests and their history go; the pending one stays.
    set_auto_delete(&console_login(&w).await, true).await;
    let skill_lock = count(
        &w,
        &format!("SELECT version FROM skills WHERE id = '{}'", skill.skill_id),
    )
    .await;
    assert_eq!(w.server.run_retention().await.deletion_requests_deleted, 2);
    assert_eq!(
        request_ids(&w).await,
        vec![(pending.id.clone(), "PENDING".to_owned())]
    );
    assert_eq!(history_for(&w, &rejected.id).await, 0);
    assert_eq!(history_for(&w, &withdrawn.id).await, 0);
    assert_eq!(history_for(&w, &pending.id).await, 1);
    assert!(
        count(
            &w,
            &format!(
                "SELECT version FROM skills WHERE id = '{}' AND deleted_at IS NULL",
                skill.skill_id
            ),
        )
        .await
            > skill_lock,
        "the skill stays and its lock moves"
    );

    let audits: Vec<(Option<String>, String, String)> = sqlx::query_as(
        r#"SELECT actor_id, target_id, metadata_json FROM audit_logs
           WHERE action = 'approval_history.auto_delete' AND target_type = 'skill_deletion_request'
           ORDER BY target_id"#,
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audits.len(), 2);
    let mut ids: Vec<&str> = vec![rejected.id.as_str(), withdrawn.id.as_str()];
    ids.sort();
    for ((actor, target, metadata), id) in audits.iter().zip(ids) {
        assert!(actor.is_none());
        assert_eq!(target, id);
        let metadata: Value = serde_json::from_str(metadata).unwrap();
        assert_eq!(metadata["scope"], "skill_deletion_request");
        assert_eq!(metadata["skillId"], json!(skill.skill_id));
        assert_eq!(metadata["retentionDays"], 90);
    }
    assert_eq!(w.server.run_retention().await.deletion_requests_deleted, 0);
}
