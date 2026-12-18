//! The login and session-status responses carry only what the client needs (ADR-0013,
//! ADR-0049, `docs/user-approval.md` §6).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_contract_tests::skill_fixtures::setup_admin_and_users;
use synapse_lab_contract_tests::TestServer;

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

#[tokio::test]
async fn test_auth_009_login_and_status_responses_are_minimal() {
    let server = TestServer::spawn().await;
    let (_admin, alice, _bob) = setup_admin_and_users(&server).await;

    // Unknown request fields such as an old `device` object are ignored.
    let login = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &json!({"loginId": "alice.dev", "password": "AliceSkillPass!26",
                    "device": {"name": "PC", "os": "OS", "appVersion": "1"}}),
        )
        .await;
    assert_eq!(login.status, StatusCode::OK);
    let body: Value = login.json();
    assert_eq!(keys(&body), ["session"]);

    let status = server
        .client()
        .with_bearer(alice.session.access_token.clone())
        .post_json("/v1/synapse-lab/session/status", &json!({}))
        .await;
    assert_eq!(status.status, StatusCode::OK);
    let body: Value = status.json();
    assert_eq!(
        keys(&body),
        [
            "nextCheckSeconds",
            "pendingTwoFactor",
            "status",
            "unreadNotifications"
        ]
    );
    // The count of waiting second-factor challenges is the only addition (ADR-0049).
    assert_eq!(body["pendingTwoFactor"], 0);
    assert_eq!(body["status"], "ACTIVE");
    assert_eq!(body["unreadNotifications"], 0);

    let me = server
        .client()
        .with_bearer(alice.session.access_token.clone())
        .get("/v1/synapse-lab/me")
        .await;
    let me: Value = me.json();
    assert_eq!(me["skillAccess"], true);
}
