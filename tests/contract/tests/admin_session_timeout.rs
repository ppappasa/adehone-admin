//! Console idle timeout chosen by each account (issue #41, ADR-0023).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const SESSION: &str = "/admin/api/auth/session";
const EXTEND: &str = "/admin/api/auth/session/extend";
const IDLE_TIMEOUT: &str = "/admin/api/auth/idle-timeout";
const PASSWORD: &str = "CorpRootKey!2026";

/// A system administrator `sysadmin` and an auditor `auditor`.
async fn installation() -> TestServer {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    server
        .bootstrap_admin("auditor", "Auditor", PASSWORD, "Security")
        .await;
    sqlx::query(
        "UPDATE admin_roles SET role = 'AUDITOR' WHERE user_id = (SELECT id FROM users WHERE login_id = 'auditor')",
    )
    .execute(&server.db)
    .await
    .unwrap();
    server
}

async fn login_response(server: &TestServer, login_id: &str) -> TestResponse {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "admin login must succeed");
    resp
}

async fn login(server: &TestServer, login_id: &str) -> TestClient {
    let resp = login_response(server, login_id).await;
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn set_idle(client: &TestClient, minutes: u32) -> AdminSessionResponse {
    let resp = client
        .put_json(IDLE_TIMEOUT, &json!({ "idleMinutes": minutes }))
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

async fn session(client: &TestClient) -> AdminSessionResponse {
    let resp = client.get(SESSION).await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

fn left(idle_minutes: u32, remaining_seconds: i64) -> AdminSessionResponse {
    AdminSessionResponse {
        idle_minutes,
        remaining_seconds,
    }
}

fn assert_error(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(resp.status, status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

async fn alive(client: &TestClient) -> bool {
    let status = client.get(SESSION).await.status;
    assert!(
        matches!(status, StatusCode::OK | StatusCode::UNAUTHORIZED),
        "{status}"
    );
    status == StatusCode::OK
}

async fn account(server: &TestServer, login_id: &str) -> (i64, i64) {
    sqlx::query_as("SELECT console_idle_minutes, version FROM users WHERE login_id = ?")
        .bind(login_id)
        .fetch_one(&server.db)
        .await
        .unwrap()
}

/// TEST-AUTH-016: every console account chooses its own idle timeout from the presets, defaulting
/// to 30 minutes, with an audit record; it is not a server setting and leaves the account's
/// `version` alone.
#[tokio::test]
async fn test_auth_016_each_account_chooses_its_idle_timeout() {
    let server = installation().await;
    let admin = login(&server, "sysadmin").await;
    let auditor = login(&server, "auditor").await;
    assert_eq!(session(&admin).await, left(30, 30 * 60));
    assert_eq!(session(&auditor).await, left(30, 30 * 60));

    // Not a server setting.
    let settings: Value = admin.get("/admin/api/settings").await.json();
    assert!(settings.get("sessionIdleMinutes").is_none(), "{settings}");

    // Only the presets; "no limit" does not exist.
    for minutes in [
        json!(0),
        json!(45),
        json!(720),
        json!(1440),
        json!(-1),
        json!(null),
    ] {
        let resp = admin
            .put_json(IDLE_TIMEOUT, &json!({ "idleMinutes": minutes }))
            .await;
        assert!(resp.status.is_client_error(), "{minutes}: {}", resp.status);
    }
    assert_error(
        &admin
            .put_json(IDLE_TIMEOUT, &json!({ "idleMinutes": 45 }))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert!(admin
        .put_json(IDLE_TIMEOUT, &json!({}))
        .await
        .status
        .is_client_error());
    // A state change: the CSRF token is required.
    let cookie_only = server.client().with_admin_session(
        login_response(&server, "sysadmin")
            .await
            .extract_cookie_pair()
            .unwrap(),
        None,
    );
    assert_error(
        &cookie_only
            .put_json(IDLE_TIMEOUT, &json!({ "idleMinutes": 15 }))
            .await,
        StatusCode::FORBIDDEN,
        "csrf_invalid",
    );
    let (_, version) = account(&server, "sysadmin").await;
    assert_eq!(account(&server, "sysadmin").await, (30, version));

    for minutes in [15, 60, 180, 30] {
        assert_eq!(
            set_idle(&admin, minutes).await,
            left(minutes, i64::from(minutes) * 60)
        );
    }
    assert_eq!(set_idle(&admin, 360).await, left(360, 360 * 60));
    assert_eq!(account(&server, "sysadmin").await, (360, version));
    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'admin.idle_timeout.update' ORDER BY rowid DESC LIMIT 1",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata, json!({ "from": 30, "to": 360 }));
    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs WHERE action = 'admin.idle_timeout.update' AND result = 'SUCCESS'",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!(count, 5);

    // The other account keeps its own, and chooses for itself without any admin role to spare.
    assert_eq!(session(&auditor).await.idle_minutes, 30);
    assert_eq!(set_idle(&auditor, 15).await, left(15, 15 * 60));
    assert_eq!(account(&server, "sysadmin").await.0, 360);

    // A new session lasts the account's idle time, and use keeps sliding it.
    let fresh = login(&server, "sysadmin").await;
    assert_eq!(session(&fresh).await, left(360, 360 * 60));
    server.clock.advance(6 * 3600 - 1);
    assert_eq!(fresh.get("/admin/api/users").await.status, StatusCode::OK);
    server.clock.advance(6 * 3600 - 1);
    assert!(alive(&fresh).await);
    server.clock.advance(2);
    assert!(!alive(&fresh).await);
}

/// TEST-AUTH-017: a change reaches the account's own open sessions only: a shorter timeout at
/// once, a longer one at their next use.
#[tokio::test]
async fn test_auth_017_idle_timeout_change_reaches_own_sessions_only() {
    let server = installation().await;
    let here = login(&server, "sysadmin").await;
    set_idle(&here, 360).await;
    let elsewhere = login(&server, "sysadmin").await;
    let auditor = login(&server, "auditor").await;

    // Shortening cuts the account's other session to the new limit, counted from the change.
    server.clock.advance(60);
    assert_eq!(set_idle(&here, 15).await, left(15, 15 * 60));
    assert_eq!(session(&elsewhere).await, left(15, 15 * 60));
    // Somebody else's session is untouched.
    assert_eq!(session(&auditor).await, left(30, 30 * 60 - 60));
    server.clock.advance(15 * 60 + 1);
    assert!(!alive(&elsewhere).await);
    assert!(!alive(&here).await);
    assert!(alive(&auditor).await);

    // Lengthening restarts the session that made the change, and the others at their next use.
    let here = login(&server, "sysadmin").await;
    let elsewhere = login(&server, "sysadmin").await;
    server.clock.advance(5 * 60);
    assert_eq!(set_idle(&here, 60).await, left(60, 60 * 60));
    assert_eq!(session(&elsewhere).await, left(60, 10 * 60));
    assert_eq!(
        elsewhere.get("/admin/api/users").await.status,
        StatusCode::OK
    );
    assert_eq!(session(&elsewhere).await, left(60, 60 * 60));
    server.clock.advance(60 * 60 - 1);
    assert!(alive(&elsewhere).await);
}

/// TEST-AUTH-018: the console's session check never extends the session, the extension restarts
/// the idle timeout and needs the CSRF token, and both answer `401` once the session ended.
#[tokio::test]
async fn test_auth_018_session_check_and_extension() {
    let server = installation().await;
    let admin = login(&server, "sysadmin").await;
    assert_eq!(session(&admin).await, left(30, 30 * 60));

    // Checking is not use.
    server.clock.advance(20 * 60);
    assert_eq!(session(&admin).await.remaining_seconds, 10 * 60);
    server.clock.advance(5 * 60);
    assert_eq!(session(&admin).await.remaining_seconds, 5 * 60);

    // Extending is, and it is a state change that needs the CSRF token.
    let resp = admin.post_json(EXTEND, &json!({})).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.json::<AdminSessionResponse>(), left(30, 30 * 60));
    let cookie_only = server.client().with_admin_session(
        login_response(&server, "sysadmin")
            .await
            .extract_cookie_pair()
            .unwrap(),
        None,
    );
    assert_error(
        &cookie_only.post_json(EXTEND, &json!({})).await,
        StatusCode::FORBIDDEN,
        "csrf_invalid",
    );

    server.clock.advance(30 * 60 - 1);
    assert_eq!(session(&admin).await.remaining_seconds, 1);
    server.clock.advance(1);
    assert_error(
        &admin.get(SESSION).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    assert_error(
        &admin.post_json(EXTEND, &json!({})).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    assert_error(
        &admin
            .put_json(IDLE_TIMEOUT, &json!({ "idleMinutes": 60 }))
            .await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    assert_error(
        &server.client().get(SESSION).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
}
