//! Contribution policy, contributions to other users' skills, publisher-based visibility and the
//! approval screen's data (`docs/skill-registry-design.md` 3, 5.4, 5.7; ADR-0017).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_skill_package::sha256_hex;

const SCRIPT: &str = "#!/bin/sh\necho REVIEWED_SCRIPT\n";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    alice_id: String,
    bob: TestClient,
    bob_id: String,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser {
        session: alice_session,
        id: alice_id,
    } = alice;
    let ActiveUser {
        session: bob_session,
        id: bob_id,
    } = bob;
    World {
        alice: server.client().with_bearer(alice_session.access_token),
        alice_id,
        bob: server.client().with_bearer(bob_session.access_token),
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

#[derive(Clone)]
struct Published {
    skill_id: String,
    version_id: String,
}

impl Published {
    fn app(&self) -> String {
        format!(
            "/v1/synapse-lab/skills/{}/versions/{}",
            self.skill_id, self.version_id
        )
    }
}

async fn reserve(client: &TestClient, body: SkillUploadReserveRequest) -> TestResponse {
    client
        .post_json("/v1/synapse-lab/skills/uploads", &body)
        .await
}

fn request(name: &str, skill_id: Option<&str>, base: Option<&str>) -> SkillUploadReserveRequest {
    SkillUploadReserveRequest {
        skill_id: skill_id.map(str::to_owned),
        name: name.into(),
        base_version_id: base.map(str::to_owned),
        ..Default::default()
    }
}

async fn upload_and_finalize(
    client: &TestClient,
    reservation: &SkillUploadReserveResponse,
    name: &str,
) -> SkillVersionDto {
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
                    release_notes: Some("notes".into()),
                },
            )
            .await,
        StatusCode::OK,
    )
    .json()
}

/// Publishes one version one second after the last event; returns the finalize response too.
async fn publish_with(
    w: &World,
    client: &TestClient,
    body: SkillUploadReserveRequest,
) -> (Published, SkillVersionDto) {
    w.server.clock.advance(1);
    let name = body.name.clone();
    let reservation: SkillUploadReserveResponse =
        expect(reserve(client, body).await, StatusCode::CREATED).json();
    let version = upload_and_finalize(client, &reservation, &name).await;
    (
        Published {
            skill_id: reservation.skill_id,
            version_id: reservation.version_id,
        },
        version,
    )
}

async fn publish(
    w: &World,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
    base: Option<&str>,
) -> Published {
    publish_with(w, client, request(name, skill_id, base))
        .await
        .0
}

async fn publish_approved(
    w: &World,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
) -> Published {
    let published = publish(w, client, name, skill_id, None).await;
    w.server.clock.advance(1);
    approve_version(&w.admin, &published.skill_id, &published.version_id).await;
    published
}

async fn set_policy(
    client: &TestClient,
    skill_id: &str,
    policy: ApiContributionPolicy,
) -> TestResponse {
    client
        .patch_json(
            &format!("/v1/synapse-lab/skills/{skill_id}/policy"),
            &SkillPolicyUpdateRequest {
                contribution_policy: policy,
            },
        )
        .await
}

async fn detail(client: &TestClient, skill_id: &str) -> SkillDetailResponse {
    expect(
        client
            .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
            .await,
        StatusCode::OK,
    )
    .json()
}

async fn count_audits(w: &World, action: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs WHERE action = ?")
        .bind(action)
        .fetch_one(&w.server.db)
        .await
        .unwrap()
}

/// TEST-CTB-001: only the owner changes the policy, with an audit record; a new skill can start
/// open; a skill nobody approved is unknown to others.
#[tokio::test]
async fn test_ctb_001_policy_is_owner_only_and_audited() {
    let w = world().await;
    let a = publish_approved(&w, &w.alice, "corp.guard", None).await;
    assert_eq!(
        detail(&w.alice, &a.skill_id).await.contribution_policy,
        ApiContributionPolicy::OwnerOnly
    );

    refused(
        set_policy(&w.bob, &a.skill_id, ApiContributionPolicy::Open).await,
        StatusCode::FORBIDDEN,
        "not_skill_owner",
    );
    let updated: SkillDetailResponse = expect(
        set_policy(&w.alice, &a.skill_id, ApiContributionPolicy::Open).await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(updated.contribution_policy, ApiContributionPolicy::Open);
    assert_eq!(count_audits(&w, "skill.policy_change").await, 1);
    // Setting the same value again changes nothing and records nothing.
    expect(
        set_policy(&w.alice, &a.skill_id, ApiContributionPolicy::Open).await,
        StatusCode::OK,
    );
    assert_eq!(count_audits(&w, "skill.policy_change").await, 1);
    let list = expect(w.bob.get("/v1/synapse-lab/skills").await, StatusCode::OK)
        .json::<SkillListResponse>();
    assert_eq!(
        list.items[0].contribution_policy,
        ApiContributionPolicy::Open
    );

    expect(
        set_policy(&w.alice, "skl_unknown", ApiContributionPolicy::Open).await,
        StatusCode::NOT_FOUND,
    );

    // A new skill chooses its policy when it is reserved.
    let (open, _) = publish_with(
        &w,
        &w.alice,
        SkillUploadReserveRequest {
            contribution_policy: Some(ApiContributionPolicy::Open),
            ..request("corp.open", None, None)
        },
    )
    .await;
    assert_eq!(
        detail(&w.alice, &open.skill_id).await.contribution_policy,
        ApiContributionPolicy::Open
    );
    // Not approved yet: the skill does not exist for Bob, policy or not.
    expect(
        set_policy(&w.bob, &open.skill_id, ApiContributionPolicy::OwnerOnly).await,
        StatusCode::NOT_FOUND,
    );
    refused(
        reserve(&w.bob, request("corp.open", Some(&open.skill_id), None)).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
}

/// TEST-CTB-002: reserving a version of someone else's skill follows the policy; the base version
/// must belong to the skill; a waiting version blocks everyone with only a bare conflict.
#[tokio::test]
async fn test_ctb_002_reserving_contributions() {
    let w = world().await;
    let a = publish_approved(&w, &w.alice, "corp.guard", None).await;

    refused(
        reserve(&w.bob, request("corp.guard", Some(&a.skill_id), None)).await,
        StatusCode::FORBIDDEN,
        "not_skill_owner",
    );
    expect(
        set_policy(&w.alice, &a.skill_id, ApiContributionPolicy::Open).await,
        StatusCode::OK,
    );

    refused(
        reserve(&w.bob, request("corp.other", Some(&a.skill_id), None)).await,
        StatusCode::BAD_REQUEST,
        "skill_name_mismatch",
    );
    // The base must be a version of this skill; a new skill has none.
    let b = publish_approved(&w, &w.bob, "corp.bobs", None).await;
    for bad in [b.version_id.as_str(), "ver_unknown"] {
        refused(
            reserve(&w.bob, request("corp.guard", Some(&a.skill_id), Some(bad))).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_base_version",
        );
    }
    refused(
        reserve(&w.bob, request("corp.fresh", None, Some(&a.version_id))).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_base_version",
    );

    // A contribution with a valid base keeps it; the publisher is Bob, the owner stays Alice.
    let (c, version) = publish_with(
        &w,
        &w.bob,
        request("corp.guard", Some(&a.skill_id), Some(&a.version_id)),
    )
    .await;
    assert_eq!(
        version.base_version_id.as_deref(),
        Some(a.version_id.as_str())
    );
    assert_eq!(version.publisher.as_ref().unwrap().login_id, "bob.dev");
    assert_eq!(c.skill_id, a.skill_id);

    // A version is waiting: the owner and the contributor both get a bare conflict.
    for client in [&w.alice, &w.bob] {
        let resp = reserve(client, request("corp.guard", Some(&a.skill_id), None)).await;
        assert_eq!(resp.status, StatusCode::CONFLICT);
        let body: Value = resp.json();
        assert_eq!(body["code"], "skill_review_pending");
        assert!(body.get("details").map_or(true, Value::is_null));
        let text = body.to_string();
        assert!(!text.contains("bob") && !text.contains(&c.version_id));
    }
}

/// TEST-CTB-003: an unapproved contribution belongs to its publisher alone: the owner neither
/// sees nor reads nor cancels it; the publisher sees its state, reason and can cancel it.
#[tokio::test]
async fn test_ctb_003_publisher_based_visibility() {
    let w = world().await;
    let a = publish_approved(&w, &w.alice, "corp.guard", None).await;
    expect(
        set_policy(&w.alice, &a.skill_id, ApiContributionPolicy::Open).await,
        StatusCode::OK,
    );
    let c = publish(
        &w,
        &w.bob,
        "corp.guard",
        Some(&a.skill_id),
        Some(&a.version_id),
    )
    .await;

    // The owner: no trace of it.
    let owner_view = detail(&w.alice, &a.skill_id).await;
    assert_eq!(owner_view.versions.len(), 1);
    for path in ["files", "content", "withdraw"] {
        let url = format!("{}/{path}", c.app());
        let resp = if path == "withdraw" {
            w.alice.post_json(&url, &json!({})).await
        } else {
            w.alice.get(&url).await
        };
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "{path}");
    }
    let mine = expect(
        w.alice.get("/v1/synapse-lab/skills?mine=true").await,
        StatusCode::OK,
    )
    .json::<SkillListResponse>();
    assert_eq!(
        mine.items[0].latest_request.as_ref().unwrap().version_id,
        a.version_id
    );

    // The publisher: sees it, is told it is not approved, finds the skill under "mine".
    let publisher_view = detail(&w.bob, &a.skill_id).await;
    assert_eq!(publisher_view.versions.len(), 2);
    assert_eq!(
        publisher_view.versions[0].status,
        ApiSkillVersionStatus::Pending
    );
    refused(
        w.bob.get(&format!("{}/files", c.app())).await,
        StatusCode::FORBIDDEN,
        "version_not_approved",
    );
    refused(
        w.bob.get(&format!("{}/content", c.app())).await,
        StatusCode::FORBIDDEN,
        "version_not_approved",
    );
    let mine = expect(
        w.bob.get("/v1/synapse-lab/skills?mine=true").await,
        StatusCode::OK,
    )
    .json::<SkillListResponse>();
    assert_eq!(mine.items.len(), 1);
    let request = mine.items[0].latest_request.as_ref().unwrap();
    assert_eq!(
        (request.version_id.as_str(), request.status),
        (c.version_id.as_str(), ApiSkillVersionStatus::Pending)
    );
    // The catalog without `mine` shows the skill to everyone as before.
    assert_eq!(
        expect(w.alice.get("/v1/synapse-lab/skills").await, StatusCode::OK)
            .json::<SkillListResponse>()
            .items
            .len(),
        1
    );

    // An administrator rejects it: only the publisher reads the reason.
    w.server.clock.advance(1);
    let lock = admin_lock(&w, &c).await;
    expect(
        w.admin
            .post_json(
                &format!(
                    "/admin/api/skills/{}/versions/{}/reject",
                    c.skill_id, c.version_id
                ),
                &AdminStateTransitionRequest {
                    version: lock,
                    reason: Some("not needed".into()),
                },
            )
            .await,
        StatusCode::OK,
    );
    let publisher_view = detail(&w.bob, &a.skill_id).await;
    assert_eq!(
        publisher_view.versions[0].rejection_reason.as_deref(),
        Some("not needed")
    );
    assert_eq!(detail(&w.alice, &a.skill_id).await.versions.len(), 1);

    // The publisher cancels a new waiting contribution; the owner could not.
    let c2 = publish(&w, &w.bob, "corp.guard", Some(&a.skill_id), None).await;
    let withdrawn: SkillVersionDto = expect(
        w.bob
            .post_json(&format!("{}/withdraw", c2.app()), &json!({}))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(withdrawn.status, ApiSkillVersionStatus::Withdrawn);
}

async fn admin_lock(w: &World, p: &Published) -> i64 {
    let detail: AdminSkillDetailResponse = expect(
        w.admin
            .get(&format!("/admin/api/skills/{}", p.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    detail
        .versions
        .iter()
        .find(|v| v.id == p.version_id)
        .unwrap()
        .version
}

async fn queue(w: &World) -> Vec<AdminSkillReviewItemDto> {
    expect(
        w.admin.get("/admin/api/approvals/skills").await,
        StatusCode::OK,
    )
    .json::<AdminSkillReviewListResponse>()
    .items
}

async fn notifications(client: &TestClient) -> Vec<NotificationDto> {
    expect(
        client.get("/v1/synapse-lab/notifications").await,
        StatusCode::OK,
    )
    .json::<NotificationListResponse>()
    .items
}

/// TEST-CTB-004: the approval screen shows who published, whether it is a contribution and whether
/// its base is outdated; approval needs an active publisher; the owner is told only once a
/// contribution is approved.
#[tokio::test]
async fn test_ctb_004_approval_data_and_owner_notice() {
    let w = world().await;
    let v1 = publish_approved(&w, &w.alice, "corp.guard", None).await;
    expect(
        set_policy(&w.alice, &v1.skill_id, ApiContributionPolicy::Open).await,
        StatusCode::OK,
    );
    let v2 = publish_approved(&w, &w.alice, "corp.guard", Some(&v1.skill_id)).await;

    // The owner's own version: no contribution, no base.
    let own = publish(&w, &w.alice, "corp.guard", Some(&v1.skill_id), None).await;
    let item = &queue(&w).await[0];
    assert!(!item.is_contribution);
    assert_eq!(item.publisher_login_id.as_deref(), Some("alice.dev"));
    assert!(!item.base_outdated && item.base_version_id.is_none());
    w.server.clock.advance(1);
    approve_version(&w.admin, &own.skill_id, &own.version_id).await;
    assert!(
        notifications(&w.alice)
            .await
            .iter()
            .all(|n| n.kind != "skill.contribution_approved"),
        "no contribution notice for the owner's own version"
    );

    // Bob's contribution is based on v1, but v3 (Alice's) is the newest approved version.
    let c = publish(
        &w,
        &w.bob,
        "corp.guard",
        Some(&v1.skill_id),
        Some(&v1.version_id),
    )
    .await;
    let item = queue(&w).await.remove(0);
    assert!(item.is_contribution);
    assert_eq!(item.publisher_id.as_deref(), Some(w.bob_id.as_str()));
    assert_eq!(item.publisher_login_id.as_deref(), Some("bob.dev"));
    assert_eq!(item.publisher_status, Some(ApiUserStatus::Active));
    assert_eq!(item.owner_id, w.alice_id);
    assert_eq!(
        item.base_version_id.as_deref(),
        Some(v1.version_id.as_str())
    );
    assert_eq!(item.base_version_number, Some(1));
    assert_eq!(
        item.latest_version_id.as_deref(),
        Some(own.version_id.as_str())
    );
    assert_eq!(item.latest_version_number, Some(3));
    assert!(item.base_outdated);
    let _ = v2;

    // The owner is told nothing while it waits.
    assert!(notifications(&w.alice)
        .await
        .iter()
        .all(|n| n.kind != "skill.contribution_approved"));

    // Approval needs an ACTIVE publisher, not an active owner.
    sqlx::query("UPDATE users SET status = 'REVOKED' WHERE id = ?")
        .bind(&w.bob_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    let lock = admin_lock(&w, &c).await;
    let approve = |lock: i64| AdminSkillApproveRequest {
        version: lock,
        scope: None,
        group_id: None,
        target_group_ids: None,
    };
    refused(
        w.admin
            .post_json(
                &format!(
                    "/admin/api/skills/{}/versions/{}/approve",
                    c.skill_id, c.version_id
                ),
                &approve(lock),
            )
            .await,
        StatusCode::CONFLICT,
        "owner_not_active",
    );
    sqlx::query("UPDATE users SET status = 'ACTIVE' WHERE id = ?")
        .bind(&w.bob_id)
        .execute(&w.server.db)
        .await
        .unwrap();

    w.server.clock.advance(1);
    approve_version(&w.admin, &c.skill_id, &c.version_id).await;
    let notices: Vec<_> = notifications(&w.alice)
        .await
        .into_iter()
        .filter(|n| n.kind == "skill.contribution_approved")
        .collect();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].body.contains("Bob Dev") && notices[0].body.contains("corp.guard v4"));
    let reference = notices[0].reference.as_ref().unwrap();
    assert_eq!(reference.skill_id.as_deref(), Some(c.skill_id.as_str()));
    assert_eq!(reference.version_id.as_deref(), Some(c.version_id.as_str()));
    // The publisher is told of the approval itself (TEST-NTF-004).
    let bob_notices = notifications(&w.bob).await;
    assert_eq!(bob_notices.len(), 1);
    assert_eq!(bob_notices[0].kind, "skill.version_approved");

    // The console sees the contribution and the skill's policy.
    let admin_view: AdminSkillDetailResponse = expect(
        w.admin
            .get(&format!("/admin/api/skills/{}", c.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(
        admin_view.skill.contribution_policy,
        ApiContributionPolicy::Open
    );
    let contributed = admin_view
        .versions
        .iter()
        .find(|v| v.id == c.version_id)
        .unwrap();
    assert!(contributed.is_contribution);
    assert_eq!(contributed.version_number, Some(4));
    assert_eq!(
        contributed.base_version_id.as_deref(),
        Some(v1.version_id.as_str())
    );
    assert_eq!(
        contributed.published_by_login_id.as_deref(),
        Some("bob.dev")
    );
    assert!(
        !admin_view
            .versions
            .iter()
            .find(|v| v.id == own.version_id)
            .unwrap()
            .is_contribution
    );
}
