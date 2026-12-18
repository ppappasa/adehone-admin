//! Approving a second-factor challenge: the registered device, the challenge's life, single use
//! and the binding to the action (issue #94, ADR-0049 decisions 2, 3, 4, 6; `TEST-2FA-002`,
//! `TEST-2FA-003`).

use http::StatusCode;
use synapse_lab_api::dto::*;
use synapse_lab_api::two_factor::{ClosedReason, ConfirmOutcome, Purpose};
use synapse_lab_contract_tests::two_factor_fixtures::*;

const ALICE_DEVICE: u8 = 1;

async fn alice_with_device(w: &World) {
    expect(
        register(&w.alice, ALICE_DEVICE, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
}

async fn profile_challenge(w: &World) -> synapse_lab_api::two_factor::IssuedChallenge {
    w.server
        .issue_two_factor_challenge(
            &w.alice_id,
            Purpose::ProfileChange,
            &["name", "phone"],
            None,
        )
        .await
        .expect("challenge issued")
}

#[tokio::test]
async fn test_2fa_002_only_the_registered_device_approves_and_the_number_is_never_listed() {
    let w = world().await;
    alice_with_device(&w).await;
    let c = profile_challenge(&w).await;

    // The client learns of it from `session/status` and the list; the number is in neither.
    assert_eq!(session_status(&w.alice).await.pending_two_factor, 1);
    assert_eq!(session_status(&w.bob).await.pending_two_factor, 0);
    let listed = expect(w.alice.get(CHALLENGES).await, StatusCode::OK);
    let text = String::from_utf8_lossy(&listed.body).to_string();
    assert!(!text.contains(&format!("\"{}\"", &*c.code)), "{text}");
    assert!(!text.contains(&*c.secret));
    let list: TwoFactorChallengeListResponse = listed.json();
    assert_eq!(list.challenges.len(), 1);
    assert_eq!(list.challenges[0].id, c.id);
    assert_eq!(list.challenges[0].purpose, "profile_change");
    assert_eq!(
        list.challenges[0].summary.fields.as_deref(),
        Some(&["name".to_string(), "phone".to_string()][..])
    );

    // Another device ID, even with the right number, is refused and counts no wrong number.
    refused(
        approve(&w.alice, &c.id, 9, &c.code).await,
        StatusCode::FORBIDDEN,
        "two_factor_device_mismatch",
    );
    let failed: i64 =
        sqlx::query_scalar("SELECT failed_count FROM two_factor_devices WHERE user_id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(failed, 0);

    // An account without a device is refused the same way; another user's challenge is not found.
    refused(
        approve(&w.bob, &c.id, ALICE_DEVICE, &c.code).await,
        StatusCode::FORBIDDEN,
        "two_factor_device_mismatch",
    );
    expect(
        w.bob
            .post_json(
                DEVICE,
                &TwoFactorDeviceRegisterRequest {
                    device_id: synapse_lab_contract_tests::device_id(5),
                    device_name: "BOB-PC".into(),
                    current_password: "BobSkillPass!2026".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    );
    refused(
        approve(&w.bob, &c.id, 5, &c.code).await,
        StatusCode::NOT_FOUND,
        "two_factor_challenge_not_found",
    );
    refused(
        approve(&w.alice, "tfc_unknown", ALICE_DEVICE, &c.code).await,
        StatusCode::NOT_FOUND,
        "two_factor_challenge_not_found",
    );

    // A malformed number is a validation error, not a wrong number.
    refused(
        approve(&w.alice, &c.id, ALICE_DEVICE, "12a4").await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    // The registered device with the right number approves, and again (a lost answer).
    let ok: TwoFactorApproveResponse = expect(
        approve(&w.alice, &c.id, ALICE_DEVICE, &c.code).await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(ok.status, "APPROVED");
    expect(
        approve(&w.alice, &c.id, ALICE_DEVICE, &c.code).await,
        StatusCode::OK,
    );

    // Approved requests no longer wait.
    assert_eq!(session_status(&w.alice).await.pending_two_factor, 0);

    // Neither the number nor the secret is stored or audited in the clear.
    let leaked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE ? OR metadata_json LIKE ?",
    )
    .bind(format!("%{}%", &*c.secret))
    .bind(format!("%\"{}\"%", &*c.code))
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
    let (code_hmac, secret_hash): (String, String) =
        sqlx::query_as("SELECT code_hmac, secret_hash FROM two_factor_challenges WHERE id = ?")
            .bind(&c.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_ne!(code_hmac, *c.code);
    assert_ne!(secret_hash, *c.secret);
}

#[tokio::test]
async fn test_2fa_003_an_approval_after_120_seconds_is_closed_and_one_before_is_not() {
    let w = world().await;
    alice_with_device(&w).await;
    let c = profile_challenge(&w).await;
    w.server.clock.advance(119);
    expect(
        approve(&w.alice, &c.id, ALICE_DEVICE, &c.code).await,
        StatusCode::OK,
    );

    w.server.clock.advance(31);
    let late = profile_challenge(&w).await;
    w.server.clock.advance(121);
    let body = refused(
        approve(&w.alice, &late.id, ALICE_DEVICE, &late.code).await,
        StatusCode::CONFLICT,
        "two_factor_challenge_closed",
    );
    assert_eq!(body.details.unwrap()["reason"], "expired");
}

#[tokio::test]
async fn test_2fa_003_confirm_is_used_once_within_60_seconds_of_the_approval() {
    let w = world().await;
    alice_with_device(&w).await;

    // Not approved yet: pending, the page keeps its button.
    let c = profile_challenge(&w).await;
    assert_eq!(
        w.server
            .confirm_two_factor(&c.id, &c.secret, Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Pending
    );
    // A wrong secret and an unknown ID read as expired, the same for both.
    assert_eq!(
        w.server
            .confirm_two_factor(&c.id, "wrong-secret", Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Closed(ClosedReason::Expired)
    );
    assert_eq!(
        w.server
            .confirm_two_factor("tfc_none", &c.secret, Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Closed(ClosedReason::Expired)
    );

    // Approved: the first confirm uses it up, the second finds it used.
    w.server.clock.advance(10);
    expect(
        approve(&w.alice, &c.id, ALICE_DEVICE, &c.code).await,
        StatusCode::OK,
    );
    w.server.clock.advance(59);
    assert_eq!(
        w.server
            .confirm_two_factor(&c.id, &c.secret, Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Approved {
            user_id: w.alice_id.clone(),
            purpose: "profile_change".into()
        }
    );
    assert_eq!(
        w.server
            .confirm_two_factor(&c.id, &c.secret, Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Closed(ClosedReason::Used)
    );

    // A confirm 61 seconds after the approval is too late.
    w.server.clock.advance(31);
    let slow = profile_challenge(&w).await;
    expect(
        approve(&w.alice, &slow.id, ALICE_DEVICE, &slow.code).await,
        StatusCode::OK,
    );
    w.server.clock.advance(61);
    assert_eq!(
        w.server
            .confirm_two_factor(&slow.id, &slow.secret, Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Closed(ClosedReason::Expired)
    );
}

#[tokio::test]
async fn test_2fa_003_a_changed_action_is_refused_and_uses_nothing_up() {
    let w = world().await;
    alice_with_device(&w).await;
    let c = w
        .server
        .issue_two_factor_challenge(
            &w.alice_id,
            Purpose::ProfileChange,
            &["phone"],
            Some("digest-1"),
        )
        .await
        .unwrap();
    expect(
        approve(&w.alice, &c.id, ALICE_DEVICE, &c.code).await,
        StatusCode::OK,
    );

    let err = w
        .server
        .confirm_two_factor(&c.id, &c.secret, Purpose::ProfileChange, Some("digest-2"))
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert_eq!(err.body.code, "two_factor_action_mismatch");
    // The same request is still approved and can still be confirmed.
    assert!(matches!(
        w.server
            .confirm_two_factor(&c.id, &c.secret, Purpose::ProfileChange, Some("digest-1"))
            .await
            .unwrap(),
        ConfirmOutcome::Approved { .. }
    ));
}

#[tokio::test]
async fn test_2fa_003_denied_and_replaced_challenges_are_never_approved() {
    let w = world().await;
    alice_with_device(&w).await;

    let denied = profile_challenge(&w).await;
    expect(
        deny(&w.alice, &denied.id, ALICE_DEVICE).await,
        StatusCode::NO_CONTENT,
    );
    let body = refused(
        approve(&w.alice, &denied.id, ALICE_DEVICE, &denied.code).await,
        StatusCode::CONFLICT,
        "two_factor_challenge_closed",
    );
    assert_eq!(body.details.unwrap()["reason"], "denied");
    assert_eq!(
        w.server
            .confirm_two_factor(&denied.id, &denied.secret, Purpose::ProfileChange, None)
            .await
            .unwrap(),
        ConfirmOutcome::Closed(ClosedReason::Denied)
    );
    // Denying again, or a challenge of another device ID, is refused.
    refused(
        deny(&w.alice, &denied.id, ALICE_DEVICE).await,
        StatusCode::CONFLICT,
        "two_factor_challenge_closed",
    );
    refused(
        deny(&w.alice, &denied.id, 9).await,
        StatusCode::FORBIDDEN,
        "two_factor_device_mismatch",
    );

    // A newer request of the same purpose replaces the waiting one.
    w.server.clock.advance(31);
    let first = profile_challenge(&w).await;
    w.server.clock.advance(31);
    let second = profile_challenge(&w).await;
    let body = refused(
        approve(&w.alice, &first.id, ALICE_DEVICE, &first.code).await,
        StatusCode::CONFLICT,
        "two_factor_challenge_closed",
    );
    assert_eq!(body.details.unwrap()["reason"], "expired");
    expect(
        approve(&w.alice, &second.id, ALICE_DEVICE, &second.code).await,
        StatusCode::OK,
    );
}
