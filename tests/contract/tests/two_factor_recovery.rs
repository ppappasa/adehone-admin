//! Forgotten password and login ID on the open pages with the number-matching second factor
//! (issue #83, ADR-0049 decision 7; `TEST-2FA-006`, `TEST-2FA-007`) and the limits on those
//! entrances (`TEST-ENTRY-008`).
//!
//! The test server's peer is loopback, so a test picks the "client" address with an
//! `X-Forwarded-For` header, and the limiter is off unless a test switches rules on.

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::entry_limit::{Entry, Rule, Scope};
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const PASSWORD_RECOVERY: &str = "/v1/synapse-lab/recovery/password";
const PASSWORD_CONFIRM: &str = "/v1/synapse-lab/recovery/password/confirm";
const LOGIN_ID_RECOVERY: &str = "/v1/synapse-lab/recovery/login-id";
const LOGIN_ID_CONFIRM: &str = "/v1/synapse-lab/recovery/login-id/confirm";
const SEED: u8 = 1;

async fn with_alice_device() -> World {
    let w = world().await;
    expect(
        register(&w.alice, SEED, ALICE_PASSWORD).await,
        StatusCode::CREATED,
    );
    w
}

fn anonymous(server: &TestServer) -> TestClient {
    server.client()
}

async fn ask_password(c: &TestClient, login_id: &str, name: &str) -> TestResponse {
    c.post_json(
        PASSWORD_RECOVERY,
        &json!({ "loginId": login_id, "name": name }),
    )
    .await
}

async fn ask_login_id(c: &TestClient, name: &str, department: Option<&str>) -> TestResponse {
    c.post_json(
        LOGIN_ID_RECOVERY,
        &json!({ "name": name, "department": department }),
    )
    .await
}

/// The only keys the page may see, whatever the account.
#[track_caller]
fn challenge_of(resp: TestResponse) -> RecoveryChallenge {
    let resp = expect(resp, StatusCode::ACCEPTED);
    let raw: Value = resp.json();
    let keys: Vec<&str> = raw
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["challenge"]);
    let mut inner: Vec<&str> = raw["challenge"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    inner.sort_unstable();
    assert_eq!(inner, ["code", "expiresAt", "id", "secret"]);
    let c: RecoveryChallenge = serde_json::from_value(raw["challenge"].clone()).unwrap();
    assert!(c.id.starts_with("tfc_"));
    assert!(c.code.len() == 4 && c.code.bytes().all(|b| b.is_ascii_digit()));
    c
}

async fn confirm_password(c: &TestClient, ch: &RecoveryChallenge) -> TestResponse {
    c.post_json(
        PASSWORD_CONFIRM,
        &json!({ "challengeId": ch.id, "secret": ch.secret }),
    )
    .await
}

async fn confirm_login_id(c: &TestClient, ch: &RecoveryChallenge) -> TestResponse {
    c.post_json(
        LOGIN_ID_CONFIRM,
        &json!({ "challengeId": ch.id, "secret": ch.secret }),
    )
    .await
}

async fn audit_count(server: &TestServer) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs")
        .fetch_one(&server.db)
        .await
        .unwrap()
}

async fn real_challenge_rows(server: &TestServer) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM two_factor_challenges WHERE user_id IS NOT NULL")
        .fetch_one(&server.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn test_2fa_006_every_input_gets_the_same_answer_and_then_the_same_waiting() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);

    // The real one, to compare with.
    let real = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    assert_eq!(real_challenge_rows(&w.server).await, 1);

    // Inputs that must not get a real challenge: an unknown ID, a wrong name, a case that is not
    // the stored name, an account without a device.
    let mut decoys = vec![
        challenge_of(ask_password(&anon, "nobody.here", "Alice Dev").await),
        challenge_of(ask_password(&anon, "alice.dev", "Not Alice").await),
        challenge_of(ask_password(&anon, "bob.dev", "Bob Dev").await),
    ];
    // A login ID is matched without regard to case and spaces, like at sign-in.
    w.server.clock.advance(31);
    let again = challenge_of(ask_password(&anon, " ALICE.dev ", "Alice Dev").await);
    assert_eq!(real_challenge_rows(&w.server).await, 2, "a real one again");

    // The re-issue cooldown (30 s) is the account's own refusal; the page must not show it.
    let cooled = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    assert_eq!(real_challenge_rows(&w.server).await, 2, "refused → decoy");
    decoys.push(cooled);

    // A locked device and an admin role are refusals of the account, shown as decoys too.
    w.server.clock.advance(31);
    sqlx::query("UPDATE two_factor_devices SET locked_until = 99999999999 WHERE user_id = ?")
        .bind(&w.alice_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    decoys.push(challenge_of(
        ask_password(&anon, "alice.dev", "Alice Dev").await,
    ));
    sqlx::query("UPDATE two_factor_devices SET locked_until = NULL WHERE user_id = ?")
        .bind(&w.alice_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    grant_role(&w.admin, &w.alice_id, ApiAdminRole::Auditor).await;
    decoys.push(challenge_of(
        ask_password(&anon, "alice.dev", "Alice Dev").await,
    ));
    assert_eq!(real_challenge_rows(&w.server).await, 2);

    // A revoked account.
    sqlx::query("UPDATE users SET status = 'REVOKED' WHERE id = ?")
        .bind(&w.alice_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    decoys.push(challenge_of(
        ask_password(&anon, "alice.dev", "Alice Dev").await,
    ));
    assert_eq!(real_challenge_rows(&w.server).await, 2);

    for c in decoys.iter().chain([&again]) {
        assert_ne!(c.id, real.id);
        assert_ne!(c.secret, real.secret);
    }

    // Waiting: pending for every one of them, none is "denied" or "unusable".
    for c in decoys.iter().chain([&again]) {
        let body = refused(
            confirm_password(&anon, c).await,
            StatusCode::CONFLICT,
            "two_factor_pending",
        );
        assert!(body.details.is_none());
    }
    // The first real one was replaced by the second; it still reads as waiting, like a decoy.
    refused(
        confirm_password(&anon, &real).await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );

    // Then expired, for all.
    w.server.clock.advance(121);
    for c in decoys.iter().chain([&again, &real]) {
        refused(
            confirm_password(&anon, c).await,
            StatusCode::CONFLICT,
            "two_factor_expired",
        );
    }
}

#[tokio::test]
async fn test_2fa_006_a_refused_real_request_reads_as_waiting_until_it_expires() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);

    let real = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    // The person's client lists it and refuses ("I did not ask for this").
    let listed: TwoFactorChallengeListResponse =
        expect(w.alice.get(CHALLENGES).await, StatusCode::OK).json();
    assert_eq!(listed.challenges.len(), 1);
    assert_eq!(listed.challenges[0].purpose, "password_recovery");
    expect(deny(&w.alice, &real.id, SEED).await, StatusCode::NO_CONTENT);

    // The open page is not told: it keeps waiting, as for a decoy, and then it expires.
    refused(
        confirm_password(&anon, &real).await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );
    w.server.clock.advance(121);
    refused(
        confirm_password(&anon, &real).await,
        StatusCode::CONFLICT,
        "two_factor_expired",
    );

    // Wrong numbers in the client close it the same way.
    w.server.clock.advance(31);
    let second = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    let wrong = other_code(&second.code);
    for _ in 0..3 {
        approve(&w.alice, &second.id, SEED, &wrong).await;
    }
    refused(
        confirm_password(&anon, &second).await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );

    // Unknown ids and a wrong secret never succeed and use nothing up.
    refused(
        anon.post_json(
            PASSWORD_CONFIRM,
            &json!({ "challengeId": "tfc_unknown", "secret": "x" }),
        )
        .await,
        StatusCode::CONFLICT,
        "two_factor_expired",
    );
}

#[tokio::test]
async fn test_2fa_006_decoys_belong_to_nobody_and_leave_no_audit_row() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);
    let before = audit_count(&w.server).await;

    for (login_id, name) in [
        ("nobody.here", "Alice Dev"),
        ("alice.dev", "Wrong Name"),
        ("bob.dev", "Bob Dev"),
    ] {
        challenge_of(ask_password(&anon, login_id, name).await);
    }
    challenge_of(ask_login_id(&anon, "Nobody Named This", None).await);
    assert_eq!(
        audit_count(&w.server).await,
        before,
        "decoys are not audited"
    );
    assert_eq!(real_challenge_rows(&w.server).await, 0);

    // Real ones are recorded as a challenge, never with the number or the secret.
    let real = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT action, metadata_json FROM audit_logs ORDER BY rowid DESC LIMIT 1")
            .fetch_all(&w.server.db)
            .await
            .unwrap();
    assert_eq!(rows[0].0, "two_factor.challenge_issued");
    let meta = rows[0].1.clone().unwrap_or_default();
    assert!(!meta.contains(&real.secret) && !meta.contains(&real.id));
    let stored: (String, String) =
        sqlx::query_as("SELECT code_hmac, secret_hash FROM two_factor_challenges WHERE id = ?")
            .bind(&real.id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert!(stored.0 != real.code && stored.1 != real.secret);
}

#[tokio::test]
async fn test_2fa_006_a_name_is_usable_only_when_exactly_one_active_account_has_it() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);

    // One match: real. The department narrows the match when given.
    challenge_of(ask_login_id(&anon, "Alice Dev", None).await);
    assert_eq!(real_challenge_rows(&w.server).await, 1);
    w.server.clock.advance(31);
    challenge_of(ask_login_id(&anon, "Alice Dev", Some("Engineering")).await);
    assert_eq!(real_challenge_rows(&w.server).await, 2);
    w.server.clock.advance(31);
    challenge_of(ask_login_id(&anon, "Alice Dev", Some("Sales")).await);
    assert_eq!(real_challenge_rows(&w.server).await, 2, "wrong department");

    // Two active accounts with the same name: nobody can tell which person asks.
    sqlx::query("UPDATE users SET name = 'Alice Dev' WHERE id = ?")
        .bind(&w.bob_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    w.server.clock.advance(31);
    challenge_of(ask_login_id(&anon, "Alice Dev", None).await);
    challenge_of(ask_login_id(&anon, "Alice Dev", Some("Engineering")).await);
    assert_eq!(real_challenge_rows(&w.server).await, 2, "ambiguous → decoy");
}

#[tokio::test]
async fn test_2fa_007_an_approved_password_recovery_gives_a_temporary_password_once() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);
    let before_sessions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_sessions WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(&w.alice_id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert!(before_sessions >= 1);

    let ch = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    refused(
        confirm_password(&anon, &ch).await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );
    // The client approves with the number the page shows.
    expect(
        approve(&w.alice, &ch.id, SEED, &ch.code).await,
        StatusCode::OK,
    );

    // A different purpose cannot use it up.
    refused(
        confirm_login_id(&anon, &ch).await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );
    // Neither can a wrong secret.
    refused(
        anon.post_json(
            PASSWORD_CONFIRM,
            &json!({ "challengeId": ch.id, "secret": "not-the-secret" }),
        )
        .await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );

    let resp = expect(confirm_password(&anon, &ch).await, StatusCode::OK);
    assert_eq!(
        resp.headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let result: RecoveryPasswordResult = resp.json();
    assert!(!result.temporary_password.is_empty());

    // Once only.
    refused(
        confirm_password(&anon, &ch).await,
        StatusCode::CONFLICT,
        "two_factor_expired",
    );

    // Every app session ended, and the temporary password asks for a new one.
    let after_sessions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_sessions WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(&w.alice_id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(after_sessions, 0);
    let login = anon
        .post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: "alice.dev".into(),
                password: result.temporary_password.clone(),
                device_id: None,
            },
        )
        .await;
    let err = refused(login, StatusCode::FORBIDDEN, "password_change_required");
    assert!(err.details.unwrap()["changeToken"].is_string());
    // The old password no longer works.
    refused(
        anon.post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: "alice.dev".into(),
                password: ALICE_PASSWORD.into(),
                device_id: None,
            },
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );

    // Audited without the value, in the same step.
    let (action, result_col, meta): (String, String, Option<String>) = sqlx::query_as(
        "SELECT action, result, metadata_json FROM audit_logs WHERE action = 'user.password_recovery'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(
        (action.as_str(), result_col.as_str()),
        ("user.password_recovery", "SUCCESS")
    );
    let meta = meta.unwrap();
    assert!(!meta.contains(&result.temporary_password));
    assert_eq!(
        serde_json::from_str::<Value>(&meta).unwrap(),
        json!({"method": "two_factor"})
    );
}

#[tokio::test]
async fn test_2fa_007_an_approved_login_id_recovery_shows_the_id_once() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);

    let ch = challenge_of(ask_login_id(&anon, "Alice Dev", Some("Engineering")).await);
    expect(
        approve(&w.alice, &ch.id, SEED, &ch.code).await,
        StatusCode::OK,
    );
    // Not usable for a password.
    refused(
        confirm_password(&anon, &ch).await,
        StatusCode::CONFLICT,
        "two_factor_pending",
    );
    let resp = expect(confirm_login_id(&anon, &ch).await, StatusCode::OK);
    assert_eq!(
        resp.headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let result: RecoveryLoginIdResult = resp.json();
    assert_eq!(result.login_id, "alice.dev");
    refused(
        confirm_login_id(&anon, &ch).await,
        StatusCode::CONFLICT,
        "two_factor_expired",
    );
    // The account is untouched: the password still works.
    expect(
        anon.post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: "alice.dev".into(),
                password: ALICE_PASSWORD.into(),
                device_id: None,
            },
        )
        .await,
        StatusCode::OK,
    );
    let meta: Option<String> = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_logs WHERE action = 'user.login_id_recovery'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert!(!meta.unwrap().contains("alice.dev"));
}

#[tokio::test]
async fn test_2fa_007_an_account_that_lost_eligibility_after_approval_gets_nothing() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);
    let ch = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);
    expect(
        approve(&w.alice, &ch.id, SEED, &ch.code).await,
        StatusCode::OK,
    );
    sqlx::query("UPDATE users SET status = 'REVOKED' WHERE id = ?")
        .bind(&w.alice_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    refused(
        confirm_password(&anon, &ch).await,
        StatusCode::CONFLICT,
        "two_factor_expired",
    );
    let changed: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE id = ? AND must_change_password = 1")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(changed, 0);
}

#[tokio::test]
async fn test_2fa_011_switching_the_method_off_closes_the_open_pages() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);

    let on: SignupSettingsResponse = anon.get("/v1/synapse-lab/signup-settings").await.json();
    assert_eq!(on.recovery_channels, ["app"]);
    let ch = challenge_of(ask_password(&anon, "alice.dev", "Alice Dev").await);

    reauth(&w.admin).await;
    expect(
        w.admin
            .put_json(
                SETTINGS,
                &json!({ "version": 1, "methods": [{ "method": "app", "enabled": false }], "reason": "pause" }),
            )
            .await,
        StatusCode::OK,
    );
    let off: SignupSettingsResponse = anon.get("/v1/synapse-lab/signup-settings").await.json();
    assert!(off.recovery_channels.is_empty());
    // The same refusal for every input, so it tells nothing about accounts.
    for (login_id, name) in [("alice.dev", "Alice Dev"), ("nobody.here", "Nobody")] {
        refused(
            ask_password(&anon, login_id, name).await,
            StatusCode::FORBIDDEN,
            "two_factor_disabled",
        );
    }
    refused(
        ask_login_id(&anon, "Alice Dev", None).await,
        StatusCode::FORBIDDEN,
        "two_factor_disabled",
    );
    refused(
        confirm_password(&anon, &ch).await,
        StatusCode::FORBIDDEN,
        "two_factor_disabled",
    );
}

#[tokio::test]
async fn test_2fa_006_signup_settings_carry_the_recovery_links_once_the_address_is_known() {
    let w = world().await;
    let anon = anonymous(&w.server);
    let plain: SignupSettingsResponse = anon.get("/v1/synapse-lab/signup-settings").await.json();
    assert!(plain.links.is_none());
    w.server
        .set_public_url("https://admin.example.internal")
        .unwrap();
    let with: SignupSettingsResponse = anon.get("/v1/synapse-lab/signup-settings").await.json();
    let links = with.links.unwrap();
    assert_eq!(
        links.recovery_password,
        "https://admin.example.internal/recovery/password"
    );
    assert_eq!(
        links.recovery_login_id,
        "https://admin.example.internal/recovery/login-id"
    );
}

#[tokio::test]
async fn test_2fa_006_malformed_input_is_refused_the_same_way_for_everyone() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);
    for body in [
        json!({ "loginId": "", "name": "Alice Dev" }),
        json!({ "loginId": "alice.dev", "name": "   " }),
        json!({ "loginId": "x".repeat(65), "name": "Alice Dev" }),
        json!({ "loginId": "alice.dev", "name": "a\u{0}b" }),
    ] {
        refused(
            anon.post_json(PASSWORD_RECOVERY, &body).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    // A body that cannot be read is not echoed.
    let resp = anon
        .post_json(
            PASSWORD_RECOVERY,
            &json!({ "loginId": 5, "secret-canary": "zzz-canary" }),
        )
        .await;
    assert!(resp.status.is_client_error());
    assert!(!String::from_utf8_lossy(&resp.body).contains("zzz-canary"));
    assert_eq!(real_challenge_rows(&w.server).await, 0);
}

// ---- Limits (TEST-ENTRY-008) ----

fn rule(max: u32, window_secs: i64) -> Option<Rule> {
    Some(Rule { max, window_secs })
}

fn only_recovery_limits(server: &TestServer, set: &[(Entry, Scope, Option<Rule>)]) {
    let limiter = &server.state().entry_limiter;
    for entry in [Entry::PasswordRecovery, Entry::LoginIdRecovery] {
        for scope in [Scope::Ip, Scope::LoginId, Scope::All] {
            limiter.set_rule(entry, scope, None);
        }
    }
    for (entry, scope, r) in set {
        limiter.set_rule(*entry, *scope, *r);
    }
    limiter.set_enabled(true);
}

async fn ask_password_from(c: &TestClient, ip: &str, login_id: &str, name: &str) -> TestResponse {
    c.post_json_with_headers(
        PASSWORD_RECOVERY,
        &json!({ "loginId": login_id, "name": name }),
        &[("x-forwarded-for", ip)],
    )
    .await
}

#[tokio::test]
async fn test_entry_008_recovery_is_counted_per_address_and_per_id_whether_or_not_it_exists() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);
    only_recovery_limits(
        &w.server,
        &[
            (Entry::PasswordRecovery, Scope::Ip, rule(2, 3600)),
            (Entry::PasswordRecovery, Scope::LoginId, rule(3, 86_400)),
        ],
    );

    // Per address: the third call is refused, for an unknown ID and a real one alike.
    challenge_of(ask_password_from(&anon, "10.0.0.1", "nobody.here", "X").await);
    challenge_of(ask_password_from(&anon, "10.0.0.1", "alice.dev", "Alice Dev").await);
    let blocked_unknown = refused(
        ask_password_from(&anon, "10.0.0.1", "nobody.here", "X").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    let blocked_real = refused(
        ask_password_from(&anon, "10.0.0.1", "alice.dev", "Alice Dev").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert_eq!(blocked_unknown.message, blocked_real.message);
    // Another address is not affected by it.
    challenge_of(ask_password_from(&anon, "10.0.0.2", "nobody.here", "X").await);

    // Per ID, across addresses and whatever the case: three a day, existing or not.
    for (i, id) in ["Ghost.One", "ghost.one", " GHOST.ONE "].iter().enumerate() {
        challenge_of(ask_password_from(&anon, &format!("10.1.0.{i}"), id, "X").await);
    }
    refused(
        ask_password_from(&anon, "10.1.0.9", "ghost.one", "X").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    // …and a different ID from a fresh address still goes through.
    challenge_of(ask_password_from(&anon, "10.1.0.10", "ghost.two", "X").await);

    // A refused call is refused before anything is looked up: nothing real was made for it.
    let real_rows = real_challenge_rows(&w.server).await;
    refused(
        ask_password_from(&anon, "10.0.0.1", "alice.dev", "Alice Dev").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert_eq!(real_challenge_rows(&w.server).await, real_rows);
}

#[tokio::test]
async fn test_entry_008_the_login_id_entrance_counts_names_and_audits_the_overall_limit_once() {
    let w = with_alice_device().await;
    let anon = anonymous(&w.server);
    only_recovery_limits(
        &w.server,
        &[
            (Entry::LoginIdRecovery, Scope::LoginId, rule(1, 86_400)),
            (Entry::LoginIdRecovery, Scope::All, rule(3, 86_400)),
        ],
    );
    challenge_of(ask_login_id(&anon, "Alice Dev", None).await);
    refused(
        ask_login_id(&anon, "alice dev", None).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    // (Case and spaces at the ends never make a new name; another name is counted apart.)
    challenge_of(ask_login_id(&anon, "Bob Dev", None).await);
    challenge_of(ask_login_id(&anon, "Carol", None).await);
    for _ in 0..3 {
        refused(
            ask_login_id(&anon, "Dave", None).await,
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
        );
    }
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT target_id, result, metadata_json FROM audit_logs WHERE action = 'entry.limit_reached'",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "once per window: {rows:?}");
    assert_eq!(rows[0].0, "login_id_recovery");
    let meta = rows[0].2.clone().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&meta).unwrap(),
        json!({ "scope": "all" })
    );
    assert!(!meta.contains("Dave") && !meta.contains("Alice"));
}
