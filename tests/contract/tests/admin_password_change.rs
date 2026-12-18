//! The console account changes its own password (issue #45).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_domain::format_unix_utc;

const PASSWORD_PATH: &str = "/admin/api/auth/password";
const PASSWORD: &str = "CorpRootKey!2026";
const NEW_PASSWORD: &str = "Fresh-Harbor-Lantern-9";
const START: i64 = 1_796_000_000;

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

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestResponse {
    server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: password.into(),
            },
        )
        .await
}

async fn console(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = console_login(server, login_id, password).await;
    assert_eq!(resp.status, StatusCode::OK, "console login must succeed");
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn app_login(server: &TestServer, login_id: &str, password: &str) -> TestResponse {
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
        .await
}

async fn app(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = app_login(server, login_id, password).await;
    assert_eq!(resp.status, StatusCode::OK, "app login must succeed");
    let login: AuthLoginResponse = resp.json();
    server.client().with_bearer(login.session.access_token)
}

async fn change(client: &TestClient, current: &str, new: &str) -> TestResponse {
    client
        .post_json(
            PASSWORD_PATH,
            &AdminPasswordChangeRequest {
                current_password: current.into(),
                new_password: new.into(),
            },
        )
        .await
}

async fn changed_at(client: &TestClient) -> Option<String> {
    let resp = client.get(PASSWORD_PATH).await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json::<AdminPasswordStatusResponse>().changed_at
}

#[track_caller]
fn assert_error(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(resp.status, status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

async fn account(server: &TestServer, login_id: &str) -> (i64, i64, Option<String>) {
    sqlx::query_as(
        "SELECT version, failed_count, password_changed_at FROM users WHERE login_id = ?",
    )
    .bind(login_id)
    .fetch_one(&server.db)
    .await
    .unwrap()
}

async fn audits(server: &TestServer, login_id: &str) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT a.action, a.target_type, a.metadata_json FROM audit_logs a \
         JOIN users u ON u.id = a.actor_id \
         WHERE u.login_id = ? AND a.action = 'admin.password_change' ORDER BY a.created_at, a.id",
    )
    .bind(login_id)
    .fetch_all(&server.db)
    .await
    .unwrap()
}

/// TEST-AUTH-019: the signed-in account changes its own password from the console. The current
/// password and the policy are checked, nothing changes on a refusal, and a change is audited with
/// the time kept for the console to show.
#[tokio::test]
async fn test_auth_019_console_account_changes_its_own_password() {
    let server = installation().await;
    let admin = console(&server, "sysadmin", PASSWORD).await;
    let (version, _, _) = account(&server, "sysadmin").await;
    assert_eq!(changed_at(&admin).await, None);

    // A state change: the CSRF token is required.
    let cookie = console_login(&server, "sysadmin", PASSWORD)
        .await
        .extract_cookie_pair()
        .unwrap();
    let no_csrf = server.client().with_admin_session(cookie, None);
    assert_error(
        &change(&no_csrf, PASSWORD, NEW_PASSWORD).await,
        StatusCode::FORBIDDEN,
        "csrf_invalid",
    );
    // Without a console session, and with an app token in place of one.
    assert_error(
        &change(&server.client(), PASSWORD, NEW_PASSWORD).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    let app_client = app(&server, "sysadmin", PASSWORD).await;
    assert_eq!(
        change(&app_client, PASSWORD, NEW_PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );

    // A wrong current password; it does not count toward the app's login lock. Four stay below
    // the console's own limit of five in a row (TEST-AUTH-029).
    for _ in 0..4 {
        assert_error(
            &change(&admin, "Wrong-Current-Pass-1", NEW_PASSWORD).await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        );
    }
    // The same password, then each policy rule.
    for new in [PASSWORD, "short-1", "my-sysadmin-key-77", "password1234"] {
        assert_error(
            &change(&admin, PASSWORD, new).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    assert!(change(&admin, PASSWORD, &"x".repeat(129))
        .await
        .status
        .is_client_error());
    assert!(admin
        .post_json(PASSWORD_PATH, &json!({ "currentPassword": PASSWORD }))
        .await
        .status
        .is_client_error());
    // Nothing changed, nothing counted, nothing audited, and the session is still there.
    assert_eq!(account(&server, "sysadmin").await, (version, 0, None));
    assert!(audits(&server, "sysadmin").await.is_empty());
    assert_eq!(changed_at(&admin).await, None);

    server.clock.advance(90);
    let resp = change(&admin, PASSWORD, NEW_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::OK);
    let expected = format_unix_utc(START + 90);
    assert_eq!(
        resp.json::<AdminPasswordStatusResponse>().changed_at,
        Some(expected.clone())
    );
    assert_eq!(changed_at(&admin).await, Some(expected.clone()));
    assert_eq!(
        account(&server, "sysadmin").await,
        (version + 1, 0, Some(expected))
    );
    let rows = audits(&server, "sysadmin").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "user");
    let metadata: Value = serde_json::from_str(rows[0].2.as_deref().unwrap()).unwrap();
    assert_eq!(
        metadata,
        json!({ "endedConsoleSessions": 1, "endedAppSessions": 1 })
    );
    // Neither password appears in the audit log.
    let all: Vec<(Option<String>,)> = sqlx::query_as("SELECT metadata_json FROM audit_logs")
        .fetch_all(&server.db)
        .await
        .unwrap();
    for metadata in all.into_iter().filter_map(|(m,)| m) {
        assert!(!metadata.contains(NEW_PASSWORD) && !metadata.contains(PASSWORD));
    }

    // The account's one password: the old one no longer works anywhere, the new one does.
    assert_error(
        &console_login(&server, "sysadmin", PASSWORD).await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    assert_eq!(
        app_login(&server, "sysadmin", PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    console(&server, "sysadmin", NEW_PASSWORD).await;
    app(&server, "sysadmin", NEW_PASSWORD).await;
}

/// TEST-AUTH-020: a change keeps the console session that made it and ends the account's other
/// console sessions and all its app sessions; other accounts keep theirs. A change made in the app
/// shows in the console too.
#[tokio::test]
async fn test_auth_020_console_password_change_ends_the_accounts_other_sessions() {
    let server = installation().await;
    let here = console(&server, "sysadmin", PASSWORD).await;
    let elsewhere = console(&server, "sysadmin", PASSWORD).await;
    let app_one = app(&server, "sysadmin", PASSWORD).await;
    let app_two = app(&server, "sysadmin", PASSWORD).await;
    let other_console = console(&server, "auditor", PASSWORD).await;
    let other_app = app(&server, "auditor", PASSWORD).await;

    assert_eq!(
        change(&here, PASSWORD, NEW_PASSWORD).await.status,
        StatusCode::OK
    );

    // This session keeps working, state changes included.
    assert_eq!(
        here.get("/admin/api/auth/session").await.status,
        StatusCode::OK
    );
    assert_eq!(
        here.put_json(
            "/admin/api/auth/idle-timeout",
            &json!({ "idleMinutes": 60 })
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_error(
        &elsewhere.get("/admin/api/auth/session").await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    for client in [&app_one, &app_two] {
        assert_eq!(
            client.get("/v1/synapse-lab/me").await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let reasons: Vec<(String,)> = sqlx::query_as(
        "SELECT s.revoke_reason FROM app_sessions s JOIN users u ON u.id = s.user_id \
         WHERE u.login_id = 'sysadmin'",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(
        reasons,
        vec![
            ("password_changed".to_owned(),),
            ("password_changed".to_owned(),)
        ]
    );
    assert_eq!(
        other_console.get("/admin/api/auth/session").await.status,
        StatusCode::OK
    );
    assert_eq!(
        other_app.get("/v1/synapse-lab/me").await.status,
        StatusCode::OK
    );

    // The auditor changes its password in the app; its console shows that time.
    server.clock.advance(300);
    let resp = other_app
        .post_json(
            "/v1/synapse-lab/auth/password",
            &PasswordChangeRequest {
                current_password: PASSWORD.into(),
                new_password: NEW_PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        changed_at(&other_console).await,
        Some(format_unix_utc(START + 300))
    );

    // A password reset by an administrator is not the account holder's change.
    let (auditor_id,): (String,) =
        sqlx::query_as("SELECT id FROM users WHERE login_id = 'auditor'")
            .fetch_one(&server.db)
            .await
            .unwrap();
    server.clock.advance(60);
    // Resetting an account that holds an admin role needs a recent re-authentication.
    assert_eq!(
        here.post_json(
            "/admin/api/auth/reauth",
            &json!({ "password": NEW_PASSWORD })
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    let reset = here
        .post_json(
            &format!("/admin/api/users/{auditor_id}/password-reset"),
            &json!({}),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json::<Value>());
    assert_eq!(
        account(&server, "auditor").await.2,
        Some(format_unix_utc(START + 300))
    );
}

/// TEST-AUTH-030: after the console password change an app session cannot come back by refreshing
/// (`401 session_revoked`, the linked client goes to its sign-in screen), and signing in again
/// with the new password issues a new, working token pair. A session of another account refreshes
/// as before.
#[tokio::test]
async fn test_auth_030_console_password_change_makes_the_app_sign_in_again() {
    let server = installation().await;
    let here = console(&server, "sysadmin", PASSWORD).await;
    let login: AuthLoginResponse = app_login(&server, "sysadmin", PASSWORD).await.json();
    let old = login.session;
    let other: AuthLoginResponse = app_login(&server, "auditor", PASSWORD).await.json();

    assert_eq!(
        change(&here, PASSWORD, NEW_PASSWORD).await.status,
        StatusCode::OK
    );

    // The old access token and the refresh token are both refused, and nothing is issued.
    let stale = server.client().with_bearer(old.access_token.clone());
    assert_error(
        &stale.get("/v1/synapse-lab/me").await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );
    let refreshed = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/refresh",
            &RefreshRequest {
                refresh_token: old.refresh_token.clone(),
                device_id: None,
            },
        )
        .await;
    assert_error(&refreshed, StatusCode::UNAUTHORIZED, "session_revoked");
    assert!(
        !String::from_utf8_lossy(&refreshed.body).contains("accessToken"),
        "a refused refresh issues no token"
    );

    // The old password no longer signs in; the new one issues a new, different, working pair.
    assert_eq!(
        app_login(&server, "sysadmin", PASSWORD).await.status,
        StatusCode::UNAUTHORIZED
    );
    let again: AuthLoginResponse = app_login(&server, "sysadmin", NEW_PASSWORD).await.json();
    assert_ne!(again.session.access_token, old.access_token);
    assert_ne!(again.session.refresh_token, old.refresh_token);
    let fresh = server.client().with_bearer(again.session.access_token);
    assert_eq!(fresh.get("/v1/synapse-lab/me").await.status, StatusCode::OK);
    // The old pair stays dead after the new sign-in.
    assert_error(
        &stale.get("/v1/synapse-lab/me").await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );

    // Another account's session refreshes as before.
    let theirs = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/refresh",
            &RefreshRequest {
                refresh_token: other.session.refresh_token,
                device_id: None,
            },
        )
        .await;
    assert_eq!(theirs.status, StatusCode::OK);
}
