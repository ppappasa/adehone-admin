//! A registered device is a condition of signing in with the linked client, and a replaced
//! device is reset by an administrator's decision (issue #94, ADR-0050; `TEST-2FA-013`..`016`, `018`, `019`).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::{device_id, TestClient, TestResponse};

const LOGIN: &str = "/v1/synapse-lab/auth/login";
const REFRESH: &str = "/v1/synapse-lab/auth/refresh";
const AUTH_DEVICE: &str = "/v1/synapse-lab/auth/device";
const RESET_REQUEST: &str = "/v1/synapse-lab/auth/device/reset-request";
const RESET_REQUESTS: &str = "/admin/api/users/device-reset-requests";
const WITHDRAW: &str = "/v1/synapse-lab/two-factor/device/reset-request/withdraw";
const NOTIFICATIONS: &str = "/v1/synapse-lab/notifications";

async fn set_required(w: &World, required: bool, reason: Option<&str>) -> TestResponse {
    reauth(&w.admin).await;
    let version = get_settings(&w.admin).await.version;
    w.admin
        .put_json(
            SETTINGS,
            &json!({
                "version": version,
                "methods": [{ "method": "app", "enabled": true }],
                "deviceRequired": required,
                "reason": reason,
            }),
        )
        .await
}

async fn get_settings(admin: &TestClient) -> AdminTwoFactorSettingsDto {
    expect(admin.get(SETTINGS).await, StatusCode::OK).json()
}

async fn login(
    server: &synapse_lab_contract_tests::TestServer,
    login_id: &str,
    password: &str,
    seed: Option<u8>,
) -> TestResponse {
    server
        .client()
        .post_json(
            LOGIN,
            &json!({ "loginId": login_id, "password": password, "deviceId": seed.map(device_id) }),
        )
        .await
}

fn details(body: &ErrorBody) -> Value {
    body.details.clone().expect("details")
}

fn token_of(body: &ErrorBody) -> String {
    details(body)["registrationToken"]
        .as_str()
        .expect("registrationToken")
        .to_string()
}

async fn register_at_sign_in(
    server: &synapse_lab_contract_tests::TestServer,
    token: &str,
    seed: u8,
) -> TestResponse {
    server
        .client()
        .post_json(
            AUTH_DEVICE,
            &json!({ "registrationToken": token, "deviceId": device_id(seed), "deviceName": "ALICE-PC" }),
        )
        .await
}

/// Signs alice in as a new computer and registers it; returns her client.
async fn alice_registered(w: &World, seed: u8) -> TestClient {
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(seed)).await,
        StatusCode::FORBIDDEN,
        "device_registration_required",
    );
    let auth: AuthLoginResponse = expect(
        register_at_sign_in(&w.server, &token_of(&body), seed).await,
        StatusCode::CREATED,
    )
    .json();
    w.server.client().with_bearer(auth.session.access_token)
}

fn ask(token: &str, reason: &str) -> Value {
    json!({ "registrationToken": token, "reason": reason })
}

async fn audit_actions(server: &synapse_lab_contract_tests::TestServer) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE action LIKE 'two_factor.%' ORDER BY rowid",
    )
    .fetch_all(&server.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn test_2fa_013_sign_in_needs_the_registered_device() {
    let w = world().await;
    // The harness starts with the requirement off: no `deviceId`, a bad one, all fine.
    expect(
        login(&w.server, "alice.dev", ALICE_PASSWORD, None).await,
        StatusCode::OK,
    );
    expect(
        w.server
            .client()
            .post_json(
                LOGIN,
                &json!({ "loginId": "alice.dev", "password": ALICE_PASSWORD, "deviceId": "junk" }),
            )
            .await,
        StatusCode::OK,
    );
    let state: TwoFactorDeviceStateResponse =
        expect(w.alice.get(DEVICE).await, StatusCode::OK).json();
    assert!(!state.required);

    // Switching it on needs no reason; the screen counts both kinds of account.
    let before = get_settings(&w.admin).await;
    assert!(!before.device.required);
    assert_eq!(before.device.registered_accounts, 0);
    assert_eq!(before.device.unregistered_accounts, 3);
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let state: TwoFactorDeviceStateResponse =
        expect(w.alice.get(DEVICE).await, StatusCode::OK).json();
    assert!(state.required);

    // 400 for a missing or malformed ID, but only after the password was right.
    for bad in [None, Some("short".to_string())] {
        let resp = w
            .server
            .client()
            .post_json(
                LOGIN,
                &json!({ "loginId": "alice.dev", "password": ALICE_PASSWORD, "deviceId": bad }),
            )
            .await;
        let body = refused(resp, StatusCode::BAD_REQUEST, "validation_error");
        assert_eq!(details(&body)["field"], "deviceId");
    }
    // A wrong password shows nothing about devices, whatever ID comes with it.
    refused(
        login(&w.server, "alice.dev", "WrongPassword!1", Some(1)).await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );

    // No device yet: `device_registration_required` with a one-time token.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(1)).await,
        StatusCode::FORBIDDEN,
        "device_registration_required",
    );
    let token = token_of(&body);
    let stored: String =
        sqlx::query_scalar("SELECT token_hash FROM device_registration_tokens WHERE user_id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(stored.len(), 64);
    assert!(!stored.contains(&token));

    // Unknown token, and a malformed ID or name, are refused before anything is stored.
    refused(
        register_at_sign_in(&w.server, "not-a-token", 1).await,
        StatusCode::UNAUTHORIZED,
        "invalid_registration_token",
    );
    refused(
        w.server
            .client()
            .post_json(
                AUTH_DEVICE,
                &json!({ "registrationToken": token, "deviceId": "short", "deviceName": "PC" }),
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    // Registering signs in: 201 with a session. The same ID again repairs a lost answer: 200.
    let first = expect(
        register_at_sign_in(&w.server, &token, 1).await,
        StatusCode::CREATED,
    );
    let session: AuthLoginResponse = first.json();
    let again = expect(
        register_at_sign_in(&w.server, &token, 1).await,
        StatusCode::OK,
    );
    let session_again: AuthLoginResponse = again.json();
    assert_ne!(
        session.session.access_token,
        session_again.session.access_token
    );
    // Another ID cannot use the same token, nor a new one while this device is registered.
    refused(
        register_at_sign_in(&w.server, &token, 2).await,
        StatusCode::CONFLICT,
        "two_factor_device_exists",
    );
    // The registered ID signs in; another is `device_mismatch` with what the person needs.
    expect(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(1)).await,
        StatusCode::OK,
    );
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    let d = details(&body);
    assert_eq!(d["deviceName"], "ALICE-PC");
    assert!(d["registeredAt"].is_string() && d["resetRequest"].is_null());
    assert!(d["registrationToken"].is_string());

    // The token lives ten minutes.
    let late = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    w.server.clock.advance(10 * 60 + 1);
    refused(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&late), "I lost the PC"))
            .await,
        StatusCode::UNAUTHORIZED,
        "invalid_registration_token",
    );

    // Audit: registered via sign-in, once; the ID and the token are never in it.
    let actions = audit_actions(&w.server).await;
    assert_eq!(actions, ["two_factor.device_registered"]);
    let leaked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE ? OR metadata_json LIKE ?",
    )
    .bind(format!("%{}%", device_id(1)))
    .bind(format!("%{token}%"))
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn test_2fa_013_refresh_from_another_computer_is_refused_and_changes_nothing() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(1)).await,
        StatusCode::FORBIDDEN,
        "device_registration_required",
    );
    let auth: AuthLoginResponse = expect(
        register_at_sign_in(&w.server, &token_of(&body), 1).await,
        StatusCode::CREATED,
    )
    .json();
    let refresh = |seed: Option<u8>, token: String| {
        let client = w.server.client();
        async move {
            client
                .post_json(
                    REFRESH,
                    &json!({ "refreshToken": token, "deviceId": seed.map(device_id) }),
                )
                .await
        }
    };
    let rt = auth.session.refresh_token.clone();
    refused(
        refresh(None, rt.clone()).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    // Another computer: `device_mismatch`, no token handed out, nothing rotated or revoked.
    let body = refused(
        refresh(Some(2), rt.clone()).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    assert!(body.details.is_none());
    // The owner's own refresh with the same token still works, once, and rotates.
    let next: RefreshResponse = expect(refresh(Some(1), rt).await, StatusCode::OK).json();
    assert_ne!(next.session.refresh_token, auth.session.refresh_token);
    let revoked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_sessions WHERE user_id = ? AND revoked_at IS NOT NULL",
    )
    .bind(&w.alice_id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(revoked, 0);

    // An account whose device was removed meanwhile is told to sign in again.
    expect(
        w.server
            .client()
            .with_bearer(next.session.access_token.clone())
            .post_json(RELEASE, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::NO_CONTENT,
    );
    // Release ended the sessions, so the refresh token is refused as revoked.
    refused(
        refresh(Some(1), next.session.refresh_token).await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );
}

#[tokio::test]
async fn test_2fa_013_a_temporary_password_never_registers_a_device() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    reauth(&w.admin).await;
    let temp = expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/password-reset", w.bob_id),
                &json!({}),
            )
            .await,
        StatusCode::OK,
    )
    .json::<AdminPasswordResetResponse>()
    .temporary_password;

    // The password change comes first, before any device is asked for.
    let body = refused(
        login(&w.server, "bob.dev", &temp, Some(3)).await,
        StatusCode::FORBIDDEN,
        "password_change_required",
    );
    let change_token = details(&body)["changeToken"].as_str().unwrap().to_string();
    // Changing it with the one-time token issues no session while a device is required.
    let resp = w
        .server
        .client()
        .with_bearer(change_token)
        .post_json(
            "/v1/synapse-lab/auth/password",
            &json!({ "currentPassword": temp, "newPassword": "BobNewPassw0rd!2026" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT, "{:?}", resp.body);
    assert!(resp.body.is_empty());
    let devices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_devices")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(devices, 0);
    // Signing in with the new password now meets the registration dialog.
    refused(
        login(&w.server, "bob.dev", "BobNewPassw0rd!2026", Some(3)).await,
        StatusCode::FORBIDDEN,
        "device_registration_required",
    );
}

#[tokio::test]
async fn test_2fa_014_the_requirement_switch_is_guarded_and_audited() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let alice = alice_registered(&w, 1).await;
    let s = get_settings(&w.admin).await;
    assert!(s.device.required);
    assert_eq!(
        (s.device.registered_accounts, s.device.unregistered_accounts),
        (1, 2)
    );

    // Switching off needs a reason and a recent re-auth, and is for system administrators.
    refused(
        set_required(&w, false, None).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        set_required(&w, false, Some("   ")).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert!(get_settings(&w.admin).await.device.required);
    w.server.clock.advance(6 * 60);
    let version = get_settings(&w.admin).await.version;
    refused(
        w.admin
            .put_json(
                SETTINGS,
                &json!({ "version": version, "methods": [{ "method": "app", "enabled": true }],
                         "deviceRequired": false, "reason": "client not ready" }),
            )
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    expect(
        set_required(&w, false, Some("client not ready")).await,
        StatusCode::OK,
    );
    let s = get_settings(&w.admin).await;
    assert!(!s.device.required);
    // Off: sign-in ignores the ID, registered devices stay, and the person may register by choice.
    expect(
        login(&w.server, "bob.dev", BOB_PASSWORD, None).await,
        StatusCode::OK,
    );
    expect(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(9)).await,
        StatusCode::OK,
    );
    let state: TwoFactorDeviceStateResponse =
        expect(alice.get(DEVICE).await, StatusCode::OK).json();
    assert!(state.registered && !state.required);
    let bob = relogin(&w.server, "bob.dev", BOB_PASSWORD).await;
    expect(register(&bob, 5, BOB_PASSWORD).await, StatusCode::CREATED);

    // Switching on again needs no reason and keeps every device.
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let s = get_settings(&w.admin).await;
    assert!(s.device.required && s.device.registered_accounts == 2);

    // The audit says who and what, with the reason only for the switch-off.
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_logs WHERE action = 'settings.two_factor_update' ORDER BY rowid",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows[1].contains("client not ready") && rows[1].contains("\"deviceRequired\":false"));
    assert!(rows[2].contains("\"deviceRequired\":true"));

    // Another administrator role cannot read or change it.
    grant_role(&w.admin, &w.bob_id, ApiAdminRole::UserAdmin).await;
    let user_admin = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(
        user_admin.get(SETTINGS).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

#[tokio::test]
async fn test_2fa_015_a_reset_request_is_decided_by_an_administrator() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let alice_pc = alice_registered(&w, 1).await;

    // Another computer meets `device_mismatch` and asks for a reset with a reason.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    let token = token_of(&body);
    refused(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token, "  "))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    let accepted = expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token, "The laptop was stolen"))
            .await,
        StatusCode::ACCEPTED,
    );
    assert!(accepted
        .json::<DeviceResetRequestAccepted>()
        .requested_at
        .ends_with('Z'));
    // The token is spent; a second request needs a new sign-in and is `409` while one waits.
    refused(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token, "again"))
            .await,
        StatusCode::UNAUTHORIZED,
        "invalid_registration_token",
    );
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    assert_eq!(details(&body)["resetRequest"]["status"], "PENDING");
    refused(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "again"))
            .await,
        StatusCode::CONFLICT,
        "device_reset_request_pending",
    );

    // The console: summary, the account queue and the list show it.
    let summary: ApprovalSummaryResponse = expect(
        w.admin.get("/admin/api/approvals/summary").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(summary.pending_device_resets, Some(1));
    let queue: AdminUserQueueListResponse = expect(
        w.admin.get("/admin/api/approvals/user-queue").await,
        StatusCode::OK,
    )
    .json();
    let entry = queue
        .items
        .iter()
        .find(|e| e.kind == ApiUserQueueEntryKind::DeviceReset)
        .expect("device reset entry");
    let item = entry.device_reset_request.clone().unwrap();
    assert_eq!(item.login_id, "alice.dev");
    assert_eq!(item.device_name, "ALICE-PC");
    assert_eq!(item.reason, "The laptop was stolen");
    let list: AdminDeviceResetRequestListResponse =
        expect(w.admin.get(RESET_REQUESTS).await, StatusCode::OK).json();
    assert_eq!(list.total, 1);

    // Reject needs a reason; the person reads it at the next sign-in from another computer.
    let reject = format!("{RESET_REQUESTS}/{}/reject", item.id);
    let approve = format!("{RESET_REQUESTS}/{}/approve", item.id);
    refused(
        w.admin
            .post_json(&reject, &json!({ "version": item.version }))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                &reject,
                &json!({ "version": item.version + 7, "reason": "no" }),
            )
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    expect(
        w.admin
            .post_json(
                &reject,
                &json!({ "version": item.version, "reason": "Call the help desk first" }),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    refused(
        w.admin
            .post_json(
                &reject,
                &json!({ "version": item.version + 1, "reason": "x" }),
            )
            .await,
        StatusCode::CONFLICT,
        "device_reset_request_closed",
    );
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    let state = details(&body)["resetRequest"].clone();
    assert_eq!(state["status"], "REJECTED");
    assert_eq!(state["reason"], "Call the help desk first");
    // The registered computer is untouched.
    expect(
        alice_pc
            .post_json("/v1/synapse-lab/session/status", &json!({}))
            .await,
        StatusCode::OK,
    );

    // A second request, approved: re-auth needed, the device and every session go.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Still lost"))
            .await,
        StatusCode::ACCEPTED,
    );
    let list: AdminDeviceResetRequestListResponse =
        expect(w.admin.get(RESET_REQUESTS).await, StatusCode::OK).json();
    let item = list.items.into_iter().next().unwrap();
    let approve_second = format!("{RESET_REQUESTS}/{}/approve", item.id);
    w.server.clock.advance(6 * 60);
    refused(
        w.admin
            .post_json(&approve_second, &json!({ "version": item.version }))
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;
    expect(
        w.admin
            .post_json(
                &approve_second,
                &json!({ "version": item.version, "reason": "Checked by phone" }),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    refused(
        alice_pc
            .post_json("/v1/synapse-lab/session/status", &json!({}))
            .await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );
    let devices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_devices")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(devices, 0);
    // The new computer registers at its next sign-in.
    let new_pc = alice_registered(&w, 2).await;
    expect(
        new_pc
            .post_json("/v1/synapse-lab/session/status", &json!({}))
            .await,
        StatusCode::OK,
    );
    let _ = approve;

    // The user's flow lists both requests and both decisions; the decisions are in the history
    // list too, and the requests only in the flow.
    let flow: ApprovalHistoryDetailResponse = expect(
        w.admin
            .get(&format!("/admin/api/approvals/history/user/{}", w.alice_id))
            .await,
        StatusCode::OK,
    )
    .json();
    let steps: Vec<ApiApprovalAction> = flow
        .entries
        .iter()
        .map(|e| e.action)
        .filter(|a| {
            matches!(
                a,
                ApiApprovalAction::DeviceResetRequested
                    | ApiApprovalAction::DeviceResetApproved
                    | ApiApprovalAction::DeviceResetRejected
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            ApiApprovalAction::DeviceResetRequested,
            ApiApprovalAction::DeviceResetRejected,
            ApiApprovalAction::DeviceResetRequested,
            ApiApprovalAction::DeviceResetApproved
        ]
    );
    let history: ApprovalHistoryListResponse = expect(
        w.admin
            .get("/admin/api/approvals/history?targetType=user")
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(history
        .items
        .iter()
        .any(|i| i.action == ApiApprovalAction::DeviceResetApproved));
    assert!(history
        .items
        .iter()
        .all(|i| i.action != ApiApprovalAction::DeviceResetRequested));

    // Audit: request, rejection, request, approval (`via: request`), registration; no values.
    let actions = audit_actions(&w.server).await;
    assert_eq!(
        actions,
        [
            "two_factor.device_registered",
            "two_factor.device_reset_requested",
            "two_factor.device_reset_rejected",
            "two_factor.device_reset_requested",
            "two_factor.device_reset",
            "two_factor.device_registered"
        ]
    );
    let via: String = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_logs WHERE action = 'two_factor.device_reset'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert!(via.contains("\"via\":\"request\"") && via.contains("Checked by phone"));
}

#[tokio::test]
async fn test_2fa_015_release_and_direct_reset_withdraw_a_waiting_request() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let alice_pc = alice_registered(&w, 1).await;
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Lost"))
            .await,
        StatusCode::ACCEPTED,
    );
    // The old PC still works and releases: the request is withdrawn, the sessions end.
    expect(
        alice_pc
            .post_json(RELEASE, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::NO_CONTENT,
    );
    let list: AdminDeviceResetRequestListResponse =
        expect(w.admin.get(RESET_REQUESTS).await, StatusCode::OK).json();
    assert_eq!(list.total, 0);
    let status: String =
        sqlx::query_scalar("SELECT status FROM device_reset_requests WHERE user_id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(status, "WITHDRAWN");
    // No device to reset any more.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_registration_required",
    );
    refused(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "x"))
            .await,
        StatusCode::CONFLICT,
        "two_factor_device_required",
    );
}

#[tokio::test]
async fn test_2fa_015_the_flow_shows_registration_release_and_direct_reset() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    // Registered at sign-in, released from the client, registered again, then removed directly.
    let alice_pc = alice_registered(&w, 1).await;
    // Someone asks for a reset from another computer and the registered PC withdraws it.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Not me"))
            .await,
        StatusCode::ACCEPTED,
    );
    expect(
        alice_pc
            .post_json(WITHDRAW, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::NO_CONTENT,
    );
    expect(
        alice_pc
            .post_json(RELEASE, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::NO_CONTENT,
    );
    alice_registered(&w, 1).await;
    expect(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/two-factor/reset", w.alice_id),
                &AdminTwoFactorResetRequest {
                    reason: "PC lost".into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let flow: ApprovalHistoryDetailResponse = expect(
        w.admin
            .get(&format!("/admin/api/approvals/history/user/{}", w.alice_id))
            .await,
        StatusCode::OK,
    )
    .json();
    let steps: Vec<&ApprovalHistoryEntryDto> = flow
        .entries
        .iter()
        .filter(|e| {
            matches!(
                e.action,
                ApiApprovalAction::DeviceRegistered
                    | ApiApprovalAction::DeviceReleased
                    | ApiApprovalAction::DeviceResetDirect
                    | ApiApprovalAction::DeviceResetWithdrawn
            )
        })
        .collect();
    let actions: Vec<ApiApprovalAction> = steps.iter().map(|e| e.action).collect();
    assert_eq!(
        actions,
        [
            ApiApprovalAction::DeviceRegistered,
            ApiApprovalAction::DeviceResetWithdrawn,
            ApiApprovalAction::DeviceReleased,
            ApiApprovalAction::DeviceRegistered,
            ApiApprovalAction::DeviceResetDirect
        ]
    );
    assert_eq!(steps[4].reason.as_deref(), Some("PC lost"));
    assert_eq!(steps[4].actor_login_id.as_deref(), Some("sysadmin"));
    assert_eq!(steps[0].actor_login_id.as_deref(), Some("alice.dev"));
    // The withdrawal is the registered device's own, so the account holder is the actor and the
    // asking computer's reason is not copied into the step.
    assert_eq!(steps[1].actor_login_id.as_deref(), Some("alice.dev"));
    assert!(steps[1].reason.is_none());
    // The flow carries no device name or ID, and the decision list does not get these steps.
    let text = serde_json::to_string(&flow).unwrap();
    assert!(!text.contains(&device_id(1)));
    let history: ApprovalHistoryListResponse = expect(
        w.admin
            .get("/admin/api/approvals/history?targetType=user")
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(history.items.iter().all(|i| !matches!(
        i.action,
        ApiApprovalAction::DeviceRegistered
            | ApiApprovalAction::DeviceReleased
            | ApiApprovalAction::DeviceResetDirect
            | ApiApprovalAction::DeviceResetWithdrawn
    )));
}

#[tokio::test]
async fn test_2fa_016_user_deputies_decide_reset_requests_and_other_deputies_do_not() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    alice_registered(&w, 1).await;
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Lost"))
            .await,
        StatusCode::ACCEPTED,
    );
    // Bob is appointed a skill deputy first: no access to this kind.
    let appoint = |kind: &'static str| {
        let admin = w.admin.clone();
        async move {
            reauth(&admin).await;
            expect(
                admin
                    .post_json(
                        "/admin/api/delegates",
                        &json!({ "kind": kind, "loginId": "bob.dev" }),
                    )
                    .await,
                StatusCode::CREATED,
            )
            .json::<DelegateDto>()
        }
    };
    let skill = appoint("skill").await;
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(
        bob.get(RESET_REQUESTS).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    expect(
        w.admin
            .delete(&format!("/admin/api/delegates/{}", skill.id))
            .await,
        StatusCode::NO_CONTENT,
    );

    // As a user deputy he lists and decides them (with re-auth), but never his own.
    appoint("user").await;
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    let list: AdminDeviceResetRequestListResponse =
        expect(bob.get(RESET_REQUESTS).await, StatusCode::OK).json();
    let item = list.items.into_iter().next().expect("request");
    let approve = format!("{RESET_REQUESTS}/{}/approve", item.id);
    // The console sign-in counts as a re-auth for five minutes.
    w.server.clock.advance(6 * 60);
    refused(
        bob.post_json(&approve, &json!({ "version": item.version }))
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth_with(&bob, BOB_PASSWORD).await;
    expect(
        bob.post_json(&approve, &json!({ "version": item.version }))
            .await,
        StatusCode::NO_CONTENT,
    );
    let summary: ApprovalSummaryResponse = expect(
        bob.get("/admin/api/approvals/summary").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(summary.pending_device_resets, Some(0));
}

#[tokio::test]
async fn test_2fa_014_the_requirement_is_on_until_an_administrator_switches_it_off() {
    let w = world().await;
    // No stored setting at all (a fresh installation): the requirement is on.
    sqlx::query("DELETE FROM policies WHERE key = 'two_factor_methods'")
        .execute(&w.server.db)
        .await
        .unwrap();
    let s = get_settings(&w.admin).await;
    assert!(s.device.required && s.version == 1);
    refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, None).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    // A setting stored before ADR-0050 (only `app`) keeps the requirement on too.
    sqlx::query(
        "INSERT INTO policies (key, value_json, version, updated_at) VALUES ('two_factor_methods', '{\"app\":true}', 4, '2026-12-01T00:00:00Z')",
    )
    .execute(&w.server.db)
    .await
    .unwrap();
    assert!(get_settings(&w.admin).await.device.required);
}

#[tokio::test]
async fn test_2fa_018_the_registered_device_is_told_of_a_reset_request_and_can_withdraw_it() {
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    let alice_pc = alice_registered(&w, 1).await;
    let state: TwoFactorDeviceStateResponse = expect(alice_pc.get(DEVICE).await, StatusCode::OK).json();
    assert!(state.reset_request.is_none());
    // Nothing to withdraw yet.
    refused(
        alice_pc
            .post_json(WITHDRAW, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::CONFLICT,
        "device_reset_request_closed",
    );

    // Someone with the password asks from another computer.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Secret reason text"))
            .await,
        StatusCode::ACCEPTED,
    );

    // The registered device's inbox has it, with the time only: no reason, no asking computer.
    let inbox: NotificationListResponse =
        expect(alice_pc.get(NOTIFICATIONS).await, StatusCode::OK).json();
    let note = inbox
        .items
        .iter()
        .find(|n| n.kind == "device.reset_requested")
        .expect("notification");
    assert!(!note.body.contains("Secret reason text"));
    let reference = note.reference.clone().expect("ref");
    assert_eq!(reference.ref_type, "device_reset");
    let state: TwoFactorDeviceStateResponse = expect(alice_pc.get(DEVICE).await, StatusCode::OK).json();
    let waiting = state.reset_request.expect("waiting request");
    assert_eq!(reference.request_id.as_deref(), Some(waiting.id.as_str()));

    // Only the registered device withdraws.
    refused(
        alice_pc
            .post_json(WITHDRAW, &json!({ "deviceId": device_id(2) }))
            .await,
        StatusCode::FORBIDDEN,
        "two_factor_device_mismatch",
    );
    refused(
        alice_pc.post_json(WITHDRAW, &json!({ "deviceId": "x" })).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    expect(
        alice_pc
            .post_json(WITHDRAW, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::NO_CONTENT,
    );
    // The device and its session stay; the request is gone from the queue and cannot be decided.
    expect(alice_pc.get(DEVICE).await, StatusCode::OK);
    let list: AdminDeviceResetRequestListResponse =
        expect(w.admin.get(RESET_REQUESTS).await, StatusCode::OK).json();
    assert_eq!(list.total, 0);
    let status: String =
        sqlx::query_scalar("SELECT status FROM device_reset_requests WHERE id = ?")
            .bind(&waiting.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(status, "WITHDRAWN");
    refused(
        w.admin
            .post_json(
                &format!("{RESET_REQUESTS}/{}/reject", waiting.id),
                &json!({ "version": 1, "reason": "no" }),
            )
            .await,
        StatusCode::CONFLICT,
        "device_reset_request_closed",
    );
    refused(
        alice_pc
            .post_json(WITHDRAW, &json!({ "deviceId": device_id(1) }))
            .await,
        StatusCode::CONFLICT,
        "device_reset_request_closed",
    );
    assert!(audit_actions(&w.server)
        .await
        .contains(&"two_factor.device_reset_withdrawn".to_string()));

    // The other computer sees no trace of it and may ask again.
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    assert!(details(&body).get("resetRequest").map_or(true, Value::is_null));
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Lost it"))
            .await,
        StatusCode::ACCEPTED,
    );
}

#[tokio::test]
async fn test_2fa_019_nobody_decides_their_own_reset_and_an_administrator_account_needs_a_system_admin()
{
    let w = world().await;
    expect(set_required(&w, true, None).await, StatusCode::OK);
    // Alice is a user administrator, Bob a second one.
    grant_role(&w.admin, &w.alice_id, ApiAdminRole::UserAdmin).await;
    grant_role(&w.admin, &w.bob_id, ApiAdminRole::UserAdmin).await;
    alice_registered(&w, 1).await;
    let body = refused(
        login(&w.server, "alice.dev", ALICE_PASSWORD, Some(2)).await,
        StatusCode::FORBIDDEN,
        "device_mismatch",
    );
    expect(
        w.server
            .client()
            .post_json(RESET_REQUEST, &ask(&token_of(&body), "Lost"))
            .await,
        StatusCode::ACCEPTED,
    );
    let list: AdminDeviceResetRequestListResponse =
        expect(w.admin.get(RESET_REQUESTS).await, StatusCode::OK).json();
    let item = list.items.into_iter().next().expect("request");
    assert!(item.requester_is_admin);
    let approve = format!("{RESET_REQUESTS}/{}/approve", item.id);
    let reject = format!("{RESET_REQUESTS}/{}/reject", item.id);
    let decision = json!({ "version": item.version, "reason": "ok" });

    // Her own request: refused, whether she approves or rejects it.
    let alice_console = console_login(&w.server, "alice.dev", ALICE_PASSWORD).await;
    refused(
        alice_console.post_json(&approve, &decision).await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
    );
    refused(
        alice_console.post_json(&reject, &decision).await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
    );
    // A user administrator cannot decide an administrator account's request either.
    let bob_console = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(
        bob_console.post_json(&approve, &decision).await,
        StatusCode::FORBIDDEN,
        "privilege_escalation_forbidden",
    );
    // Nothing changed: the device is still registered.
    let (devices,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM two_factor_devices WHERE user_id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(devices, 1);
    // A system administrator can.
    expect(
        w.admin.post_json(&approve, &decision).await,
        StatusCode::NO_CONTENT,
    );
    let (devices,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM two_factor_devices WHERE user_id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(devices, 0);
}
