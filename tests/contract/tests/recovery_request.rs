//! Help with a forgotten password or login ID from an administrator (ADR-0044 decision 6,
//! ADR-0053; `TEST-RCV-001` to `TEST-RCV-005`).
//!
//! The person asks on the open pages without signing in; the answer is the same `202` whatever
//! matched, and the request is filed after the answer, so a test waits for it with
//! `wait_recovery_requests_filed` before it reads the queue.

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::entry_limit::{Entry, Rule, Scope};
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const PASSWORD_ASK: &str = "/v1/synapse-lab/recovery/password/admin-request";
const LOGIN_ID_ASK: &str = "/v1/synapse-lab/recovery/login-id/admin-request";
const REQUESTS: &str = "/admin/api/users/recovery-requests";
const QUEUE: &str = "/admin/api/approvals/user-queue";

async fn ask_password(c: &TestClient, login_id: &str, name: &str) -> TestResponse {
    c.post_json(PASSWORD_ASK, &json!({ "loginId": login_id, "name": name }))
        .await
}

async fn ask_login_id(c: &TestClient, name: &str, department: Option<&str>) -> TestResponse {
    c.post_json(
        LOGIN_ID_ASK,
        &json!({ "name": name, "department": department }),
    )
    .await
}

/// The answer a caller gets, which carries nothing but `received`.
#[track_caller]
fn received(resp: TestResponse) {
    let resp = expect(resp, StatusCode::ACCEPTED);
    let raw: Value = resp.json();
    assert_eq!(raw, json!({ "received": true }));
}

async fn pending(w: &World) -> AdminRecoveryRequestListResponse {
    w.server.state().wait_recovery_requests_filed().await;
    expect(w.admin.get(REQUESTS).await, StatusCode::OK).json()
}

async fn count_rows(server: &TestServer, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&server.db).await.unwrap()
}

async fn approve(w: &World, item: &AdminRecoveryRequestDto) -> TestResponse {
    reauth(&w.admin).await;
    w.admin
        .post_json(
            &format!("{REQUESTS}/{}/approve", item.id),
            &json!({ "version": item.version }),
        )
        .await
}

async fn reject(w: &World, item: &AdminRecoveryRequestDto, reason: Option<&str>) -> TestResponse {
    w.admin
        .post_json(
            &format!("{REQUESTS}/{}/reject", item.id),
            &json!({ "version": item.version, "reason": reason }),
        )
        .await
}

#[tokio::test]
async fn test_rcv_001_every_input_gets_the_same_answer_and_only_a_match_files_a_request() {
    let w = world().await;
    let anon = w.server.client();

    // An account that matches, and inputs that must not file anything: an unknown ID, a wrong
    // name, a different case of the name, an administrator, a revoked account.
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    received(ask_password(&anon, "nobody.here", "Alice Dev").await);
    received(ask_password(&anon, "bob.dev", "Not Bob").await);
    received(ask_password(&anon, "bob.dev", "bob dev").await);
    received(ask_password(&anon, "admin", "Administrator").await);

    let list = pending(&w).await;
    assert_eq!(list.total, 1, "{list:?}");
    let item = &list.items[0];
    assert_eq!(item.kind, ApiRecoveryKind::Password);
    assert_eq!(item.user_id, w.alice_id);
    assert_eq!(item.login_id, "alice.dev");
    assert!(!item.account_is_protected);

    // The login ID is matched whatever its case, and padding is trimmed.
    received(ask_password(&anon, "  BOB.DEV ", "Bob Dev").await);
    assert_eq!(pending(&w).await.total, 2);

    // Malformed input is the same refusal for everyone, and the body is not echoed.
    let bad = anon
        .post_json(PASSWORD_ASK, &json!({ "loginId": "", "name": "Alice Dev" }))
        .await;
    let body = refused(bad, StatusCode::BAD_REQUEST, "validation_error");
    assert_eq!(body.details.unwrap()["field"], "loginId");
    let unreadable = anon
        .request(
            http::Method::POST,
            PASSWORD_ASK,
            Some("{\"loginId\": \"alice.dev\", \"secret-looking\": "),
        )
        .await;
    assert_eq!(unreadable.status, StatusCode::BAD_REQUEST);
    assert!(!String::from_utf8_lossy(&unreadable.body).contains("secret-looking"));
}

#[tokio::test]
async fn test_rcv_001_one_request_waits_per_account_and_the_audit_row_holds_no_value() {
    let w = world().await;
    let anon = w.server.client();

    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    // Asking again, and asking for the other thing, files nothing more.
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    received(ask_login_id(&anon, "Alice Dev", None).await);
    let list = pending(&w).await;
    assert_eq!(list.total, 1);
    assert_eq!(list.items[0].kind, ApiRecoveryKind::Password);

    let audits: Vec<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT actor_id, target_id, metadata_json FROM audit_logs WHERE action = 'user.recovery_requested'",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audits.len(), 1);
    // Nobody signed in, so nobody is named as the actor; the typed values are nowhere.
    assert_eq!(audits[0].0, None);
    assert_eq!(audits[0].1.as_deref(), Some(w.alice_id.as_str()));
    let details = audits[0].2.clone().unwrap();
    assert!(!details.contains("alice.dev") && !details.contains("Alice Dev"));
}

#[tokio::test]
async fn test_rcv_002_a_login_id_request_needs_exactly_one_match_and_the_department_narrows_it() {
    let w = world().await;
    let anon = w.server.client();
    // Two active people with one name cannot be told apart.
    sqlx::query("UPDATE users SET name = 'Same Name' WHERE id IN (?, ?)")
        .bind(&w.alice_id)
        .bind(&w.bob_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET department = 'Platform' WHERE id = ?")
        .bind(&w.alice_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET department = 'Sales' WHERE id = ?")
        .bind(&w.bob_id)
        .execute(&w.server.db)
        .await
        .unwrap();

    received(ask_login_id(&anon, "Same Name", None).await);
    assert_eq!(pending(&w).await.total, 0);

    received(ask_login_id(&anon, "Same Name", Some("Platform")).await);
    let list = pending(&w).await;
    assert_eq!(list.total, 1);
    assert_eq!(list.items[0].kind, ApiRecoveryKind::LoginId);
    assert_eq!(list.items[0].user_id, w.alice_id);

    // The wrong department matches nobody.
    received(ask_login_id(&anon, "Same Name", Some("Legal")).await);
    assert_eq!(pending(&w).await.total, 1);
}

#[tokio::test]
async fn test_rcv_003_approving_a_password_request_resets_it_once_and_audits_without_the_value() {
    let w = world().await;
    let anon = w.server.client();
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    let item = pending(&w).await.items.remove(0);

    // A recent re-authentication is required to approve.
    w.server.clock.advance(6 * 60);
    let denied = w
        .admin
        .post_json(
            &format!("{REQUESTS}/{}/approve", item.id),
            &json!({ "version": item.version }),
        )
        .await;
    refused(denied, StatusCode::FORBIDDEN, "reauth_required");

    let resp = expect(approve(&w, &item).await, StatusCode::OK);
    assert_eq!(
        resp.headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let done: AdminRecoveryApproveResponse = resp.json();
    assert_eq!(done.kind, ApiRecoveryKind::Password);
    let temp = done.temporary_password.expect("temporary password");
    assert!(done.expires_at.is_some() && done.login_id.is_none());

    // The old password stops working, the temporary one forces a change, and every app session
    // of the account has ended.
    let old = w
        .server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &json!({ "loginId": "alice.dev", "password": ALICE_PASSWORD, "client": {"name": "t", "version": "1"} }),
        )
        .await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = w
        .server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &json!({ "loginId": "alice.dev", "password": temp, "client": {"name": "t", "version": "1"} }),
        )
        .await;
    refused(new, StatusCode::FORBIDDEN, "password_change_required");
    assert_eq!(
        w.alice.get("/v1/synapse-lab/me").await.status,
        StatusCode::UNAUTHORIZED
    );

    // Decided: the queue is empty, a second approval is `409`, the temporary password is nowhere.
    assert_eq!(pending(&w).await.total, 0);
    refused(
        approve(&w, &item).await,
        StatusCode::CONFLICT,
        "recovery_request_closed",
    );
    let audits: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(metadata_json, '') FROM audit_logs WHERE action IN ('user.recovery_request_approved', 'user.password_reset')",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audits.len(), 2);
    assert!(audits.iter().all(|d| !d.contains(&temp)));
    assert!(audits.iter().any(|d| d.contains("recovery_request")));

    // A new request may be filed again.
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    assert_eq!(pending(&w).await.total, 1);
}

#[tokio::test]
async fn test_rcv_003_approving_a_login_id_request_shows_the_id_once_and_changes_nothing() {
    let w = world().await;
    let anon = w.server.client();
    received(ask_login_id(&anon, "Alice Dev", None).await);
    let item = pending(&w).await.items.remove(0);

    let done: AdminRecoveryApproveResponse =
        expect(approve(&w, &item).await, StatusCode::OK).json();
    assert_eq!(done.kind, ApiRecoveryKind::LoginId);
    assert_eq!(done.login_id.as_deref(), Some("alice.dev"));
    assert!(done.temporary_password.is_none());
    // Nothing about the account changed: the same password still signs in.
    assert_eq!(
        w.alice.get("/v1/synapse-lab/me").await.status,
        StatusCode::OK
    );
    // The ID is in no audit row.
    let leaked = count_rows(
        &w.server,
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE '%alice.dev%'",
    )
    .await;
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn test_rcv_004_a_rejection_needs_a_reason_and_leaves_the_account_alone() {
    let w = world().await;
    let anon = w.server.client();
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    let item = pending(&w).await.items.remove(0);

    refused(
        reject(&w, &item, None).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    // A stale version is a conflict, not a decision.
    let stale = AdminRecoveryRequestDto {
        version: item.version + 5,
        ..item.clone()
    };
    refused(
        reject(&w, &stale, Some("not sure it is them")).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    expect(
        reject(&w, &item, Some("could not confirm who asked")).await,
        StatusCode::NO_CONTENT,
    );
    assert_eq!(pending(&w).await.total, 0);
    assert_eq!(
        w.alice.get("/v1/synapse-lab/me").await.status,
        StatusCode::OK
    );

    // The history keeps both steps, with the reason on the decision and no actor on the opening.
    let timeline: Value = expect(
        w.admin
            .get(&format!("/admin/api/approvals/history/user/{}", w.alice_id))
            .await,
        StatusCode::OK,
    )
    .json();
    let actions: Vec<&str> = timeline["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["action"].as_str())
        .collect();
    assert!(
        actions.contains(&"PASSWORD_RECOVERY_REQUESTED"),
        "{actions:?}"
    );
    assert!(
        actions.contains(&"PASSWORD_RECOVERY_REJECTED"),
        "{actions:?}"
    );
    let history: Value = expect(
        w.admin
            .get("/admin/api/approvals/history?targetType=user")
            .await,
        StatusCode::OK,
    )
    .json();
    let rejected = history["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["action"] == "PASSWORD_RECOVERY_REJECTED")
        .expect("the decision is in the list");
    assert_eq!(rejected["reason"], "could not confirm who asked");
    assert!(history["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["action"] != "PASSWORD_RECOVERY_REQUESTED"));
}

#[tokio::test]
async fn test_rcv_004_only_system_and_user_administrators_see_and_decide_them() {
    let w = world().await;
    let anon = w.server.client();
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    let item = pending(&w).await.items.remove(0);

    // The account queue and the summary carry it for an administrator.
    let queue: AdminUserQueueListResponse = expect(w.admin.get(QUEUE).await, StatusCode::OK).json();
    let entry = queue
        .items
        .iter()
        .find(|e| e.kind == ApiUserQueueEntryKind::Recovery)
        .expect("a recovery entry");
    assert_eq!(entry.recovery_request.as_ref().unwrap().id, item.id);
    let summary: Value = expect(
        w.admin.get("/admin/api/approvals/summary").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(summary["pendingRecoveryRequests"], 1);

    // An ordinary account is no administrator. (A deputy is refused too: the probe of
    // `delegate_approval.rs` runs every administrator endpoint as one.)
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(bob.get(REQUESTS).await, StatusCode::FORBIDDEN, "forbidden");
    refused(
        bob.post_json(
            &format!("{REQUESTS}/{}/approve", item.id),
            &json!({ "version": item.version }),
        )
        .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    // The app token of the account is no key to the administrator API.
    assert_eq!(w.bob.get(REQUESTS).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_rcv_004_nobody_decides_for_an_account_that_became_an_administrator_after_asking() {
    let w = world().await;
    let anon = w.server.client();
    received(ask_password(&anon, "alice.dev", "Alice Dev").await);
    received(ask_password(&anon, "bob.dev", "Bob Dev").await);
    let list = pending(&w).await;
    assert_eq!(list.total, 2);

    // Alice is given a role after asking: her request leaves the queue and cannot be approved.
    let alice = list
        .items
        .iter()
        .find(|i| i.user_id == w.alice_id)
        .unwrap()
        .clone();
    grant_role(&w.admin, &w.alice_id, ApiAdminRole::UserAdmin).await;
    assert_eq!(pending(&w).await.total, 1);
    refused(
        approve(&w, &alice).await,
        StatusCode::CONFLICT,
        "recovery_request_closed",
    );
}

#[tokio::test]
async fn test_rcv_005_the_fallback_has_its_own_limits_and_counts_unknown_ids_too() {
    let w = world().await;
    let anon = w.server.client();
    let limiter = &w.server.state().entry_limiter;
    for entry in [Entry::PasswordRecoveryAdmin, Entry::LoginIdRecoveryAdmin] {
        for scope in [Scope::Ip, Scope::LoginId, Scope::All] {
            limiter.set_rule(entry, scope, None);
        }
    }
    limiter.set_rule(
        Entry::PasswordRecoveryAdmin,
        Scope::Ip,
        Some(Rule {
            max: 2,
            window_secs: 3600,
        }),
    );
    limiter.set_enabled(true);
    let from = |ip: &'static str, login_id: &'static str| {
        let anon = &anon;
        async move {
            anon.post_json_with_headers(
                PASSWORD_ASK,
                &json!({ "loginId": login_id, "name": "X" }),
                &[("x-forwarded-for", ip)],
            )
            .await
        }
    };
    received(from("10.0.0.1", "nobody.here").await);
    received(from("10.0.0.1", "alice.dev").await);
    // The third is refused alike for an unknown ID and a real one; another address is not.
    let a = refused(
        from("10.0.0.1", "nobody.here").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    let b = refused(
        from("10.0.0.1", "alice.dev").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert_eq!(a.message, b.message);
    received(from("10.0.0.2", "nobody.here").await);
}
