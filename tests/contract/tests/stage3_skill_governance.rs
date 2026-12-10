use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users,
};
use adehone_contract_tests::{TestClient, TestResponse, TestServer};
use adehone_skill_package::sha256_hex;
use http::{Method, StatusCode};

const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const SCRIPT: &str = "#!/bin/sh\necho GOVERNED_SCRIPT_MARKER\n";

struct Published {
    skill_id: String,
    version_id: String,
}

/// Publishes a new skill, or a new version when `skill_id` is given, and has it approved.
async fn publish(
    admin: &TestClient,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
) -> Published {
    let res: SkillUploadReserveResponse = client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: skill_id.map(str::to_owned),
                name: name.into(),
                ..Default::default()
            },
        )
        .await
        .json();
    let archive = build_valid_bundle_archive(&res.skill_id, &res.version_id, name, SCRIPT);
    upload_and_finalize(client, &res.upload_id, &archive)
        .await
        .assert_status(StatusCode::OK);
    approve_version(admin, &res.skill_id, &res.version_id).await;
    Published {
        skill_id: res.skill_id,
        version_id: res.version_id,
    }
}

async fn upload_and_finalize(client: &TestClient, upload_id: &str, archive: &[u8]) -> TestResponse {
    client
        .put_bytes(
            &format!("/v1/adehone/skills/uploads/{upload_id}/content"),
            archive.to_vec(),
        )
        .await
        .assert_status(StatusCode::NO_CONTENT);
    client
        .post_json(
            &format!("/v1/adehone/skills/uploads/{upload_id}/finalize"),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(archive),
                compressed_bytes: archive.len() as u64,
                release_notes: None,
            },
        )
        .await
}

trait AssertStatus {
    fn assert_status(self, expected: StatusCode) -> Self;
}

impl AssertStatus for TestResponse {
    #[track_caller]
    fn assert_status(self, expected: StatusCode) -> Self {
        assert_eq!(
            self.status,
            expected,
            "body: {}",
            String::from_utf8_lossy(&self.body)
        );
        self
    }
}

#[track_caller]
fn assert_error(resp: TestResponse, status: StatusCode, code: &str) {
    let resp = resp.assert_status(status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

fn transition(version: i64, reason: Option<&str>) -> AdminStateTransitionRequest {
    AdminStateTransitionRequest {
        version,
        reason: reason.map(str::to_owned),
    }
}

async fn detail(admin: &TestClient, skill_id: &str) -> AdminSkillDetailResponse {
    admin
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .assert_status(StatusCode::OK)
        .json()
}

async fn audits(admin: &TestClient) -> Vec<AuditLogItemDto> {
    admin
        .get("/admin/api/audit-logs")
        .await
        .json::<AuditLogListResponse>()
        .items
}

async fn count_audits(server: &TestServer, action: &str) -> i64 {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE action = ?")
        .bind(action)
        .fetch_one(&server.db)
        .await
        .unwrap();
    count
}

async fn admin_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: password.into(),
            },
        )
        .await
        .assert_status(StatusCode::OK);
    let cookie = resp.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// TEST-SKILL-002 (admin half): blocking through the console API denies download, key issue and
/// pinned link resolution at once; unblocking restores them; stale versions and states conflict.
#[tokio::test]
async fn test_skill_002_admin_version_block_is_enforced_on_app_api() {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);

    let v1 = publish(&admin, &alice_client, "corp.guard", None).await;
    server.clock.advance(1);
    let v2 = publish(&admin, &alice_client, "corp.guard", Some(&v1.skill_id)).await;
    let share: SkillShareSummaryDto = alice_client
        .post_json(
            &format!("/v1/adehone/skills/{}/shares", v1.skill_id),
            &SkillShareCreateRequest {
                pinned_version_id: Some(v2.version_id.clone()),
                expires_in_hours: None,
            },
        )
        .await
        .json();

    let base = format!(
        "/admin/api/skills/{}/versions/{}",
        v1.skill_id, v2.version_id
    );
    let app_base = format!(
        "/v1/adehone/skills/{}/versions/{}",
        v1.skill_id, v2.version_id
    );

    assert_error(
        admin
            .post_json(&format!("{base}/block"), &transition(2, Some("  ")))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_error(
        admin
            .post_json(&format!("{base}/block"), &transition(7, Some("leak")))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    assert_error(
        admin
            .post_json(&format!("{base}/unblock"), &transition(2, None))
            .await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );
    assert_eq!(count_audits(&server, "skill.version_block").await, 0);

    let blocked: AdminSkillDetailResponse = admin
        .post_json(
            &format!("{base}/block"),
            &transition(2, Some("악성 스크립트 의심")),
        )
        .await
        .assert_status(StatusCode::OK)
        .json();
    let row = blocked
        .versions
        .iter()
        .find(|v| v.id == v2.version_id)
        .unwrap();
    assert_eq!(row.status, ApiSkillVersionStatus::Blocked);
    assert_eq!(row.version, 3);
    assert_eq!(row.block_reason.as_deref(), Some("악성 스크립트 의심"));
    assert_eq!(blocked.skill.blocked_version_count, 1);

    assert_error(
        bob_client.get(&format!("{app_base}/content")).await,
        StatusCode::FORBIDDEN,
        "version_blocked",
    );
    assert_error(
        bob_client
            .get(&format!("/v1/adehone/skill-shares/{}", share.id))
            .await,
        StatusCode::FORBIDDEN,
        "version_blocked",
    );
    // The catalog falls back to the newest version that is still allowed.
    let catalog: SkillListResponse = bob_client.get("/v1/adehone/skills").await.json();
    assert_eq!(
        catalog.items[0].latest_version_id.as_deref(),
        Some(v1.version_id.as_str())
    );

    assert_error(
        admin
            .post_json(&format!("{base}/block"), &transition(3, Some("again")))
            .await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );

    let restored: AdminSkillDetailResponse = admin
        .post_json(&format!("{base}/unblock"), &transition(3, None))
        .await
        .assert_status(StatusCode::OK)
        .json();
    let row = restored
        .versions
        .iter()
        .find(|v| v.id == v2.version_id)
        .unwrap();
    assert_eq!(row.status, ApiSkillVersionStatus::Active);
    assert_eq!(row.block_reason, None);
    bob_client
        .get(&format!("{app_base}/content"))
        .await
        .assert_status(StatusCode::OK);

    let log = audits(&admin).await;
    let block = log
        .iter()
        .find(|a| a.action == "skill.version_block")
        .unwrap();
    assert_eq!(block.target_id.as_deref(), Some(v2.version_id.as_str()));
    assert_eq!(
        block.metadata.as_ref().unwrap()["reason"],
        "악성 스크립트 의심"
    );
    assert!(log.iter().any(|a| a.action == "skill.version_unblock"));

    // A version ID cannot be addressed through another skill.
    assert_error(
        admin
            .post_json(
                &format!(
                    "/admin/api/skills/pkg_other/versions/{}/block",
                    v2.version_id
                ),
                &transition(4, Some("wrong parent")),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
}

/// TEST-SKILL-003: plaintext inspection returns exact bytes, is audited per file, is never cached,
/// and releases nothing when the audit record cannot be written.
#[tokio::test]
async fn test_skill_003_audited_plaintext_inspection() {
    let server = TestServer::spawn().await;
    let (admin, alice, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let published = publish(&admin, &alice_client, "corp.inspect", None).await;

    let d = detail(&admin, &published.skill_id).await;
    let skill = &d.versions[0].skills[0];
    assert_eq!(skill.name, "corp-review");
    let script = skill
        .files
        .iter()
        .find(|f| f.path == "scripts/check.sh")
        .unwrap();
    assert!(script.executable);
    // The inventory carries no file contents and reading it is not a plaintext view.
    assert!(!serde_json::to_string(&d)
        .unwrap()
        .contains("GOVERNED_SCRIPT_MARKER"));
    assert_eq!(count_audits(&server, "skill.plaintext_view").await, 0);

    let files = format!(
        "/admin/api/skills/{}/versions/{}/files",
        published.skill_id, published.version_id
    );
    let url = format!("{files}?skill=corp-review&path=scripts%2Fcheck.sh");
    let resp = admin.get(&url).await.assert_status(StatusCode::OK);
    assert_eq!(resp.headers.get("cache-control").unwrap(), "no-store");
    let file: AdminSkillFileContentResponse = resp.json();
    assert_eq!(file.content.as_deref(), Some(SCRIPT));
    assert_eq!(file.sha256, sha256_hex(SCRIPT.as_bytes()));
    assert!(file.executable);

    let log = audits(&admin).await;
    let view = log
        .iter()
        .find(|a| a.action == "skill.plaintext_view")
        .unwrap();
    assert_eq!(view.metadata.as_ref().unwrap()["path"], "scripts/check.sh");
    assert!(!serde_json::to_string(&log)
        .unwrap()
        .contains("GOVERNED_SCRIPT_MARKER"));

    for missing in [
        "?skill=corp-review&path=nope.txt",
        "?skill=corp-review&path=..%2F..%2Fplugin.json",
        "?skill=..&path=plugin.json",
    ] {
        assert_error(
            admin.get(&format!("{files}{missing}")).await,
            StatusCode::NOT_FOUND,
            "not_found",
        );
    }
    assert_error(
        admin.get(&format!("{files}?skill=corp-review")).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(count_audits(&server, "skill.plaintext_view").await, 1);

    // If the audit insert fails, the request fails and no plaintext is returned.
    sqlx::query(
        "CREATE TRIGGER deny_view_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action = 'skill.plaintext_view' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&server.db)
    .await
    .unwrap();
    let denied = admin
        .get(&url)
        .await
        .assert_status(StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!String::from_utf8_lossy(&denied.body).contains("GOVERNED_SCRIPT_MARKER"));
}

/// TEST-SKILL-004: only SystemAdmin/SkillAdmin cookie sessions with CSRF may govern skills;
/// owner change, link revocation and deletion are versioned, audited and reflected on the app API.
#[tokio::test]
async fn test_skill_004_rbac_owner_share_and_delete_governance() {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let bob_client = server.client().with_bearer(&bob.session.access_token);
    let published = publish(&admin, &alice_client, "corp.owned", None).await;
    let skill_url = format!("/admin/api/skills/{}", published.skill_id);
    let share: SkillShareSummaryDto = alice_client
        .post_json(
            &format!("/v1/adehone/skills/{}/shares", published.skill_id),
            &SkillShareCreateRequest {
                pinned_version_id: None,
                expires_in_hours: Some(1),
            },
        )
        .await
        .json();

    // App Bearer tokens and anonymous callers never reach the admin routes.
    for client in [&alice_client, &server.client()] {
        client
            .get("/admin/api/skills")
            .await
            .assert_status(StatusCode::UNAUTHORIZED);
        client
            .get("/admin/api/skill-shares")
            .await
            .assert_status(StatusCode::UNAUTHORIZED);
    }

    // Roles: UserAdmin and Auditor are refused, SkillAdmin is allowed.
    let users: AdminUserListResponse = admin.get("/admin/api/users").await.json();
    let bob_row = users
        .items
        .iter()
        .find(|u| u.login_id == "bob.dev")
        .unwrap();
    for role in ["USER_ADMIN", "AUDITOR", "SKILL_ADMIN"] {
        sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
            .bind(&bob_row.id)
            .execute(&server.db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO admin_roles (user_id, role, granted_at) VALUES (?, ?, '2026-12-01T00:00:00Z')")
            .bind(&bob_row.id)
            .bind(role)
            .execute(&server.db)
            .await
            .unwrap();
        let bob_admin = admin_login(&server, "bob.dev", "BobSkillPass!2026").await;
        let expected = if role == "SKILL_ADMIN" {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        for path in [
            "/admin/api/skills".to_owned(),
            skill_url.clone(),
            "/admin/api/skill-shares".to_owned(),
        ] {
            bob_admin.get(&path).await.assert_status(expected);
        }
        bob_admin
            .get(&format!(
                "{skill_url}/versions/{}/files?skill=corp-review&path=SKILL.md",
                published.version_id
            ))
            .await
            .assert_status(expected);
        if role != "SKILL_ADMIN" {
            bob_admin
                .delete_json(&skill_url, &transition(1, Some("no")))
                .await
                .assert_status(StatusCode::FORBIDDEN);
            bob_admin
                .delete_json(
                    &format!("/admin/api/skill-shares/{}", share.id),
                    &transition(1, Some("no")),
                )
                .await
                .assert_status(StatusCode::FORBIDDEN);
        }
    }

    // Mutations without the CSRF header are refused.
    let no_csrf = {
        let resp = server
            .client()
            .post_json(
                "/admin/api/auth/login",
                &AdminLoginRequest {
                    login_id: "sysadmin".into(),
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await;
        server
            .client()
            .with_admin_session(resp.extract_cookie_pair().unwrap(), None)
    };
    assert_error(
        no_csrf
            .delete_json(&skill_url, &transition(1, Some("no csrf")))
            .await,
        StatusCode::FORBIDDEN,
        "csrf_invalid",
    );

    // Owner change: target must be ACTIVE and different; success moves app-side management.
    let owner_url = format!("{skill_url}/owner");
    let change = |version, login: &str| AdminSkillOwnerUpdateRequest {
        version,
        owner_login_id: login.into(),
    };
    for bad in ["nobody.here", "alice.dev"] {
        assert_error(
            admin.patch_json(&owner_url, &change(2, bad)).await,
            StatusCode::BAD_REQUEST,
            "invalid_transfer_target",
        );
    }
    // Rejected attempts must not consume the optimistic lock.
    assert_eq!(detail(&admin, &published.skill_id).await.skill.version, 2);
    let moved: AdminSkillDetailResponse = admin
        .patch_json(&owner_url, &change(2, "Bob.Dev"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(moved.skill.owner_login_id, "bob.dev");
    assert_eq!(moved.skill.version, 3);
    assert_error(
        admin.patch_json(&owner_url, &change(2, "alice.dev")).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    let as_bob: SkillDetailResponse = bob_client
        .get(&format!("/v1/adehone/skills/{}", published.skill_id))
        .await
        .json();
    assert!(as_bob.can_manage);
    assert_error(
        alice_client
            .post_json(
                &format!(
                    "/v1/adehone/skills/{}/deletion-requests",
                    published.skill_id
                ),
                &SkillDeletionRequestCreate {
                    reason: "no longer the owner".into(),
                },
            )
            .await,
        StatusCode::FORBIDDEN,
        "not_skill_owner",
    );

    // Publishing a new version invalidates decisions made on the older state.
    server.clock.advance(1);
    publish(&admin, &bob_client, "corp.owned", Some(&published.skill_id)).await;
    assert_error(
        admin
            .delete_json(&skill_url, &transition(3, Some("stale")))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );

    // Share links: listed with effective state, revocation needs a reason and the current version.
    let shares: AdminSkillShareListResponse = admin.get("/admin/api/skill-shares").await.json();
    assert_eq!(shares.items.len(), 1);
    assert_eq!(shares.total, 1);
    assert_eq!(shares.items[0].state, ApiSkillShareState::Active);
    assert_eq!(shares.items[0].skill_name, "corp.owned");
    assert_eq!(shares.items[0].created_by_login_id, "alice.dev");
    let share_url = format!("/admin/api/skill-shares/{}", share.id);
    assert_error(
        admin.delete_json(&share_url, &transition(1, None)).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_error(
        admin
            .delete_json(&share_url, &transition(9, Some("stale")))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    admin
        .delete_json(&share_url, &transition(1, Some("외부 유출 우려")))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    bob_client
        .get(&format!("/v1/adehone/skill-shares/{}", share.id))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    assert_error(
        admin
            .delete_json(&share_url, &transition(2, Some("twice")))
            .await,
        StatusCode::CONFLICT,
        "invalid_status_transition",
    );

    // A link past its expiry is reported as expired using the server clock.
    let short: SkillShareSummaryDto = bob_client
        .post_json(
            &format!("/v1/adehone/skills/{}/shares", published.skill_id),
            &SkillShareCreateRequest {
                pinned_version_id: None,
                expires_in_hours: Some(1),
            },
        )
        .await
        .json();
    server.clock.advance(3601);
    let admin = admin_login(&server, "sysadmin", ADMIN_PASSWORD).await;
    let shares: AdminSkillShareListResponse = admin.get("/admin/api/skill-shares").await.json();
    let state_of = |id: &str| shares.items.iter().find(|s| s.id == id).unwrap().state;
    assert_eq!(state_of(&short.id), ApiSkillShareState::Expired);
    assert_eq!(state_of(&share.id), ApiSkillShareState::Revoked);
    // The summary counts every link in the same states as the list rows.
    let counts: AdminSkillShareCountsResponse =
        admin.get("/admin/api/skill-shares/summary").await.json();
    let rows_in = |state| shares.items.iter().filter(|s| s.state == state).count() as u64;
    assert_eq!(
        (counts.total, counts.active, counts.expired, counts.revoked),
        (
            shares.total,
            rows_in(ApiSkillShareState::Active),
            rows_in(ApiSkillShareState::Expired),
            rows_in(ApiSkillShareState::Revoked)
        )
    );
    assert_eq!((counts.expired, counts.revoked), (1, 1));

    // Delete requires a recent password re-authentication.
    server.clock.advance(6 * 60);
    let current = detail(&admin, &published.skill_id).await.skill.version;
    assert_error(
        admin
            .delete_json(&skill_url, &transition(current, Some("폐기")))
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: ADMIN_PASSWORD.into(),
            },
        )
        .await
        .assert_status(StatusCode::NO_CONTENT);

    // A reservation taken before deletion must not resurrect the skill.
    let bob_client = {
        let refreshed: RefreshResponse = server
            .client()
            .post_json(
                "/v1/adehone/auth/refresh",
                &RefreshRequest {
                    refresh_token: bob.session.refresh_token.clone(),
                },
            )
            .await
            .assert_status(StatusCode::OK)
            .json();
        server.client().with_bearer(&refreshed.session.access_token)
    };
    let pending: SkillUploadReserveResponse = bob_client
        .post_json(
            "/v1/adehone/skills/uploads",
            &SkillUploadReserveRequest {
                skill_id: Some(published.skill_id.clone()),
                name: "corp.owned".into(),
                ..Default::default()
            },
        )
        .await
        .json();

    admin
        .delete_json(&skill_url, &transition(current, Some("폐기")))
        .await
        .assert_status(StatusCode::NO_CONTENT);

    let archive =
        build_valid_bundle_archive(&pending.skill_id, &pending.version_id, "corp.owned", SCRIPT);
    upload_and_finalize(&bob_client, &pending.upload_id, &archive)
        .await
        .assert_status(StatusCode::CONFLICT);
    bob_client
        .get(&format!("/v1/adehone/skills/{}", published.skill_id))
        .await
        .assert_status(StatusCode::NOT_FOUND);

    let gone = detail(&admin, &published.skill_id).await;
    assert_eq!(gone.skill.status, ApiSkillStatus::Deleted);
    assert!(gone
        .shares
        .iter()
        .all(|s| s.state == ApiSkillShareState::Revoked));
    admin
        .get(&format!(
            "{skill_url}/versions/{}/files?skill=corp-review&path=SKILL.md",
            published.version_id
        ))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    assert_error(
        admin
            .delete_json(&skill_url, &transition(gone.skill.version, Some("again")))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    let actions: Vec<String> = audits(&admin).await.into_iter().map(|a| a.action).collect();
    for expected in [
        "skill.owner_change",
        "skill_share.admin_revoke",
        "skill.admin_delete",
    ] {
        assert!(actions.iter().any(|a| a == expected), "missing {expected}");
    }
}

/// TEST-SKILL-005: search, status filter and keyset pagination visit every row exactly once;
/// deleting a user with `dispose` also revokes the links of the disposed skills.
#[tokio::test]
async fn test_skill_005_listing_pagination_and_user_disposal() {
    let server = TestServer::spawn().await;
    let (admin, alice, _) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(&alice.session.access_token);
    let published = publish(&admin, &alice_client, "corp.real-one", None).await;
    alice_client
        .post_json(
            &format!("/v1/adehone/skills/{}/shares", published.skill_id),
            &SkillShareCreateRequest {
                pinned_version_id: None,
                expires_in_hours: None,
            },
        )
        .await
        .assert_status(StatusCode::CREATED);

    // 55 more skills, several sharing one timestamp so the `id` tie-breaker is exercised.
    let (owner_id,): (String,) = sqlx::query_as("SELECT owner_id FROM skills WHERE id = ?")
        .bind(&published.skill_id)
        .fetch_one(&server.db)
        .await
        .unwrap();
    for i in 0..55 {
        sqlx::query("INSERT INTO skills (id, owner_id, name, created_at) VALUES (?, ?, ?, ?)")
            .bind(format!("pkg_seed_{:02}", (i * 37) % 55))
            .bind(&owner_id)
            .bind(format!("seed.skill-{i:02}"))
            .bind(format!("2026-11-{:02}T00:00:00Z", 1 + i / 10))
            .execute(&server.db)
            .await
            .unwrap();
    }

    let first: AdminSkillListResponse = admin.get("/admin/api/skills").await.json();
    assert_eq!(first.items.len(), 50);
    let cursor = first.next_cursor.expect("second page");
    let second: AdminSkillListResponse = admin
        .get(&format!("/admin/api/skills?cursor={cursor}"))
        .await
        .json();
    assert_eq!(second.items.len(), 6);
    assert_eq!(second.next_cursor, None);
    // Every page states the whole list's size.
    assert_eq!((first.total, second.total), (56, 56));
    // The summary counts all 56, not one page, with the same per-skill numbers as the rows.
    let counts: AdminSkillCountsResponse = admin.get("/admin/api/skills/summary").await.json();
    let rows: Vec<_> = first.items.iter().chain(&second.items).collect();
    assert_eq!(
        (
            counts.total,
            counts.approved,
            counts.versions,
            counts.blocked_versions
        ),
        (
            56,
            rows.iter().filter(|s| s.approved_version_count > 0).count() as u64,
            rows.iter().map(|s| s.version_count as u64).sum(),
            rows.iter().map(|s| s.blocked_version_count as u64).sum()
        )
    );
    let ids: std::collections::HashSet<_> = first
        .items
        .iter()
        .chain(&second.items)
        .map(|s| s.id.clone())
        .collect();
    assert_eq!(ids.len(), 56);

    assert_error(
        admin.get("/admin/api/skills?cursor=!!!").await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_error(
        admin.get("/admin/api/skills?status=BLOCKED").await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    let found: AdminSkillListResponse = admin.get("/admin/api/skills?q=REAL-one").await.json();
    assert_eq!((found.items.len(), found.total), (1, 1));

    let users: AdminUserListResponse = admin.get("/admin/api/users?q=alice.dev").await.json();
    admin
        .request(
            Method::DELETE,
            &format!("/admin/api/users/{owner_id}"),
            Some(
                &serde_json::to_string(&AdminUserDeleteRequest {
                    version: users.items[0].version,
                    reason: "퇴사".into(),
                    asset_disposition: AssetDisposition::Dispose,
                    transfer_to_user_id: None,
                })
                .unwrap(),
            ),
        )
        .await
        .assert_status(StatusCode::NO_CONTENT);

    let live: AdminSkillListResponse = admin.get("/admin/api/skills?status=ACTIVE").await.json();
    assert!(live.items.is_empty());
    assert_eq!(live.total, 0);
    // Deleted skills drop out of the summary.
    let counts: AdminSkillCountsResponse = admin.get("/admin/api/skills/summary").await.json();
    assert_eq!((counts.total, counts.versions), (0, 0));
    let d = detail(&admin, &published.skill_id).await;
    assert_eq!(d.skill.status, ApiSkillStatus::Deleted);
    assert_eq!(d.skill.owner_status, ApiUserStatus::Deleted);
    assert_eq!(d.shares[0].state, ApiSkillShareState::Revoked);
}
