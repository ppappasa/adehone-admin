//! Device identity without a client-held key (ADR-0012, `docs/user-approval.md` §6 "기기 등록 규칙").

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::skill_fixtures::setup_admin_and_users;
use adehone_contract_tests::TestServer;
use http::StatusCode;
use serde_json::json;

async fn login(
    server: &TestServer,
    body: serde_json::Value,
) -> adehone_contract_tests::TestResponse {
    server
        .client()
        .post_json("/v1/adehone/auth/login", &body)
        .await
}

fn alice_login(device: serde_json::Value) -> serde_json::Value {
    json!({ "loginId": "alice.dev", "password": "AliceSkillPass!26", "device": device })
}

/// TEST-AUTH-009: a device is the user's name + os pair.
#[tokio::test]
async fn test_auth_009_device_identity_is_user_name_os() {
    let server = TestServer::spawn().await;
    let (admin, alice, _bob) = setup_admin_and_users(&server).await;

    let desktop = json!({ "name": "Alice Desktop", "os": "macOS 15", "appVersion": "1.1.0" });
    let first: AuthLoginResponse = login(&server, alice_login(desktop.clone())).await.json();

    // Same name and os reuses the device.
    let mut newer = desktop.clone();
    newer["appVersion"] = json!("1.2.0");
    let again: AuthLoginResponse = login(&server, alice_login(newer)).await.json();
    assert_eq!(again.device_id, first.device_id);
    assert_ne!(again.device_id, alice.device_id);

    // Another name or os is another device.
    let laptop = json!({ "name": "Alice Laptop", "os": "macOS 15", "appVersion": "1.2.0" });
    let other: AuthLoginResponse = login(&server, alice_login(laptop)).await.json();
    assert_ne!(other.device_id, first.device_id);
    let windows = json!({ "name": "Alice Desktop", "os": "Windows 11", "appVersion": "1.2.0" });
    let other_os: AuthLoginResponse = login(&server, alice_login(windows)).await.json();
    assert_ne!(other_os.device_id, first.device_id);

    // A revoked device is never reused.
    let revoke = admin
        .delete(&format!(
            "/admin/api/users/{}/devices/{}",
            alice.user.id, first.device_id
        ))
        .await;
    assert_eq!(revoke.status, StatusCode::NO_CONTENT);
    let fresh: AuthLoginResponse = login(&server, alice_login(desktop)).await.json();
    assert_ne!(fresh.device_id, first.device_id);

    // Blank or oversized names are rejected before any device is written.
    for device in [
        json!({ "name": "   ", "os": "macOS 15", "appVersion": "1" }),
        json!({ "name": "PC", "os": "", "appVersion": "1" }),
        json!({ "name": "x".repeat(101), "os": "macOS 15", "appVersion": "1" }),
    ] {
        let res = login(&server, alice_login(device)).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST);
        assert_eq!(res.json::<ErrorBody>().code, "validation_error");
    }
}
