//! One second-factor device per account, registered by its owner, never overwritten by a
//! password (issue #94, ADR-0049 decision 3; `TEST-2FA-001`).

use http::StatusCode;
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::{device_id, TestClient};

async fn audit_actions(server: &synapse_lab_contract_tests::TestServer) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE action LIKE 'two_factor.%' ORDER BY rowid",
    )
    .fetch_all(&server.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn test_2fa_001_device_is_registered_by_the_owner_and_never_overwritten() {
    let w = world().await;

    // Nothing registered yet; the method is on by default.
    let state: TwoFactorDeviceStateResponse =
        expect(w.alice.get(DEVICE).await, StatusCode::OK).json();
    assert!(state.enabled && !state.registered && state.device_name.is_none());

    // A wrong current password is `401` and counts toward the app sign-in lock.
    refused(
        register(&w.alice, 1, "WrongPassword!1").await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    let failed: i64 = sqlx::query_scalar("SELECT failed_count FROM users WHERE id = ?")
        .bind(&w.alice_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(failed, 1);

    // Malformed IDs: short, long, bad characters, one repeated byte.
    for bad in [
        "short".to_string(),
        format!("{}A", device_id(1)),
        format!("{}+", &device_id(1)[..42]),
        base64_of(&[0u8; 32]),
        base64_of(&[7u8; 32]),
    ] {
        let resp = w
            .alice
            .post_json(
                DEVICE,
                &TwoFactorDeviceRegisterRequest {
                    device_id: bad,
                    device_name: "PC".into(),
                    current_password: ALICE_PASSWORD.into(),
                },
            )
            .await;
        let body = refused(resp, StatusCode::BAD_REQUEST, "validation_error");
        assert_eq!(body.details.unwrap()["field"], "deviceId");
    }

    // The first registration: 201, only the SHA-256 is stored.
    let created: TwoFactorDeviceRegisterResponse = expect(
        register(&w.alice, 1, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    )
    .json();
    assert!(created.registered && created.device_name == "ALICE-PC (Windows)");
    let stored: String =
        sqlx::query_scalar("SELECT device_hash FROM two_factor_devices WHERE user_id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(stored.len(), 64);
    assert!(!stored.contains(&device_id(1)));

    // The same ID again (a lost answer) is `200` and changes nothing.
    expect(register(&w.alice, 1, ALICE_PASSWORD).await, StatusCode::OK);

    // Another ID is refused even with the right password.
    refused(
        register(&w.alice, 2, ALICE_PASSWORD).await,
        StatusCode::CONFLICT,
        "two_factor_device_exists",
    );

    // Signing in from another computer changes nothing.
    let other_pc = relogin(&w.server, "alice.dev", ALICE_PASSWORD).await;
    refused(
        register(&other_pc, 3, ALICE_PASSWORD).await,
        StatusCode::CONFLICT,
        "two_factor_device_exists",
    );
    let state: TwoFactorDeviceStateResponse =
        expect(other_pc.get(DEVICE).await, StatusCode::OK).json();
    assert!(state.registered);

    // Releasing with another ID is refused; the right one releases.
    refused(
        release(&w.alice, 9).await,
        StatusCode::FORBIDDEN,
        "two_factor_device_mismatch",
    );
    expect(release(&w.alice, 1).await, StatusCode::NO_CONTENT);
    // A release ends every app session of the account (ADR-0050 decision 6).
    refused(
        release(&w.alice, 1).await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );
    let alice = relogin(&w.server, "alice.dev", ALICE_PASSWORD).await;
    refused(release(&alice, 1).await, StatusCode::NOT_FOUND, "not_found");
    expect(
        register(&alice, 2, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );

    // Audit without values.
    let actions = audit_actions(&w.server).await;
    assert_eq!(
        actions,
        [
            "two_factor.device_registered",
            "two_factor.device_released",
            "two_factor.device_registered"
        ]
    );
    let leaked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE ? OR metadata_json LIKE ?",
    )
    .bind(format!("%{}%", device_id(1)))
    .bind(format!("%{}%", device_id(2)))
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn test_2fa_001_fifth_wrong_password_locks_registration_with_the_sign_in_lock() {
    let w = world().await;
    for _ in 0..4 {
        refused(
            register(&w.alice, 1, "WrongPassword!1").await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        );
    }
    refused(
        register(&w.alice, 1, "WrongPassword!1").await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    // Locked: even the right password is `429`.
    let body = refused(
        register(&w.alice, 1, ALICE_PASSWORD).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert!(body.details.unwrap()["retryAfterSeconds"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn test_2fa_001_administrator_resets_a_device_with_a_reason() {
    let w = world().await;
    expect(
        register(&w.alice, 1, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    let reset = format!("/admin/api/users/{}/two-factor/reset", w.alice_id);
    let req = AdminTwoFactorResetRequest {
        reason: "PC lost".into(),
    };

    // Needs a recent re-auth: the sign-in counts for five minutes.
    w.server.clock.advance(6 * 60);
    refused(
        w.admin.post_json(&reset, &req).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;

    // A reason is required.
    refused(
        w.admin
            .post_json(&reset, &AdminTwoFactorResetRequest { reason: " ".into() })
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    // An app user's token never works on the admin API.
    refused(
        w.alice.post_json(&reset, &req).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    // An account without a device is `404`.
    refused(
        w.admin
            .post_json(
                &format!("/admin/api/users/{}/two-factor/reset", w.bob_id),
                &req,
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    expect(
        w.admin.post_json(&reset, &req).await,
        StatusCode::NO_CONTENT,
    );
    // Every app session of the account ended (ADR-0050); the password is untouched, so the
    // person signs in again and registers a new ID.
    refused(
        w.alice
            .post_json("/v1/synapse-lab/session/status", &serde_json::json!({}))
            .await,
        StatusCode::UNAUTHORIZED,
        "session_revoked",
    );
    let alice = relogin(&w.server, "alice.dev", ALICE_PASSWORD).await;
    let state: TwoFactorDeviceStateResponse =
        expect(alice.get(DEVICE).await, StatusCode::OK).json();
    assert!(!state.registered);
    expect(
        register(&alice, 2, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );

    let reason: String = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_logs WHERE action = 'two_factor.device_reset'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert!(reason.contains("PC lost"));
}

#[tokio::test]
async fn test_2fa_001_administrator_cannot_reset_own_account() {
    let w = world().await;
    reauth(&w.admin).await;
    let admin_id: String = sqlx::query_scalar("SELECT id FROM users WHERE login_id = 'sysadmin'")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    let resp = w
        .admin
        .post_json(
            &format!("/admin/api/users/{admin_id}/two-factor/reset"),
            &AdminTwoFactorResetRequest {
                reason: "self".into(),
            },
        )
        .await;
    refused(resp, StatusCode::FORBIDDEN, "self_action_forbidden");
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    URL_SAFE_NO_PAD.encode(bytes)
}

async fn release(client: &TestClient, seed: u8) -> synapse_lab_contract_tests::TestResponse {
    client
        .post_json(
            RELEASE,
            &TwoFactorDeviceReleaseRequest {
                device_id: device_id(seed),
            },
        )
        .await
}
