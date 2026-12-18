//! Fixes for the two server defects the linked-client simulator pinned as K1 and K2
//! (`docs/client-integration-auth.md` §10 items 1 and 2).

use http::StatusCode;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{setup_admin_and_users, ActiveUser};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use tokio::task::JoinSet;

const ALICE_PASSWORD: &str = "AliceSkillPass!26";
const WRONG: &str = "Wrong-Current-Pass-1";
const NEW_PASSWORD: &str = "Fresh-Harbor-Lantern-9";

#[track_caller]
fn code(resp: &TestResponse) -> String {
    resp.json::<ErrorBody>().code
}

async fn login(server: &TestServer, login_id: &str, password: &str) -> TestResponse {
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

async fn change(client: &TestClient, current: &str, new: &str) -> TestResponse {
    client
        .post_json(
            "/v1/synapse-lab/auth/password",
            &PasswordChangeRequest {
                current_password: current.into(),
                new_password: new.into(),
            },
        )
        .await
}

async fn lock_state(server: &TestServer, login_id: &str) -> (i64, Option<String>) {
    sqlx::query_as("SELECT failed_count, locked_until FROM users WHERE login_id = ?")
        .bind(login_id)
        .fetch_one(&server.db)
        .await
        .unwrap()
}

/// TEST-AUTH-014: concurrent refreshes with one refresh token never hand out tokens the server did
/// not keep. Every `200` carries the one stored successor pair, which works; a request that lost
/// the race and cannot be answered from the grace copy gets `401`, and the family stays valid.
#[tokio::test]
async fn test_auth_014_concurrent_refresh_returns_only_stored_tokens() {
    let server = TestServer::spawn().await;
    let (_admin, alice, _bob) = setup_admin_and_users(&server).await;
    let ActiveUser { session, .. } = alice;
    let mut refresh_token = session.refresh_token;

    let mut answered = 0;
    for _round in 0..5 {
        let mut set = JoinSet::new();
        for _ in 0..8 {
            let client = server.client();
            let token = refresh_token.clone();
            set.spawn(async move {
                client
                    .post_json(
                        "/v1/synapse-lab/auth/refresh",
                        &RefreshRequest {
                            refresh_token: token,
                            device_id: None,
                        },
                    )
                    .await
            });
        }
        let mut pairs = Vec::new();
        while let Some(done) = set.join_next().await {
            let resp = done.unwrap();
            match resp.status {
                StatusCode::OK => pairs.push(resp.json::<RefreshResponse>().session),
                StatusCode::UNAUTHORIZED => assert_eq!(code(&resp), "session_revoked"),
                other => panic!("unexpected refresh status {other}"),
            }
        }
        assert!(!pairs.is_empty(), "at least one refresh succeeds");
        // Everyone who got 200 holds the same, stored pair.
        for pair in &pairs {
            assert_eq!(pair.access_token, pairs[0].access_token);
            assert_eq!(pair.refresh_token, pairs[0].refresh_token);
        }
        let me = server
            .client()
            .with_bearer(pairs[0].access_token.clone())
            .get("/v1/synapse-lab/me")
            .await;
        assert_eq!(me.status, StatusCode::OK, "the returned access token works");
        answered += pairs.len();
        refresh_token = pairs[0].refresh_token.clone();
    }
    assert!(answered >= 5);

    // The race revoked nothing: the latest refresh token still rotates.
    let next = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/refresh",
            &RefreshRequest {
                refresh_token,
                device_id: None,
            },
        )
        .await;
    assert_eq!(next.status, StatusCode::OK);
}

/// TEST-AUTH-015: wrong current passwords on a password change count toward the same lock as
/// login, through a live session and through a one-time change token; the lock answers `429`
/// even to the right password, also on login, leaves the session itself alone, lifts after 15
/// minutes, and a successful change clears the count. Parallel wrong guesses are all counted.
#[tokio::test]
async fn test_auth_015_password_change_counts_toward_the_login_lock() {
    let server = TestServer::spawn().await;
    let (admin, alice, _bob) = setup_admin_and_users(&server).await;
    let alice_client = server.client().with_bearer(alice.session.access_token);

    // A success resets the count.
    for _ in 0..2 {
        let r = change(&alice_client, WRONG, NEW_PASSWORD).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
        assert_eq!(code(&r), "invalid_credentials");
    }
    assert_eq!(lock_state(&server, "alice.dev").await, (2, None));
    let ok = change(&alice_client, ALICE_PASSWORD, NEW_PASSWORD).await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(lock_state(&server, "alice.dev").await, (0, None));
    let alice_client = server
        .client()
        .with_bearer(ok.json::<AuthLoginResponse>().session.access_token);

    // Five wrong answers lock the account; the sixth try is refused even with the right password.
    for attempt in 1..=5 {
        let r = change(&alice_client, WRONG, "Another-Fresh-Pass-7").await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "attempt {attempt}");
    }
    let locked = change(&alice_client, NEW_PASSWORD, "Another-Fresh-Pass-7").await;
    assert_eq!(locked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code(&locked), "too_many_attempts");
    assert!(locked.headers.get("retry-after").is_some());
    let login_locked = login(&server, "alice.dev", NEW_PASSWORD).await;
    assert_eq!(login_locked.status, StatusCode::TOO_MANY_REQUESTS);
    // The lock stops password guessing, not the session.
    assert_eq!(
        alice_client.get("/v1/synapse-lab/me").await.status,
        StatusCode::OK
    );

    // After 15 minutes the right password works again (the old session has expired by then).
    server.clock.advance(15 * 60 + 1);
    let relogin = login(&server, "alice.dev", NEW_PASSWORD).await;
    assert_eq!(relogin.status, StatusCode::OK);
    let alice_client = server
        .client()
        .with_bearer(relogin.json::<AuthLoginResponse>().session.access_token);
    assert_eq!(
        change(&alice_client, NEW_PASSWORD, "Another-Fresh-Pass-7")
            .await
            .status,
        StatusCode::OK
    );

    // The one-time change token after a password reset is held to the same count.
    let bob_row: AdminUserListResponse = admin.get("/admin/api/users?q=bob.dev").await.json();
    let bob_id = &bob_row.items[0].id;
    let reset = admin
        .post_json(
            &format!("/admin/api/users/{bob_id}/password-reset"),
            &serde_json::json!({}),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    let temp = reset
        .json::<AdminPasswordResetResponse>()
        .temporary_password;
    let required = login(&server, "bob.dev", &temp).await;
    assert_eq!(code(&required), "password_change_required");
    let change_token = required.json::<ErrorBody>().details.unwrap()["changeToken"]
        .as_str()
        .unwrap()
        .to_owned();
    let with_token = server.client().with_bearer(change_token);
    for _ in 0..5 {
        assert_eq!(
            change(&with_token, WRONG, NEW_PASSWORD).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let r = change(&with_token, &temp, NEW_PASSWORD).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);

    // Parallel wrong guesses are all counted, so they cannot slip past the lock.
    server.clock.advance(15 * 60 + 1);
    sqlx::query(
        "UPDATE users SET failed_count = 0, locked_until = NULL WHERE login_id = 'bob.dev'",
    )
    .execute(&server.db)
    .await
    .unwrap();
    let mut set = JoinSet::new();
    for _ in 0..8 {
        let s = server.client();
        set.spawn(async move {
            s.post_json(
                "/v1/synapse-lab/auth/login",
                &LoginRequest {
                    login_id: "bob.dev".into(),
                    password: WRONG.into(),
                    device_id: None,
                },
            )
            .await
            .status
        });
    }
    while let Some(status) = set.join_next().await {
        let status = status.unwrap();
        assert!(status == StatusCode::UNAUTHORIZED || status == StatusCode::TOO_MANY_REQUESTS);
    }
    let (count, until) = lock_state(&server, "bob.dev").await;
    assert!(count >= 5, "every parallel failure counted, got {count}");
    assert!(until.is_some());
}
