//! Wrong numbers: three close a challenge, five in a row lock approving for 15 minutes, apart
//! from the sign-in lock; re-issue and read limits (issue #94, ADR-0049 decision 4, 5;
//! `TEST-2FA-004`, `TEST-2FA-005`).

use http::StatusCode;
use synapse_lab_api::two_factor::Purpose;
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::TestClient;

const DEVICE_SEED: u8 = 1;

async fn world_with_device() -> World {
    let w = world().await;
    expect(
        register(&w.alice, DEVICE_SEED, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    w
}

async fn challenge(w: &World) -> synapse_lab_api::two_factor::IssuedChallenge {
    w.server
        .issue_two_factor_challenge(&w.alice_id, Purpose::PasswordRecovery, &[], None)
        .await
        .expect("challenge issued")
}

async fn device_row(w: &World) -> (i64, Option<i64>) {
    sqlx::query_as("SELECT failed_count, locked_until FROM two_factor_devices WHERE user_id = ?")
        .bind(&w.alice_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap()
}

#[track_caller]
fn attempts(body: &synapse_lab_api::error::ErrorBody) -> (i64, i64) {
    let d = body.details.as_ref().expect("details");
    (
        d["failedAttempts"].as_i64().unwrap(),
        d["maxAttempts"].as_i64().unwrap(),
    )
}

#[tokio::test]
async fn test_2fa_004_three_wrong_numbers_close_a_challenge_and_five_in_a_row_lock() {
    let w = world_with_device().await;
    let c1 = challenge(&w).await;
    let wrong1 = other_code(&c1.code);

    // 1st and 2nd wrong numbers: `400` with the count in a row.
    let b = refused(
        approve(&w.alice, &c1.id, DEVICE_SEED, &wrong1).await,
        StatusCode::BAD_REQUEST,
        "two_factor_code_invalid",
    );
    assert_eq!(attempts(&b), (1, 5));
    let b = refused(
        approve(&w.alice, &c1.id, DEVICE_SEED, &wrong1).await,
        StatusCode::BAD_REQUEST,
        "two_factor_code_invalid",
    );
    assert_eq!(attempts(&b), (2, 5));
    // The 3rd closes the challenge.
    let b = refused(
        approve(&w.alice, &c1.id, DEVICE_SEED, &wrong1).await,
        StatusCode::CONFLICT,
        "two_factor_challenge_closed",
    );
    assert_eq!(b.details.as_ref().unwrap()["reason"], "failed");
    assert_eq!(attempts(&b).0, 3);
    // Even the right number no longer works on it.
    refused(
        approve(&w.alice, &c1.id, DEVICE_SEED, &c1.code).await,
        StatusCode::CONFLICT,
        "two_factor_challenge_closed",
    );

    // A new challenge: the count in a row carries over. The 5th wrong number locks.
    w.server.clock.advance(31);
    let c2 = challenge(&w).await;
    let wrong2 = other_code(&c2.code);
    let b = refused(
        approve(&w.alice, &c2.id, DEVICE_SEED, &wrong2).await,
        StatusCode::BAD_REQUEST,
        "two_factor_code_invalid",
    );
    assert_eq!(attempts(&b), (4, 5));
    let b = refused(
        approve(&w.alice, &c2.id, DEVICE_SEED, &wrong2).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert_eq!(attempts(&b), (5, 5));
    assert_eq!(b.details.as_ref().unwrap()["retryAfterSeconds"], 900);

    // Locked: the right number is `429` too, but denying works and no session ends.
    let b = refused(
        approve(&w.alice, &c2.id, DEVICE_SEED, &c2.code).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert_eq!(b.details.as_ref().unwrap()["retryAfterSeconds"], 900);
    expect(
        deny(&w.alice, &c2.id, DEVICE_SEED).await,
        StatusCode::NO_CONTENT,
    );
    assert_eq!(session_status(&w.alice).await.pending_two_factor, 0);

    // A new request cannot even be made while locked.
    let err = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::PasswordRecovery, &[], None)
        .await
        .err()
        .expect("refused while locked");
    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);

    // The sign-in lock and the console's password lock never moved.
    let (sign_in, console): (i64, i64) =
        sqlx::query_as("SELECT failed_count, reauth_failed_count FROM users WHERE id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!((sign_in, console), (0, 0));

    // Audit: the failure and the lock, without the numbers.
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE action LIKE 'two_factor.%' ORDER BY rowid",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert!(actions.contains(&"two_factor.challenge_failed".to_string()));
    assert!(actions.contains(&"two_factor.locked".to_string()));
    let leaked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE ? OR metadata_json LIKE ?",
    )
    .bind(format!("%\"{wrong1}\"%"))
    .bind(format!("%\"{}\"%", &*c1.code))
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(leaked, 0);

    // 15 minutes later the lock is gone; the first wrong number counts as one again.
    w.server.clock.advance(901);
    let alice = relogin(&w.server, "alice.dev", ALICE_PASSWORD).await;
    let c3 = w
        .server
        .issue_two_factor_challenge(&w.alice_id, Purpose::PasswordRecovery, &[], None)
        .await
        .expect("issued after the lock");
    let b = refused(
        approve(&alice, &c3.id, DEVICE_SEED, &other_code(&c3.code)).await,
        StatusCode::BAD_REQUEST,
        "two_factor_code_invalid",
    );
    assert_eq!(attempts(&b), (1, 5));
    // A success resets the count to zero.
    expect(
        approve(&alice, &c3.id, DEVICE_SEED, &c3.code).await,
        StatusCode::OK,
    );
    assert_eq!(device_row(&w).await, (0, None));
}

#[tokio::test]
async fn test_2fa_004_parallel_wrong_numbers_are_all_counted() {
    let w = world_with_device().await;
    let c = challenge(&w).await;
    let wrong = other_code(&c.code);
    let (a, b): (TestClient, TestClient) = (w.alice.clone(), w.alice.clone());
    let (ra, rb) = tokio::join!(
        approve(&a, &c.id, DEVICE_SEED, &wrong),
        approve(&b, &c.id, DEVICE_SEED, &wrong),
    );
    assert_eq!(ra.status, StatusCode::BAD_REQUEST);
    assert_eq!(rb.status, StatusCode::BAD_REQUEST);
    assert_eq!(device_row(&w).await.0, 2);
    let wrong_count: i64 =
        sqlx::query_scalar("SELECT wrong_count FROM two_factor_challenges WHERE id = ?")
            .bind(&c.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(wrong_count, 2);
}

#[tokio::test]
async fn test_2fa_005_reissue_is_limited_to_one_per_30_seconds_and_five_per_10_minutes() {
    let w = world_with_device().await;
    let issue = || {
        w.server
            .issue_two_factor_challenge(&w.alice_id, Purpose::ProfileChange, &["name"], None)
    };

    issue().await.expect("first");
    let err = issue().await.err().expect("too soon");
    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(err.retry_after_seconds, Some(30));

    // Four more, 30 seconds apart: five in 120 seconds.
    for _ in 0..4 {
        w.server.clock.advance(30);
        issue().await.expect("within the limit");
    }
    w.server.clock.advance(30);
    let err = issue().await.err().expect("sixth in ten minutes");
    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(err.body.code, "too_many_attempts");
    // The first one (t=0) leaves the window at t=600; now is t=150.
    assert_eq!(err.retry_after_seconds, Some(450));

    w.server.clock.advance(451);
    issue().await.expect("the window moved on");
}

#[tokio::test]
async fn test_2fa_005_the_waiting_list_cannot_be_read_twice_within_two_seconds() {
    let w = world_with_device().await;
    expect(w.alice.get(CHALLENGES).await, StatusCode::OK);
    let b = refused(
        w.alice.get(CHALLENGES).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert_eq!(b.details.unwrap()["retryAfterSeconds"], 2);
    // Another account is not held back.
    expect(w.bob.get(CHALLENGES).await, StatusCode::OK);
    w.server.clock.advance(2);
    expect(w.alice.get(CHALLENGES).await, StatusCode::OK);
}
