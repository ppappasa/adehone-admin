//! Group composition, group-leader approvals, group create/delete requests, and per-group skill
//! review & deployment scoping (`docs/group-management-design.md`, #96).

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{
    build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestServer};
use synapse_lab_skill_package::sha256_hex;

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const ALICE_PASSWORD: &str = "AliceSkillPass!26";
const BOB_PASSWORD: &str = "BobSkillPass!2026";

async fn world() -> (TestServer, TestClient, ActiveUser, ActiveUser) {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    (server, admin, alice, bob)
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
    assert_eq!(
        resp.status,
        StatusCode::OK,
        "console login {login_id}: {}",
        String::from_utf8_lossy(&resp.body)
    );
    let cookie = resp.extract_cookie_pair().expect("admin cookie");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn reauth(client: &TestClient, password: &str) {
    let resp = client
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: password.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
}

async fn create_group(
    admin: &TestClient,
    name: &str,
    leader_user_id: Option<&str>,
) -> GroupDetailResponse {
    let resp = admin
        .post_json(
            "/admin/api/groups",
            &GroupCreateRequest {
                name: name.into(),
                description: Some(format!("{name} description")),
                leader_user_id: leader_user_id.map(str::to_owned),
            },
        )
        .await;
    assert_eq!(
        resp.status,
        StatusCode::CREATED,
        "create group {name}: {}",
        String::from_utf8_lossy(&resp.body)
    );
    resp.json()
}

async fn add_member(admin: &TestClient, group_id: &str, user_id: &str) -> GroupDetailResponse {
    let resp = admin
        .post_json(
            &format!("/admin/api/groups/{group_id}/members"),
            &GroupMemberAddRequest {
                user_id: user_id.into(),
            },
        )
        .await;
    assert_eq!(
        resp.status,
        StatusCode::OK,
        "add member: {}",
        String::from_utf8_lossy(&resp.body)
    );
    resp.json()
}

async fn signup_with_group(
    server: &TestServer,
    login_id: &str,
    name: &str,
    password: &str,
    group_id: Option<&str>,
) {
    let settings: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &SignupRequest {
                login_id: login_id.into(),
                password: password.into(),
                name: name.into(),
                department: Some("Engineering".into()),
                email: Some(format!("{login_id}@example.com")),
                phone: Some("010-1111-2222".into()),
                purpose: "Group approval workflow test account".into(),
                group_id: group_id.map(str::to_owned),
                terms_version: settings.terms_version,
            },
        )
        .await;
    assert_eq!(
        resp.status,
        StatusCode::ACCEPTED,
        "signup {login_id}: {}",
        String::from_utf8_lossy(&resp.body)
    );
}

async fn app_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: login_id.into(),
                password: password.into(),
                device_id: None,
            },
        )
        .await;
    assert_eq!(
        resp.status,
        StatusCode::OK,
        "app login {login_id}: {}",
        String::from_utf8_lossy(&resp.body)
    );
    let body: AuthLoginResponse = resp.json();
    server.client().with_bearer(body.session.access_token)
}

async fn upload_group_skill(
    server: &TestServer,
    user: &ActiveUser,
    bundle_name: &str,
    existing_skill_id: Option<&str>,
    target_scope: Option<ApiSkillScope>,
    target_group_ids: Option<Vec<String>>,
    policy: Option<ApiContributionPolicy>,
) -> (String, SkillVersionDto) {
    let client = server
        .client()
        .with_bearer(user.session.access_token.clone());
    let reserve = client
        .post_json(
            "/v1/synapse-lab/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: existing_skill_id.map(str::to_owned),
                name: bundle_name.into(),
                base_version_id: None,
                contribution_policy: policy,
                target_scope,
                target_group_ids,
            },
        )
        .await;
    assert_eq!(
        reserve.status,
        StatusCode::CREATED,
        "reserve {bundle_name}: {}",
        String::from_utf8_lossy(&reserve.body)
    );
    let reserved: SkillUploadReserveResponse = reserve.json();
    let archive_bytes = build_valid_bundle_archive(
        &reserved.skill_id,
        &reserved.version_id,
        bundle_name,
        "#!/bin/sh\necho ok\n",
    );
    let archive_sha = sha256_hex(&archive_bytes);
    let put = client
        .put_bytes(
            &format!(
                "/v1/synapse-lab/skills/uploads/{}/content",
                reserved.upload_id
            ),
            archive_bytes.clone(),
        )
        .await;
    assert_eq!(put.status, StatusCode::NO_CONTENT);
    let fin = client
        .post_json(
            &format!(
                "/v1/synapse-lab/skills/uploads/{}/finalize",
                reserved.upload_id
            ),
            &SkillUploadFinalizeRequest {
                archive_sha256: archive_sha,
                compressed_bytes: archive_bytes.len() as u64,
                release_notes: Some("group release".into()),
            },
        )
        .await;
    assert_eq!(
        fin.status,
        StatusCode::OK,
        "finalize {bundle_name}: {}",
        String::from_utf8_lossy(&fin.body)
    );
    (reserved.skill_id, fin.json())
}

/// TEST-GRP-001: Admin creates leaderless group, assigns initial leader (auto-enrolled),
/// leader manages members and transfers leadership, and leader cannot be removed directly.
#[tokio::test]
async fn test_grp_001_group_crud_leader_assignment_and_member_management() {
    let (server, admin, alice, bob) = world().await;

    // Admin creates a group without a leader.
    let grp = create_group(&admin, "Frontend", None).await;
    assert!(grp.group.leader.is_none());
    assert_eq!(grp.group.member_count, 0);

    // Admin sees 1 unassigned group in summary; non-member Alice sees 0.
    let admin_sum: GroupSummaryCountsResponse = admin.get("/admin/api/groups/summary").await.json();
    assert_eq!(admin_sum.total, 1);
    assert_eq!(admin_sum.active, 1);
    assert_eq!(admin_sum.inactive, 0);
    assert_eq!(admin_sum.leader_assigned, 0);
    assert_eq!(admin_sum.leader_unassigned, 1);
    assert_eq!(admin_sum.deletion_pending, 0);

    // Case-insensitive duplicate name is rejected.
    let dup = admin
        .post_json(
            "/admin/api/groups",
            &GroupCreateRequest {
                name: "frontend".into(),
                description: None,
                leader_user_id: None,
            },
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);
    assert_eq!(dup.json::<ErrorBody>().code, "group_name_taken");

    // Plain ACTIVE user cannot create a group or assign initial leader.
    let alice_console = console_login(&server, "alice.dev", ALICE_PASSWORD).await;
    let alice_sum_before: GroupSummaryCountsResponse =
        alice_console.get("/admin/api/groups/summary").await.json();
    assert_eq!(alice_sum_before.total, 0);
    let denied = alice_console
        .post_json(
            "/admin/api/groups",
            &GroupCreateRequest {
                name: "Denied".into(),
                description: None,
                leader_user_id: None,
            },
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let denied_leader = alice_console
        .put_json(
            &format!("/admin/api/groups/{}/leader", grp.group.id),
            &GroupLeaderUpdateRequest {
                version: grp.group.version,
                user_id: alice.id.clone(),
            },
        )
        .await;
    assert_eq!(denied_leader.status, StatusCode::FORBIDDEN);

    // Admin assigns Alice as initial leader -> auto-enrolled as member.
    let assigned: GroupDetailResponse = admin
        .put_json(
            &format!("/admin/api/groups/{}/leader", grp.group.id),
            &GroupLeaderUpdateRequest {
                version: grp.group.version,
                user_id: alice.id.clone(),
            },
        )
        .await
        .json();
    assert_eq!(
        assigned.group.leader.as_ref().map(|l| l.id.as_str()),
        Some(alice.id.as_str())
    );
    assert_eq!(assigned.group.member_count, 1);
    assert!(assigned
        .members
        .iter()
        .any(|m| m.user_id == alice.id && m.is_leader));

    // Alice can search candidates (minimal fields only), add Bob, edit group, cannot remove herself.
    let candidates: GroupCandidateListResponse = alice_console
        .get(&format!(
            "/admin/api/groups/{}/member-candidates?q=bob&excludeMembers=true",
            grp.group.id
        ))
        .await
        .json();
    assert_eq!(candidates.items.len(), 1);
    assert_eq!(candidates.items[0].id, bob.id);

    let with_bob = add_member(&alice_console, &grp.group.id, &bob.id).await;
    assert_eq!(with_bob.group.member_count, 2);

    let self_remove = alice_console
        .delete(&format!(
            "/admin/api/groups/{}/members/{}",
            grp.group.id, alice.id
        ))
        .await;
    assert_eq!(self_remove.status, StatusCode::CONFLICT);
    assert_eq!(
        self_remove.json::<ErrorBody>().code,
        "leader_cannot_be_removed"
    );

    // Alice transfers leadership to Bob; Bob becomes leader, Alice remains removable member.
    let transferred: GroupDetailResponse = alice_console
        .put_json(
            &format!("/admin/api/groups/{}/leader", grp.group.id),
            &GroupLeaderUpdateRequest {
                version: with_bob.group.version,
                user_id: bob.id.clone(),
            },
        )
        .await
        .json();
    assert_eq!(
        transferred.group.leader.as_ref().map(|l| l.id.as_str()),
        Some(bob.id.as_str())
    );

    let bob_console = console_login(&server, "bob.dev", BOB_PASSWORD).await;
    let after_remove = bob_console
        .delete(&format!(
            "/admin/api/groups/{}/members/{}",
            grp.group.id, alice.id
        ))
        .await;
    assert_eq!(after_remove.status, StatusCode::OK);
    let after_remove: GroupDetailResponse = after_remove.json();
    assert_eq!(after_remove.group.member_count, 1);

    // Account page reflects actual group membership & leadership.
    let bob_account: AdminAccountResponse = bob_console.get("/admin/api/auth/account").await.json();
    assert_eq!(bob_account.groups.len(), 1);
    assert_eq!(bob_account.groups[0].id, grp.group.id);
    assert!(bob_account.groups[0].is_leader);

    let bob_sum: GroupSummaryCountsResponse =
        bob_console.get("/admin/api/groups/summary").await.json();
    assert_eq!(bob_sum.total, 1);
    assert_eq!(bob_sum.active, 1);
    assert_eq!(bob_sum.inactive, 0);
    assert_eq!(bob_sum.leader_assigned, 1);
    assert_eq!(bob_sum.leader_unassigned, 0);
    assert_eq!(bob_sum.deletion_pending, 0);

    // Leader edits description, then verifies group flow includes direct creation + leader/detail changes.
    let edited = bob_console
        .patch_json(
            &format!("/admin/api/groups/{}", grp.group.id),
            &GroupUpdateRequest {
                version: after_remove.group.version,
                name: None,
                description: Some("Updated FE team description".into()),
            },
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);

    let bob_flow_resp = bob_console
        .get(&format!(
            "/admin/api/approvals/history/group/{}",
            grp.group.id
        ))
        .await;
    assert_eq!(bob_flow_resp.status, StatusCode::OK);
    let bob_flow: ApprovalHistoryDetailResponse = bob_flow_resp.json();
    assert_eq!(bob_flow.target_type, ApiApprovalTargetType::Group);
    assert!(bob_flow
        .entries
        .iter()
        .any(|e| e.action == ApiApprovalAction::Created));
    let flat_fields: Vec<ApiProfileField> = bob_flow
        .profile_changes
        .iter()
        .flat_map(|c| c.fields.iter().copied())
        .collect();
    assert!(flat_fields.contains(&ApiProfileField::GroupLeader));
    assert!(flat_fields.contains(&ApiProfileField::GroupDescription));

    // Plain user (Alice) cannot read group flow; another group's leader cannot read cross-group flow.
    assert_eq!(
        alice_console
            .get(&format!(
                "/admin/api/approvals/history/group/{}",
                grp.group.id
            ))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let other_grp = create_group(&admin, "Backend", Some(&alice.id)).await;
    let alice_console = console_login(&server, "alice.dev", ALICE_PASSWORD).await;
    assert_eq!(
        alice_console
            .get(&format!(
                "/admin/api/approvals/history/group/{}",
                grp.group.id
            ))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        bob_console
            .get(&format!(
                "/admin/api/approvals/history/group/{}",
                other_grp.group.id
            ))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
}

/// TEST-GRP-002: Signup group routing, leader PII/queue isolation, auto-enrollment on approval,
/// leader cannot manage ACTIVE users, USER_ADMIN cannot modify leaders, and last-leader protection.
#[tokio::test]
async fn test_grp_002_signup_group_routing_and_leader_isolation() {
    let (server, admin, alice, bob) = world().await;

    let grp_a = create_group(&admin, "Alpha", Some(&alice.id)).await;
    let grp_b = create_group(&admin, "Beta", Some(&bob.id)).await;
    let grp_c = create_group(&admin, "Gamma", None).await;

    // Unauthenticated signup-settings lists active groups with id & name only.
    let settings: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    assert_eq!(settings.groups.len(), 3);
    assert_eq!(
        settings
            .groups
            .iter()
            .map(|g| g.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha", "Beta", "Gamma"]
    );

    signup_with_group(
        &server,
        "app.alpha",
        "Alpha Applicant",
        "AlphaPass!2026",
        Some(&grp_a.group.id),
    )
    .await;
    signup_with_group(
        &server,
        "app.beta",
        "Beta Applicant",
        "BetaPass!2026",
        Some(&grp_b.group.id),
    )
    .await;
    signup_with_group(
        &server,
        "app.none",
        "Unassigned Applicant",
        "NonePass!2026",
        None,
    )
    .await;
    signup_with_group(
        &server,
        "app.gamma",
        "Gamma Applicant",
        "GammaPass!2026",
        Some(&grp_c.group.id),
    )
    .await;

    let alice_console = console_login(&server, "alice.dev", ALICE_PASSWORD).await;

    // Alice sees ONLY Alpha's pending applicant in summary and queue.
    let summary: ApprovalSummaryResponse = alice_console
        .get("/admin/api/approvals/summary")
        .await
        .json();
    assert_eq!(summary.pending_users, Some(1));
    assert_eq!(summary.pending_group_requests, None);

    let queue: AdminUserQueueListResponse = alice_console
        .get("/admin/api/approvals/user-queue")
        .await
        .json();
    assert_eq!(queue.items.len(), 1);
    let alpha_user = queue.items[0].user.as_ref().unwrap();
    assert_eq!(alpha_user.login_id, "app.alpha");
    assert_eq!(
        alpha_user.requested_group.as_ref().map(|g| g.id.as_str()),
        Some(grp_a.group.id.as_str())
    );

    // Find Beta's applicant ID via admin to test leader isolation.
    let all_pending: AdminUserListResponse =
        admin.get("/admin/api/users?status=PENDING").await.json();
    let beta_user = all_pending
        .items
        .iter()
        .find(|u| u.login_id == "app.beta")
        .unwrap();
    let none_user = all_pending
        .items
        .iter()
        .find(|u| u.login_id == "app.none")
        .unwrap();

    // Alice is refused detail, contact reveal, and approval on Beta and Unassigned applicants.
    for other in [beta_user, none_user] {
        assert_eq!(
            alice_console
                .get(&format!("/admin/api/users/{}", other.id))
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            alice_console
                .post_json(
                    &format!("/admin/api/users/{}/contact", other.id),
                    &json!({})
                )
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            alice_console
                .post_json(
                    &format!("/admin/api/users/{}/approve", other.id),
                    &AdminStateTransitionRequest {
                        version: other.version,
                        reason: None,
                    },
                )
                .await
                .status,
            StatusCode::FORBIDDEN
        );
    }

    // Alice approves Alpha applicant -> automatically enrolled in Alpha.
    let ok = alice_console
        .post_json(
            &format!("/admin/api/users/{}/approve", alpha_user.id),
            &AdminStateTransitionRequest {
                version: alpha_user.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK);

    let grp_a_after: GroupDetailResponse = alice_console
        .get(&format!("/admin/api/groups/{}", grp_a.group.id))
        .await
        .json();
    assert!(grp_a_after
        .members
        .iter()
        .any(|m| m.user_id == alpha_user.id));

    // Leader CANNOT revoke, block skill access, or reset password on ACTIVE member.
    let alpha_detail: AdminUserDetailResponse = admin
        .get(&format!("/admin/api/users/{}", alpha_user.id))
        .await
        .json();
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/users/{}/revoke", alpha_user.id),
                &AdminStateTransitionRequest {
                    version: alpha_detail.version,
                    reason: Some("nope".into()),
                },
            )
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/users/{}/skill-access", alpha_user.id),
                &AdminSkillAccessRequest {
                    version: alpha_detail.version,
                    allowed: false,
                    reason: Some("nope".into()),
                },
            )
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/users/{}/password-reset", alpha_user.id),
                &json!({})
            )
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // USER_ADMIN cannot reset password or modify a group leader account (privilege escalation guard).
    let alpha_detail: AdminUserDetailResponse = admin
        .get(&format!("/admin/api/users/{}", alpha_user.id))
        .await
        .json();
    assert_eq!(
        admin
            .put_json(
                &format!("/admin/api/users/{}/roles", alpha_user.id),
                &AdminRoleUpdateRequest {
                    version: alpha_detail.version,
                    roles: vec![ApiAdminRole::UserAdmin],
                },
            )
            .await
            .status,
        StatusCode::OK
    );
    let user_admin = console_login(&server, "app.alpha", "AlphaPass!2026").await;
    let esc = user_admin
        .post_json(
            &format!("/admin/api/users/{}/password-reset", alice.id),
            &json!({}),
        )
        .await;
    assert_eq!(esc.status, StatusCode::FORBIDDEN);
    assert_eq!(
        esc.json::<ErrorBody>().code,
        "privilege_escalation_forbidden"
    );

    // SYSTEM_ADMIN cannot revoke or delete Alice while Alice leads Alpha (409 group_leader_protected).
    let alice_detail: AdminUserDetailResponse = admin
        .get(&format!("/admin/api/users/{}", alice.id))
        .await
        .json();
    let revoke_leader = admin
        .post_json(
            &format!("/admin/api/users/{}/revoke", alice.id),
            &AdminStateTransitionRequest {
                version: alice_detail.version,
                reason: Some("leave".into()),
            },
        )
        .await;
    assert_eq!(revoke_leader.status, StatusCode::CONFLICT);
    assert_eq!(
        revoke_leader.json::<ErrorBody>().code,
        "group_leader_protected"
    );

    reauth(&admin, ADMIN_PASSWORD).await;
    let delete_leader = admin
        .delete_json(
            &format!("/admin/api/users/{}", alice.id),
            &AdminUserDeleteRequest {
                version: alice_detail.version,
                reason: "leave".into(),
                asset_disposition: AssetDisposition::Dispose,
                transfer_to_user_id: None,
            },
        )
        .await;
    assert_eq!(delete_leader.status, StatusCode::CONFLICT);
    assert_eq!(
        delete_leader.json::<ErrorBody>().code,
        "group_leader_protected"
    );
}

/// TEST-GRP-003: Regular user requests group creation, admin approves via account+group queue,
/// leader requests group deletion, and deletion cascades safely (pending signups unassigned,
/// group-scoped skill never falls back to `org`).
#[tokio::test]
async fn test_grp_003_group_create_delete_requests_and_cascade_protection() {
    let (server, admin, alice, bob) = world().await;
    let alice_console = console_login(&server, "alice.dev", ALICE_PASSWORD).await;

    // Regular user submits a group creation request asking to be leader.
    let req_resp = alice_console
        .post_json(
            "/admin/api/groups/requests",
            &GroupCreateRequestBody {
                name: "Platform".into(),
                description: Some("Platform team".into()),
                request_leader: true,
                reason: "Need a group for platform skills".into(),
            },
        )
        .await;
    assert_eq!(req_resp.status, StatusCode::CREATED);
    let create_req: GroupRequestDto = req_resp.json();
    assert_eq!(create_req.kind, ApiGroupRequestKind::Create);
    assert!(create_req.request_leader);

    // Admin sees it in summary and merged account-group queue.
    let summary: ApprovalSummaryResponse = admin.get("/admin/api/approvals/summary").await.json();
    assert_eq!(summary.pending_group_requests, Some(1));

    let queue: AdminUserQueueListResponse =
        admin.get("/admin/api/approvals/user-queue").await.json();
    assert!(queue.items.iter().any(|e| {
        e.kind == ApiUserQueueEntryKind::GroupCreate
            && e.group_request
                .as_ref()
                .is_some_and(|r| r.id == create_req.id)
    }));

    // Admin approves with Alice as leader.
    let approved_req: GroupRequestDto = admin
        .post_json(
            &format!("/admin/api/groups/requests/{}/approve", create_req.id),
            &GroupRequestApproveRequest {
                version: create_req.version,
                leader_user_id: Some(alice.id.clone()),
                reason: None,
            },
        )
        .await
        .json();
    assert_eq!(approved_req.status, ApiGroupRequestStatus::Approved);
    let platform_id = approved_req.group_id.expect("created group id");

    // Add Bob to Platform, enroll a pending signup targeting Platform, and deploy a skill only to Platform.
    add_member(&alice_console, &platform_id, &bob.id).await;
    signup_with_group(
        &server,
        "wait.plat",
        "Waiting User",
        "WaitPass!2026",
        Some(&platform_id),
    )
    .await;

    let (skill_id, ver) = upload_group_skill(
        &server,
        &alice,
        "corp.platform-only",
        None,
        Some(ApiSkillScope::Groups),
        Some(vec![platform_id.clone()]),
        None,
    )
    .await;
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/skills/{skill_id}/versions/{}/approve", ver.id),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: None,
                    group_id: Some(platform_id.clone()),
                    target_group_ids: None,
                },
            )
            .await
            .status,
        StatusCode::OK
    );

    // Bob (member of Platform) can currently see the skill.
    let bob_app = server
        .client()
        .with_bearer(bob.session.access_token.clone());
    assert_eq!(
        bob_app
            .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
            .await
            .status,
        StatusCode::OK
    );

    // Leader Alice submits a group deletion request.
    let del_req_resp = alice_console
        .post_json(
            &format!("/admin/api/groups/{platform_id}/deletion-requests"),
            &GroupDeleteRequestBody {
                reason: "Team reorganized".into(),
            },
        )
        .await;
    assert_eq!(del_req_resp.status, StatusCode::CREATED);
    let del_req: GroupRequestDto = del_req_resp.json();
    assert_eq!(del_req.kind, ApiGroupRequestKind::Delete);
    assert_eq!(del_req.skill_count, Some(1));
    assert_eq!(del_req.pending_signup_count, Some(1));

    let sum_pending_del: GroupSummaryCountsResponse =
        admin.get("/admin/api/groups/summary").await.json();
    assert_eq!(sum_pending_del.deletion_pending, 1);

    // Admin approves deletion request (requires reauth).
    reauth(&admin, ADMIN_PASSWORD).await;
    let del_approved: GroupRequestDto = admin
        .post_json(
            &format!("/admin/api/groups/requests/{}/approve", del_req.id),
            &GroupRequestApproveRequest {
                version: del_req.version,
                leader_user_id: None,
                reason: Some("Approved reorg".into()),
            },
        )
        .await
        .json();
    assert_eq!(del_approved.status, ApiGroupRequestStatus::Approved);

    // Pending signup fell back to unassigned.
    let pending: AdminUserListResponse = admin.get("/admin/api/users?status=PENDING").await.json();
    let waiting = pending
        .items
        .iter()
        .find(|u| u.login_id == "wait.plat")
        .unwrap();
    assert!(waiting.requested_group.is_none());

    // Group-scoped skill NEVER falls back to `org`; visibility stays `groups` with 0 allowed groups.
    let admin_skill: AdminSkillDetailResponse = admin
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .json();
    assert_eq!(admin_skill.skill.visibility, "groups");
    assert!(admin_skill.skill.allowed_groups.is_empty());

    // Bob can no longer see the skill, and status check returns NOT_FOUND.
    assert_eq!(
        bob_app
            .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let status_resp: SkillStatusResponse = bob_app
        .post_json(
            "/v1/synapse-lab/skills/status",
            &SkillStatusRequest {
                items: vec![SkillStatusQueryItem {
                    skill_id: skill_id.clone(),
                    version_id: ver.id.clone(),
                }],
            },
        )
        .await
        .json();
    assert_eq!(status_resp.items[0].skill_state, ApiSkillState::NotFound);
}

/// TEST-GRP-004: Multi-group independent skill review, version x group isolation, partial approval
/// new-version upload without deadlock, and bulk-approve scope preservation.
#[tokio::test]
async fn test_grp_004_multi_group_skill_independent_review_and_version_isolation() {
    let (server, admin, alice, bob) = world().await;

    // Create 3rd active user Carol (only in Group B) and 4th user Dave (only in Group A).
    signup_with_group(&server, "carol.dev", "Carol Dev", "CarolPass!2026", None).await;
    signup_with_group(&server, "dave.dev", "Dave Dev", "DavePass!2026", None).await;
    let pending: AdminUserListResponse = admin.get("/admin/api/users?status=PENDING").await.json();
    let carol_row = pending
        .items
        .iter()
        .find(|u| u.login_id == "carol.dev")
        .unwrap();
    let dave_row = pending
        .items
        .iter()
        .find(|u| u.login_id == "dave.dev")
        .unwrap();
    for u in [carol_row, dave_row] {
        assert_eq!(
            admin
                .post_json(
                    &format!("/admin/api/users/{}/approve", u.id),
                    &AdminStateTransitionRequest {
                        version: u.version,
                        reason: None,
                    },
                )
                .await
                .status,
            StatusCode::OK
        );
    }
    let carol_app = app_login(&server, "carol.dev", "CarolPass!2026").await;
    let dave_app = app_login(&server, "dave.dev", "DavePass!2026").await;

    let grp_a = create_group(&admin, "GroupA", Some(&alice.id)).await;
    let grp_b = create_group(&admin, "GroupB", Some(&bob.id)).await;
    let grp_c = create_group(&admin, "GroupC", None).await;

    // Alice belongs to A & B (so she can publish to [A, B]); Dave in A only; Carol in B only.
    add_member(&admin, &grp_b.group.id, &alice.id).await;
    add_member(&admin, &grp_a.group.id, &dave_row.id).await;
    add_member(&admin, &grp_b.group.id, &carol_row.id).await;

    // Alice cannot target Group C (not a member).
    let alice_app = server
        .client()
        .with_bearer(alice.session.access_token.clone());
    let bad_reserve = alice_app
        .post_json(
            "/v1/synapse-lab/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: None,
                name: "corp.forbidden-group".into(),
                base_version_id: None,
                contribution_policy: None,
                target_scope: Some(ApiSkillScope::Groups),
                target_group_ids: Some(vec![grp_c.group.id.clone()]),
            },
        )
        .await;
    assert_eq!(bad_reserve.status, StatusCode::FORBIDDEN);
    assert_eq!(bad_reserve.json::<ErrorBody>().code, "not_group_member");

    // Alice uploads v1 targeting [A, B].
    let (skill_id, v1) = upload_group_skill(
        &server,
        &alice,
        "corp.multi-group",
        None,
        Some(ApiSkillScope::Groups),
        Some(vec![grp_a.group.id.clone(), grp_b.group.id.clone()]),
        None,
    )
    .await;
    assert_eq!(v1.status, ApiSkillVersionStatus::Pending);
    assert_eq!(v1.group_reviews.len(), 2);

    let alice_console = console_login(&server, "alice.dev", ALICE_PASSWORD).await;
    let bob_console = console_login(&server, "bob.dev", BOB_PASSWORD).await;

    // Bulk approve WITHOUT groupId on a group-scoped version must fail (never widens to org).
    let bad_bulk: AdminSkillBulkApproveResponse = admin
        .post_json(
            "/admin/api/skills/bulk-approve",
            &AdminSkillBulkApproveRequest {
                items: vec![AdminSkillBulkApproveItemDto {
                    skill_id: skill_id.clone(),
                    version_id: v1.id.clone(),
                    version: 1,
                    group_id: None,
                }],
            },
        )
        .await
        .json();
    assert!(!bad_bulk.results[0].ok);
    assert_eq!(
        bad_bulk.results[0].error_code.as_deref(),
        Some("group_id_required")
    );

    // Alice approves v1 for Group A via bulk approve with groupId -> Group A immediately receives v1.
    let good_bulk: AdminSkillBulkApproveResponse = alice_console
        .post_json(
            "/admin/api/skills/bulk-approve",
            &AdminSkillBulkApproveRequest {
                items: vec![AdminSkillBulkApproveItemDto {
                    skill_id: skill_id.clone(),
                    version_id: v1.id.clone(),
                    version: 1,
                    group_id: Some(grp_a.group.id.clone()),
                }],
            },
        )
        .await
        .json();
    assert!(good_bulk.results[0].ok);

    // Dave (Group A) can see and download v1; Carol (Group B, still pending) CANNOT.
    assert_eq!(
        dave_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v1.id
            ))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        carol_app
            .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        carol_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v1.id
            ))
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // Bob approves v1 for Group B -> now Carol sees v1 too.
    assert_eq!(
        bob_console
            .post_json(
                &format!("/admin/api/skills/{skill_id}/versions/{}/approve", v1.id),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: None,
                    group_id: Some(grp_b.group.id.clone()),
                    target_group_ids: None,
                },
            )
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        carol_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v1.id
            ))
            .await
            .status,
        StatusCode::OK
    );

    // Now Alice uploads v2 targeting [A, B]. Alice approves v2 for A, Bob REJECTS v2 for B.
    server.clock.advance(10);
    let (_, v2) = upload_group_skill(
        &server,
        &alice,
        "corp.multi-group",
        Some(&skill_id),
        Some(ApiSkillScope::Groups),
        Some(vec![grp_a.group.id.clone(), grp_b.group.id.clone()]),
        None,
    )
    .await;
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/skills/{skill_id}/versions/{}/approve", v2.id),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: None,
                    group_id: Some(grp_a.group.id.clone()),
                    target_group_ids: None,
                },
            )
            .await
            .status,
        StatusCode::OK
    );

    // Even while (v2, B) is still PENDING, Alice can upload v3 (partial-approval deadlock fix)!
    // First test Bob rejecting (v2, B) and verifying version x group isolation:
    assert_eq!(
        bob_console
            .post_json(
                &format!("/admin/api/skills/{skill_id}/versions/{}/reject", v2.id),
                &AdminSkillRejectRequest {
                    version: 1,
                    reason: Some("Not ready for Group B".into()),
                    group_id: Some(grp_b.group.id.clone()),
                },
            )
            .await
            .status,
        StatusCode::OK
    );

    // Dave (Group A) sees v2 as latest and can download v2.
    let dave_detail: SkillDetailResponse = dave_app
        .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
        .await
        .json();
    assert_eq!(dave_detail.versions.len(), 2);
    assert_eq!(dave_detail.versions[0].id, v2.id);
    assert_eq!(
        dave_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v2.id
            ))
            .await
            .status,
        StatusCode::OK
    );

    // Carol (Group B) sees ONLY v1, NEVER v2!
    let carol_detail: SkillDetailResponse = carol_app
        .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
        .await
        .json();
    assert_eq!(carol_detail.versions.len(), 1);
    assert_eq!(carol_detail.versions[0].id, v1.id);
    assert_eq!(
        carol_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v2.id
            ))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        carol_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/files",
                v2.id
            ))
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // Upload v3 targeting [A, B], approve only A, then upload v4 -> (v3, B) is auto-withdrawn.
    let (_, v3) = upload_group_skill(
        &server,
        &alice,
        "corp.multi-group",
        Some(&skill_id),
        Some(ApiSkillScope::Groups),
        Some(vec![grp_a.group.id.clone(), grp_b.group.id.clone()]),
        None,
    )
    .await;
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/skills/{skill_id}/versions/{}/approve", v3.id),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: None,
                    group_id: Some(grp_a.group.id.clone()),
                    target_group_ids: None,
                },
            )
            .await
            .status,
        StatusCode::OK
    );
    let (_, _v4) = upload_group_skill(
        &server,
        &alice,
        "corp.multi-group",
        Some(&skill_id),
        Some(ApiSkillScope::Groups),
        Some(vec![grp_a.group.id.clone()]),
        None,
    )
    .await;
    let detail_after: AdminSkillDetailResponse = admin
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .json();
    let v3_after = detail_after
        .versions
        .iter()
        .find(|v| v.id == v3.id)
        .unwrap();
    let v3_b = v3_after
        .group_reviews
        .iter()
        .find(|r| r.group_id == grp_b.group.id)
        .unwrap();
    assert_eq!(v3_b.status, ApiSkillVersionGroupReviewStatus::Withdrawn);
}

/// TEST-GRP-005: Open contributor cannot alter skill scope; group leader has scoped access to
/// `콘텐츠 통제 > 스킬` and can toggle only their own group; leader history is strictly isolated.
#[tokio::test]
async fn test_grp_005_leader_scope_control_and_open_contributor_scope_lock() {
    let (server, admin, alice, bob) = world().await;

    let grp_a = create_group(&admin, "TeamA", Some(&alice.id)).await;
    let grp_b = create_group(&admin, "TeamB", Some(&bob.id)).await;
    add_member(&admin, &grp_a.group.id, &bob.id).await; // Bob is in both A and B.

    // Also create an org-scoped skill owned by Bob.
    let (org_skill_id, org_ver) = upload_group_skill(
        &server,
        &bob,
        "corp.global-org",
        None,
        Some(ApiSkillScope::Org),
        None,
        None,
    )
    .await;
    let org_ver_id = org_ver.id;
    assert_eq!(
        admin
            .post_json(
                &format!("/admin/api/skills/{org_skill_id}/versions/{org_ver_id}/approve"),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: Some("org".into()),
                    group_id: None,
                    target_group_ids: None,
                },
            )
            .await
            .status,
        StatusCode::OK
    );

    // Alice publishes an `open` skill deployed to TeamA only.
    let (skill_id, v1) = upload_group_skill(
        &server,
        &alice,
        "corp.open-team-a",
        None,
        Some(ApiSkillScope::Groups),
        Some(vec![grp_a.group.id.clone()]),
        Some(ApiContributionPolicy::Open),
    )
    .await;
    let alice_console = console_login(&server, "alice.dev", ALICE_PASSWORD).await;
    assert_eq!(
        alice_console
            .post_json(
                &format!("/admin/api/skills/{skill_id}/versions/{}/approve", v1.id),
                &AdminSkillApproveRequest {
                    version: 1,
                    scope: None,
                    group_id: Some(grp_a.group.id.clone()),
                    target_group_ids: None,
                },
            )
            .await
            .status,
        StatusCode::OK
    );

    // Non-owner contributor Bob tries to expand scope to [TeamA, TeamB] -> 403 forbidden.
    let bob_app = server
        .client()
        .with_bearer(bob.session.access_token.clone());
    let expand = bob_app
        .post_json(
            "/v1/synapse-lab/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: Some(skill_id.clone()),
                name: "corp.open-team-a".into(),
                base_version_id: None,
                contribution_policy: None,
                target_scope: Some(ApiSkillScope::Groups),
                target_group_ids: Some(vec![grp_a.group.id.clone(), grp_b.group.id.clone()]),
            },
        )
        .await;
    assert_eq!(expand.status, StatusCode::FORBIDDEN);

    // Bob uploading without scope change succeeds and inherits TeamA.
    let (_, contrib_v2) = upload_group_skill(
        &server,
        &bob,
        "corp.open-team-a",
        Some(&skill_id),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(contrib_v2.group_reviews.len(), 1);
    assert_eq!(contrib_v2.group_reviews[0].group_id, grp_a.group.id);

    // Alice (TeamA leader) sees ONLY TeamA skills in `GET /admin/api/skills` (not `corp.global-org`).
    let alice_skills: AdminSkillListResponse = alice_console.get("/admin/api/skills").await.json();
    assert_eq!(alice_skills.items.len(), 1);
    assert_eq!(alice_skills.items[0].id, skill_id);
    assert_eq!(
        alice_console
            .get(&format!("/admin/api/skills/{org_skill_id}"))
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // Alice cannot block, transfer owner, delete, or switch to org/TeamB; CAN remove & re-add TeamA.
    let detail: AdminSkillDetailResponse = alice_console
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .json();
    assert_eq!(
        alice_console
            .patch_json(
                &format!("/admin/api/skills/{skill_id}/scope"),
                &AdminSkillScopeUpdateRequest {
                    version: detail.skill.version,
                    visibility: Some(ApiSkillScope::Org),
                    group_ids: None,
                    add_group_id: None,
                    remove_group_id: None,
                },
            )
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let removed: AdminSkillDetailResponse = alice_console
        .patch_json(
            &format!("/admin/api/skills/{skill_id}/scope"),
            &AdminSkillScopeUpdateRequest {
                version: detail.skill.version,
                visibility: None,
                group_ids: None,
                add_group_id: None,
                remove_group_id: Some(grp_a.group.id.clone()),
            },
        )
        .await
        .json();
    assert_eq!(removed.skill.visibility, "groups");
    assert!(removed.skill.allowed_groups.is_empty());
    // Bob (a TeamA member who is not the owner) can no longer download v1.
    assert_eq!(
        bob_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v1.id
            ))
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    let readded: AdminSkillDetailResponse = alice_console
        .patch_json(
            &format!("/admin/api/skills/{skill_id}/scope"),
            &AdminSkillScopeUpdateRequest {
                version: removed.skill.version,
                visibility: None,
                group_ids: None,
                add_group_id: Some(grp_a.group.id.clone()),
                remove_group_id: None,
            },
        )
        .await
        .json();
    assert_eq!(readded.skill.allowed_groups.len(), 1);
    assert_eq!(
        bob_app
            .get(&format!(
                "/v1/synapse-lab/skills/{skill_id}/versions/{}/content",
                v1.id
            ))
            .await
            .status,
        StatusCode::OK
    );

    // Leader history isolation: Bob (TeamB leader) cannot read TeamA's skill history.
    let bob_console = console_login(&server, "bob.dev", BOB_PASSWORD).await;
    assert_eq!(
        bob_console
            .get(&format!("/admin/api/approvals/history/skill/{skill_id}"))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let bob_history: ApprovalHistoryListResponse =
        bob_console.get("/admin/api/approvals/history").await.json();
    assert!(!bob_history.items.iter().any(|h| h.target_id == skill_id));
}
