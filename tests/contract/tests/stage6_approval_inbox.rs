//! Stage 6 approval inbox, user side: pending counts and the decision history
//! (`docs/user-approval.md` §9).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const PASSWORD: &str = "CorpRootKey!2026";
const USER_PASSWORD: &str = "ApplicantStrongPass!99";
const IDLE_SECONDS: i64 = 30 * 60;
const SUMMARY: &str = "/admin/api/approvals/summary";
const HISTORY: &str = "/admin/api/approvals/history";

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
    assert_eq!(resp.status, StatusCode::OK, "admin login must succeed");
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn system_admin(server: &TestServer) -> TestClient {
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    console_login(server, "sysadmin", PASSWORD).await
}

fn signup_body(form: &SignupSettingsResponse, login_id: &str, name: &str) -> SignupRequest {
    SignupRequest {
        login_id: login_id.into(),
        password: USER_PASSWORD.into(),
        name: name.into(),
        department: Some("Engineering".into()),
        email: Some("applicant@example.com".into()),
        phone: Some("010-1234-5678".into()),
        purpose: "Secret purpose text that history must not expose".into(),
        group_id: None,
        terms_version: form.terms_version.clone(),
    }
}

async fn signup(server: &TestServer, login_id: &str, name: &str) {
    let form: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body(&form, login_id, name),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
}

async fn resubmit(server: &TestServer, login_id: &str, name: &str) {
    resubmit_with_purpose(server, login_id, name, None).await;
}

async fn resubmit_with_purpose(
    server: &TestServer,
    login_id: &str,
    name: &str,
    purpose: Option<&str>,
) {
    let form: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    let mut body = signup_body(&form, login_id, name);
    if let Some(purpose) = purpose {
        body.purpose = purpose.into();
    }
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups/resubmit",
            &json!({
                "loginId": login_id,
                "currentPassword": USER_PASSWORD,
                "name": body.name,
                "department": body.department,
                "email": body.email,
                "phone": body.phone,
                "purpose": body.purpose,
                "termsVersion": body.terms_version,
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
}

async fn find_user(admin: &TestClient, login_id: &str) -> AdminUserListItemDto {
    let list: AdminUserListResponse = admin
        .get(&format!("/admin/api/users?q={login_id}"))
        .await
        .json();
    list.items
        .into_iter()
        .find(|u| u.login_id == login_id)
        .expect("user exists")
}

/// Runs one state transition one second after the previous event, so ordering is deterministic.
async fn decide(
    server: &TestServer,
    admin: &TestClient,
    login_id: &str,
    verb: &str,
    reason: Option<&str>,
) {
    server.clock.advance(1);
    let user = find_user(admin, login_id).await;
    let resp = admin
        .post_json(
            &format!("/admin/api/users/{}/{verb}", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: reason.map(str::to_owned),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{verb} {login_id}");
}

/// A console session for an account holding exactly `roles`.
async fn role_session(
    server: &TestServer,
    admin: &TestClient,
    login_id: &str,
    roles: &[ApiAdminRole],
) -> TestClient {
    signup(server, login_id, "Role Holder").await;
    decide(server, admin, login_id, "approve", None).await;
    let user = find_user(admin, login_id).await;
    let reauth = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT);
    let granted = admin
        .put_json(
            &format!("/admin/api/users/{}/roles", user.id),
            &json!({ "version": user.version, "roles": roles }),
        )
        .await;
    assert!(
        granted.status.is_success(),
        "grant roles: {}",
        granted.status
    );
    console_login(server, login_id, USER_PASSWORD).await
}

async fn history(client: &TestClient, query: &str) -> ApprovalHistoryListResponse {
    let resp = client.get(&format!("{HISTORY}{query}")).await;
    assert_eq!(resp.status, StatusCode::OK, "history{query}");
    resp.json()
}

fn assert_error(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(resp.status, status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

/// TEST-APR-001: pending counts are exact beyond one list page, limited by role, and polling them
/// never keeps an idle admin session alive.
#[tokio::test]
async fn test_apr_001_pending_summary_counts_roles_and_idle_timeout() {
    let server = TestServer::spawn().await;
    let admin = system_admin(&server).await;

    let empty: ApprovalSummaryResponse = admin.get(SUMMARY).await.json();
    assert_eq!(empty.pending_users, Some(0));

    for i in 0..60 {
        sqlx::query(
            "INSERT INTO users (id, login_id, name, status, created_at) VALUES (?, ?, 'Seed', 'PENDING', '2026-10-01T00:00:00Z')",
        )
        .bind(format!("usr_seed_{i:02}"))
        .bind(format!("seed.user{i:02}"))
        .execute(&server.db)
        .await
        .unwrap();
    }
    let counted: ApprovalSummaryResponse = admin.get(SUMMARY).await.json();
    assert_eq!(counted.pending_users, Some(60));
    assert_eq!(counted.pending_skills, Some(0));

    let user_admin = role_session(&server, &admin, "user.admin", &[ApiAdminRole::UserAdmin]).await;
    let seen: ApprovalSummaryResponse = user_admin.get(SUMMARY).await.json();
    assert_eq!(seen.pending_users, Some(60));
    for (login, role, visible) in [
        (
            "skill.admin",
            ApiAdminRole::SkillAdmin,
            json!({ "pendingSkills": 0, "pendingSkillDeletions": 0 }),
        ),
        ("audit.reader", ApiAdminRole::Auditor, json!({})),
    ] {
        let other = role_session(&server, &admin, login, &[role]).await;
        let resp = other.get(SUMMARY).await;
        assert_eq!(resp.status, StatusCode::OK);
        assert_eq!(resp.json::<Value>(), visible, "{login}");
    }

    assert_eq!(
        server.client().get(SUMMARY).await.status,
        StatusCode::UNAUTHORIZED
    );

    // Polling right up to the idle limit must not extend it.
    let idle = console_login(&server, "sysadmin", PASSWORD).await;
    server.clock.advance(IDLE_SECONDS - 60);
    assert_eq!(idle.get(SUMMARY).await.status, StatusCode::OK);
    server.clock.advance(61);
    assert_error(
        &idle.get(SUMMARY).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );

    // An ordinary request still slides the timeout.
    let active = console_login(&server, "sysadmin", PASSWORD).await;
    server.clock.advance(IDLE_SECONDS - 60);
    assert_eq!(active.get("/admin/api/users").await.status, StatusCode::OK);
    server.clock.advance(61);
    assert_eq!(active.get(SUMMARY).await.status, StatusCode::OK);
}

/// TEST-APR-002: the history list holds decisions only, newest first, with filters, keyset
/// pagination, and read access limited to roles that may see user history.
#[tokio::test]
async fn test_apr_002_decision_history_list_filters_pagination_and_roles() {
    let server = TestServer::spawn().await;
    let admin = system_admin(&server).await;

    signup(&server, "alice.kim", "Alice Kim").await;
    decide(
        &server,
        &admin,
        "alice.kim",
        "reject",
        Some("Purpose unclear"),
    )
    .await;
    server.clock.advance(1);
    resubmit(&server, "alice.kim", "Alice Kim").await;
    decide(&server, &admin, "alice.kim", "approve", None).await;
    decide(
        &server,
        &admin,
        "alice.kim",
        "revoke",
        Some("Left the team"),
    )
    .await;
    decide(&server, &admin, "alice.kim", "reinstate", None).await;

    signup(&server, "bob.lee", "Bob Lee").await;
    decide(
        &server,
        &admin,
        "bob.lee",
        "reject",
        Some("Duplicate request"),
    )
    .await;

    // A request that nobody has decided yet is not history.
    server.clock.advance(1);
    signup(&server, "carol.park", "Carol Park").await;

    let all = history(&admin, "").await;
    let actions: Vec<_> = all.items.iter().map(|i| i.action).collect();
    use ApiApprovalAction::{Approved, Reinstated, Rejected, Revoked};
    assert_eq!(
        actions,
        vec![Rejected, Reinstated, Revoked, Approved, Rejected],
        "newest first, applicant steps excluded"
    );
    assert_eq!(all.next_cursor, None);
    let newest = &all.items[0];
    assert_eq!(newest.target_type, ApiApprovalTargetType::User);
    assert_eq!(newest.target_login_id.as_deref(), Some("bob.lee"));
    assert_eq!(newest.target_name.as_deref(), Some("Bob Lee"));
    assert_eq!(newest.actor_login_id.as_deref(), Some("sysadmin"));
    assert_eq!(newest.actor_name.as_deref(), Some("System Admin"));
    assert_eq!(newest.reason.as_deref(), Some("Duplicate request"));
    assert!(!newest.target_deleted);

    let rejected = history(&admin, "?action=REJECTED").await;
    assert_eq!(rejected.items.len(), 2);
    assert!(rejected.items.iter().all(|i| i.action == Rejected));
    assert_eq!(history(&admin, "?action=APPROVED").await.items.len(), 1);
    assert_eq!(history(&admin, "?action=REINSTATED").await.items.len(), 1);
    assert_eq!(history(&admin, "?action=DELETED").await.items.len(), 0);
    assert_eq!(history(&admin, "?targetType=user").await.items.len(), 5);
    assert_eq!(history(&admin, "?q=BOB").await.items.len(), 1);
    assert_eq!(history(&admin, "?q=alice%20kim").await.items.len(), 4);

    let boundary = &all.items[2].created_at;
    assert_eq!(
        history(&admin, &format!("?from={boundary}"))
            .await
            .items
            .len(),
        3
    );
    assert_eq!(
        history(&admin, &format!("?to={boundary}"))
            .await
            .items
            .len(),
        3
    );

    for bad in [
        "?action=REQUESTED",
        "?action=RESUBMITTED",
        "?action=WITHDRAWN",
        "?action=OWNER_DELETED",
        "?action=NOPE",
        "?targetType=bundle",
        "?from=2026-12-01",
        "?cursor=not-a-cursor",
    ] {
        assert_error(
            &admin.get(&format!("{HISTORY}{bad}")).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }

    let auditor = role_session(&server, &admin, "audit.reader", &[ApiAdminRole::Auditor]).await;
    let user_admin = role_session(&server, &admin, "user.admin", &[ApiAdminRole::UserAdmin]).await;
    for reader in [&auditor, &user_admin] {
        assert_eq!(history(reader, "?q=bob.lee").await.items.len(), 1);
    }
    let skill_admin =
        role_session(&server, &admin, "skill.admin", &[ApiAdminRole::SkillAdmin]).await;
    assert!(history(&skill_admin, "").await.items.is_empty());
    assert_error(
        &skill_admin.get(&format!("{HISTORY}?targetType=user")).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    assert_eq!(
        server.client().get(HISTORY).await.status,
        StatusCode::UNAUTHORIZED
    );

    // 120 more decisions sharing timestamps, with IDs unrelated to their order.
    let bob = find_user(&admin, "bob.lee").await;
    for i in 0..120 {
        sqlx::query(
            r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, created_at)
               VALUES (?, ?, 'PENDING', 'REJECTED', ?)"#,
        )
        .bind(format!("ush_seed_{:03}", (i * 53) % 120))
        .bind(&bob.id)
        .bind(format!("2026-10-{:02}T00:00:00Z", 1 + i / 10))
        .execute(&server.db)
        .await
        .unwrap();
    }
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    let mut query = "?q=bob.lee".to_owned();
    loop {
        let page = history(&admin, &query).await;
        assert!(page.items.len() <= 50);
        // Every page states how many decisions match the filters in all.
        assert_eq!(page.total, 121);
        total += page.items.len();
        seen.extend(page.items.into_iter().map(|i| i.id));
        match page.next_cursor {
            Some(c) => query = format!("?q=bob.lee&cursor={c}"),
            None => break,
        }
    }
    assert_eq!((total, seen.len()), (121, 121));
}

/// TEST-APR-003: a target's timeline shows every step in order, carries each signup submission on
/// its request and on the decision that followed it (ADR-0016), exposes no other applicant
/// details, and hides the identity and submissions of a deleted account.
#[tokio::test]
async fn test_apr_003_target_timeline_minimal_identity_and_deleted_accounts() {
    let server = TestServer::spawn().await;
    let admin = system_admin(&server).await;
    signup(&server, "alice.kim", "Alice Kim").await;
    decide(
        &server,
        &admin,
        "alice.kim",
        "reject",
        Some("Purpose unclear"),
    )
    .await;
    server.clock.advance(1);
    resubmit_with_purpose(
        &server,
        "alice.kim",
        "Alice Kim",
        Some("Second purpose after the rejection"),
    )
    .await;
    decide(&server, &admin, "alice.kim", "approve", None).await;
    let alice = find_user(&admin, "alice.kim").await;
    let url = format!("{HISTORY}/user/{}", alice.id);

    let auditor = role_session(&server, &admin, "audit.reader", &[ApiAdminRole::Auditor]).await;
    let resp = auditor.get(&url).await;
    assert_eq!(resp.status, StatusCode::OK);
    let raw: Value = resp.json();
    let mut keys: Vec<&str> = raw
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "entries",
            "name",
            "targetDeleted",
            "targetId",
            "targetType",
            "user",
            "version",
        ]
    );
    let mut identity: Vec<&str> = raw["user"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    identity.sort_unstable();
    assert_eq!(identity, ["department", "loginId", "status"]);
    // Auditors read the submissions, contact details masked until an audited reveal (ADR-0016,
    // ADR-0026); nothing else about the applicant.
    let mut submission: Vec<&str> = raw["entries"][0]["application"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    submission.sort_unstable();
    assert_eq!(
        submission,
        [
            "department",
            "emailMasked",
            "name",
            "phoneMasked",
            "purpose",
            "requestId",
            "submittedAt"
        ]
    );

    let detail: ApprovalHistoryDetailResponse = resp.json();
    use ApiApprovalAction::{Approved, Deleted, Rejected, Requested, Resubmitted};
    let steps: Vec<_> = detail.entries.iter().map(|e| e.action).collect();
    assert_eq!(steps, vec![Requested, Rejected, Resubmitted, Approved]);
    assert_eq!(detail.user.as_ref().unwrap().status, ApiUserStatus::Active);
    assert_eq!(
        detail.user.as_ref().unwrap().department.as_deref(),
        Some("Engineering")
    );
    assert_eq!(detail.entries[1].reason.as_deref(), Some("Purpose unclear"));
    assert_eq!(
        detail.entries[1].actor_login_id.as_deref(),
        Some("sysadmin")
    );
    // The flow names the actor as `name(loginId)`.
    assert_eq!(
        detail.entries[1].actor_name.as_deref(),
        Some("System Admin")
    );
    assert_eq!(
        detail.entries[2].actor_login_id.as_deref(),
        Some("alice.kim")
    );

    // The rejection keeps the first submission; the approval is about the resubmission.
    let purpose = |i: usize| {
        detail.entries[i]
            .application
            .as_ref()
            .map(|a| (a.request_id.as_str(), a.purpose.as_str()))
    };
    let first = Some((
        detail.entries[0].id.as_str(),
        "Secret purpose text that history must not expose",
    ));
    let second = Some((
        detail.entries[2].id.as_str(),
        "Second purpose after the rejection",
    ));
    assert_eq!(
        (purpose(0), purpose(1), purpose(2), purpose(3)),
        (first, first, second, second)
    );
    let submitted = detail.entries[2].application.as_ref().unwrap();
    assert_eq!(submitted.name, "Alice Kim");
    assert_eq!(submitted.department.as_deref(), Some("Engineering"));
    assert_eq!(submitted.submitted_at, detail.entries[2].created_at);

    let skill_admin =
        role_session(&server, &admin, "skill.admin", &[ApiAdminRole::SkillAdmin]).await;
    assert_error(
        &skill_admin.get(&url).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    for missing in [
        format!("{HISTORY}/user/usr_missing"),
        format!("{HISTORY}/skill/{}", alice.id),
    ] {
        assert_error(
            &admin.get(&missing).await,
            StatusCode::NOT_FOUND,
            "not_found",
        );
    }

    server.clock.advance(1);
    let alice = find_user(&admin, "alice.kim").await;
    let reauth = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT);
    let deleted = admin
        .delete_json(
            &format!("/admin/api/users/{}", alice.id),
            &json!({ "version": alice.version, "reason": "Retired", "assetDisposition": "dispose" }),
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let after: ApprovalHistoryDetailResponse = admin.get(&url).await.json();
    assert!(after.target_deleted);
    assert_eq!(after.user.as_ref().unwrap().login_id, None);
    assert_eq!(after.name, None);
    assert_eq!(after.user.as_ref().unwrap().department, None);
    assert_eq!(after.user.as_ref().unwrap().status, ApiUserStatus::Deleted);
    assert_eq!(after.entries.last().unwrap().action, Deleted);
    // Deleting the account wipes its submissions with the rest of its personal data.
    assert!(after.entries.iter().all(|e| e.application.is_none()));
    let raw_after = String::from_utf8(admin.get(&url).await.body).unwrap();
    assert!(!raw_after.contains("purpose"));
    // The deleted account was the actor of its own signup steps.
    assert_eq!(after.entries[0].actor_login_id, None);
    assert_eq!(after.entries[0].actor_name, None);

    let list = history(&admin, "?action=DELETED").await;
    assert_eq!(list.items.len(), 1);
    assert!(list.items[0].target_deleted);
    assert_eq!(list.items[0].target_login_id, None);
    assert_eq!(list.items[0].target_name, None);
}
