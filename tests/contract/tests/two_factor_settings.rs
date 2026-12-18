//! `설정 > 2차 인증`: the method switch, who may change it and what switching off does
//! (issue #94, ADR-0049 decision 11; `TEST-2FA-011`), and who can get a challenge at all
//! (`TEST-2FA-008`).

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::two_factor::Purpose;
use synapse_lab_contract_tests::two_factor_fixtures::*;

const DEVICE_SEED: u8 = 1;

async fn get_settings(admin: &synapse_lab_contract_tests::TestClient) -> AdminTwoFactorSettingsDto {
    expect(admin.get(SETTINGS).await, StatusCode::OK).json()
}

fn put_body(version: i64, app: bool, reason: Option<&str>) -> serde_json::Value {
    json!({ "version": version, "methods": [{ "method": "app", "enabled": app }], "reason": reason })
}

#[tokio::test]
async fn test_2fa_011_only_system_administrators_change_the_switch() {
    let w = world().await;
    // An ordinary app user's token never works on the admin API.
    refused(
        w.alice.get(SETTINGS).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    // Other admin roles may not read or change it.
    grant_role(&w.admin, &w.bob_id, ApiAdminRole::UserAdmin).await;
    let user_admin = console_login(&w.server, "bob.dev", "BobSkillPass!2026").await;
    refused(
        user_admin.get(SETTINGS).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    reauth_with(&user_admin, "BobSkillPass!2026").await;
    refused(
        user_admin
            .put_json(SETTINGS, &put_body(1, false, Some("no")))
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

#[tokio::test]
async fn test_2fa_011_switching_off_needs_a_reason_and_keeps_registered_devices() {
    let w = world().await;

    // Defaults: `app` is on and available; nobody registered yet.
    let s = get_settings(&w.admin).await;
    assert_eq!(s.version, 1);
    assert_eq!(s.methods.len(), 1);
    let app = &s.methods[0];
    assert!(app.method == "app" && app.enabled && app.available);
    assert_eq!(app.registered_devices, Some(0));

    expect(
        register(&w.alice, DEVICE_SEED, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    assert_eq!(
        get_settings(&w.admin).await.methods[0].registered_devices,
        Some(1)
    );
    let waiting = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["name"], None)
        .await
        .unwrap();
    assert_eq!(session_status(&w.alice).await.pending_two_factor, 1);

    // Needs a recent re-auth (the sign-in counts for five minutes).
    w.server.clock.advance(301);
    refused(
        w.admin
            .put_json(SETTINGS, &put_body(1, false, Some("pause")))
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;

    // Switching off: a reason is required; the list must name every known method once.
    refused(
        w.admin.put_json(SETTINGS, &put_body(1, false, None)).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .put_json(SETTINGS, &put_body(1, false, Some("  ")))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    for methods in [
        json!([]),
        json!([{ "method": "app", "enabled": false }, { "method": "sms", "enabled": true }]),
        json!([{ "method": "sms", "enabled": false }]),
        json!([{ "method": "app", "enabled": false }, { "method": "app", "enabled": false }]),
    ] {
        refused(
            w.admin
                .put_json(
                    SETTINGS,
                    &json!({ "version": 1, "methods": methods, "reason": "pause" }),
                )
                .await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    refused(
        w.admin
            .put_json(SETTINGS, &put_body(99, false, Some("pause")))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );

    // Off with a reason.
    let off: AdminTwoFactorSettingsDto = expect(
        w.admin
            .put_json(
                SETTINGS,
                &put_body(1, false, Some("Rolling out the client later")),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(off.version, 2);
    assert!(!off.methods[0].enabled);
    assert_eq!(off.methods[0].registered_devices, Some(1));

    // Effects: no new challenge, waiting ones ended, the device stays, the client is told.
    let state: TwoFactorDeviceStateResponse =
        expect(w.alice.get(DEVICE).await, StatusCode::OK).json();
    assert!(!state.enabled && state.registered);
    refused(
        register(&w.bob, 5, "BobSkillPass!2026").await,
        StatusCode::FORBIDDEN,
        "two_factor_disabled",
    );
    assert_eq!(session_status(&w.alice).await.pending_two_factor, 0);
    w.server.clock.advance(2);
    let list: TwoFactorChallengeListResponse =
        expect(w.alice.get(CHALLENGES).await, StatusCode::OK).json();
    assert!(list.challenges.is_empty());
    refused(
        approve(&w.alice, &waiting.id, DEVICE_SEED, &waiting.code).await,
        StatusCode::FORBIDDEN,
        "two_factor_disabled",
    );
    let err = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["name"], None)
        .await
        .err()
        .expect("refused while off");
    assert_eq!(
        (err.status, err.body.code.as_str()),
        (StatusCode::FORBIDDEN, "two_factor_disabled")
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM two_factor_challenges WHERE id = ?")
            .bind(&waiting.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(status, "EXPIRED");

    // On again: no reason needed, nothing to register again.
    let on: AdminTwoFactorSettingsDto = expect(
        w.admin.put_json(SETTINGS, &put_body(2, true, None)).await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(on.version, 3);
    assert!(on.methods[0].enabled);
    w.server.clock.advance(31);
    w.server
        .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["name"], None)
        .await
        .expect("works again with the same device");

    // Sending the same value again changes nothing: no new version, no audit.
    let same: AdminTwoFactorSettingsDto = expect(
        w.admin.put_json(SETTINGS, &put_body(3, true, None)).await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(same.version, 3);

    // The audit holds the method, the change and the reason.
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_logs WHERE action = 'settings.two_factor_update' ORDER BY rowid",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows[0].contains("Rolling out the client later") && rows[0].contains("\"enabled\":false")
    );
    assert!(rows[1].contains("\"enabled\":true"));
}

#[tokio::test]
async fn test_2fa_008_admin_role_revoked_and_unregistered_accounts_get_no_challenge() {
    let w = world().await;

    // No device registered.
    let err = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::PasswordRecovery, &[], None)
        .await
        .err()
        .expect("no device");
    assert_eq!(
        (err.status, err.body.code.as_str()),
        (StatusCode::CONFLICT, "two_factor_device_required")
    );

    // An account that holds an admin role keeps the console's own re-check.
    expect(
        register(&w.alice, DEVICE_SEED, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    grant_role(&w.admin, &w.alice_id, ApiAdminRole::Auditor).await;
    let err = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["name"], None)
        .await
        .err()
        .expect("admin role");
    assert_eq!(
        (err.status, err.body.code.as_str()),
        (StatusCode::FORBIDDEN, "two_factor_not_available")
    );

    // A revoked account gets none either.
    expect(
        register(&w.bob, 7, "BobSkillPass!2026").await,
        StatusCode::CREATED,
    );
    sqlx::query("UPDATE users SET status = 'REVOKED' WHERE id = ?")
        .bind(&w.bob_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    let err = w
        .server
        .issue_two_factor_challenge(&w.bob_id, Purpose::PasswordRecovery, &[], None)
        .await
        .err()
        .expect("revoked");
    assert_eq!(err.body.code, "two_factor_not_available");
}

#[tokio::test]
async fn test_2fa_009_challenges_hold_only_hashes_and_expired_rows_are_swept() {
    let w = world().await;
    expect(
        register(&w.alice, DEVICE_SEED, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    let first = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["phone"], None)
        .await
        .unwrap();
    // Only keyed hashes are stored; the number and the secret are in no column.
    let columns: Vec<(Option<String>,)> = sqlx::query_as(
        "SELECT code_hmac || '|' || secret_hash || '|' || COALESCE(summary_fields,'') || '|' || COALESCE(action_digest,'') FROM two_factor_challenges",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    let joined = format!("{columns:?}");
    assert!(!joined.contains(&*first.secret));
    assert!(!joined.contains(&format!("|{}|", &*first.code)));

    // A decoy has no account and looks the same.
    let decoy = w
        .server
        .issue_two_factor_decoy(Purpose::PasswordRecovery)
        .await;
    assert_eq!(decoy.code.len(), 4);
    assert!(decoy.id.starts_with("tfc_") && first.id.starts_with("tfc_"));
    let owner: Option<String> =
        sqlx::query_scalar("SELECT user_id FROM two_factor_challenges WHERE id = ?")
            .bind(&decoy.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert!(owner.is_none());
    // It never gets approved, and it reads as pending and then expired.
    use synapse_lab_api::two_factor::{ClosedReason, ConfirmOutcome};
    assert_eq!(
        w.server
            .confirm_two_factor(&decoy.id, &decoy.secret, Purpose::PasswordRecovery, None)
            .await
            .unwrap(),
        ConfirmOutcome::Pending
    );
    w.server.clock.advance(121);
    assert_eq!(
        w.server
            .confirm_two_factor(&decoy.id, &decoy.secret, Purpose::PasswordRecovery, None)
            .await
            .unwrap(),
        ConfirmOutcome::Closed(ClosedReason::Expired)
    );
    // Challenges are not notifications.
    let notes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(notes, 0);

    // Rows are swept ten minutes after they expired (lazily, when a new one is made).
    w.server.clock.advance(11 * 60);
    w.server
        .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["phone"], None)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_challenges")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(left, 1);

    // Deleting the account removes its device and challenges (the account row stays as a tombstone).
    reauth(&w.admin).await;
    let detail: AdminUserDetailResponse = w
        .admin
        .get(&format!("/admin/api/users/{}", w.alice_id))
        .await
        .json();
    expect(
        w.admin
            .delete_json(
                &format!("/admin/api/users/{}", w.alice_id),
                &AdminUserDeleteRequest {
                    version: detail.version,
                    reason: "Left company".into(),
                    asset_disposition: AssetDisposition::Dispose,
                    transfer_to_user_id: None,
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let devices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_devices")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(devices, 0);
    let challenges: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_challenges WHERE user_id IS NOT NULL")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(challenges, 0);
}

#[tokio::test]
async fn test_2fa_011_user_detail_shows_the_registered_device_without_its_identifier() {
    let w = world().await;
    let url = format!("/admin/api/users/{}", w.alice_id);
    let before: AdminUserDetailResponse = expect(w.admin.get(&url).await, StatusCode::OK).json();
    assert!(before.two_factor_device.is_none());

    expect(
        register(&w.alice, DEVICE_SEED, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    let detail: AdminUserDetailResponse = expect(w.admin.get(&url).await, StatusCode::OK).json();
    let device = detail.two_factor_device.expect("registered");
    assert!(!device.registered_at.is_empty() && device.locked_until.is_none());
    // The identifier is never part of the answer.
    let raw =
        String::from_utf8_lossy(&expect(w.admin.get(&url).await, StatusCode::OK).body).into_owned();
    assert!(!raw.contains(&synapse_lab_contract_tests::device_id(DEVICE_SEED)));
}
