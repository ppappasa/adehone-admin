//! Limits on the entrances anyone can call without signing in: signup, resubmission and both
//! sign-ins (issue #97, ADR-0052; `TEST-ENTRY-001` to `TEST-ENTRY-007`).
//!
//! The test server's peer is loopback, which is a trusted proxy by default, so a test chooses the
//! "client" address with an `X-Forwarded-For` header.

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::client_ip::TrustedProxies;
use synapse_lab_api::dto::*;
use synapse_lab_api::entry_limit::{Entry, Rule, Scope};
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const SIGNUP: &str = "/v1/synapse-lab/signups";
const RESUBMIT: &str = "/v1/synapse-lab/signups/resubmit";
const APP_LOGIN: &str = "/v1/synapse-lab/auth/login";
const CONSOLE_LOGIN: &str = "/admin/api/auth/login";

fn from(ip: &str) -> [(&str, &str); 1] {
    [("x-forwarded-for", ip)]
}

fn rule(max: u32, window_secs: i64) -> Option<Rule> {
    Some(Rule { max, window_secs })
}

/// Starts from no limit anywhere, so a test sets exactly the ones it is about.
fn limits_only(server: &TestServer, set: &[(Entry, Scope, Option<Rule>)]) {
    let limiter = &server.state().entry_limiter;
    for entry in [
        Entry::Signup,
        Entry::Resubmit,
        Entry::AppLogin,
        Entry::ConsoleLogin,
    ] {
        for scope in [Scope::Ip, Scope::LoginId, Scope::All] {
            limiter.set_rule(entry, scope, None);
        }
    }
    for (entry, scope, r) in set {
        limiter.set_rule(*entry, *scope, *r);
    }
    limiter.set_enabled(true);
}

async fn signup_body(server: &TestServer, login_id: &str) -> Value {
    let form: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    json!({
        "loginId": login_id,
        "password": "ApplicantStrongPass!99",
        "name": "Applicant",
        "email": "applicant@corp.example.com",
        "phone": "+82 10-1234-5678",
        "purpose": "Internal tooling development work",
        "termsVersion": form.terms_version,
    })
}

async fn signup_from(server: &TestServer, ip: &str, login_id: &str) -> TestResponse {
    let body = signup_body(server, login_id).await;
    server
        .client()
        .post_json_with_headers(SIGNUP, &body, &from(ip))
        .await
}

fn retry_after(resp: &TestResponse) -> u64 {
    resp.headers
        .get("retry-after")
        .expect("Retry-After on a 429")
        .to_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn login_from(client: &TestClient, path: &str, ip: &str, id: &str, pw: &str) -> TestResponse {
    client
        .post_json_with_headers(path, &json!({ "loginId": id, "password": pw }), &from(ip))
        .await
}

#[tokio::test]
async fn test_entry_001_signup_is_counted_per_address_and_opens_again_with_time() {
    let w = world().await;
    limits_only(&w.server, &[(Entry::Signup, Scope::Ip, rule(3, 600))]);

    for n in 0..3 {
        let resp = signup_from(&w.server, "198.51.100.1", &format!("applicant.{n}")).await;
        assert_eq!(resp.status, StatusCode::ACCEPTED, "{n}");
    }
    let limited = refused(
        signup_from(&w.server, "198.51.100.1", "applicant.3").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert!(!limited.message.is_empty());
    // Another address is not affected.
    assert_eq!(
        signup_from(&w.server, "198.51.100.2", "applicant.4")
            .await
            .status,
        StatusCode::ACCEPTED
    );
    // The wait is told, and it is honest: after it the address is let in again.
    let again = signup_from(&w.server, "198.51.100.1", "applicant.5").await;
    let wait = retry_after(&again);
    assert!((1..=600).contains(&wait));
    w.server.clock.advance(wait as i64 - 1);
    assert_eq!(
        signup_from(&w.server, "198.51.100.1", "applicant.5")
            .await
            .status,
        StatusCode::TOO_MANY_REQUESTS
    );
    w.server.clock.advance(1);
    assert_eq!(
        signup_from(&w.server, "198.51.100.1", "applicant.5")
            .await
            .status,
        StatusCode::ACCEPTED
    );
}

#[tokio::test]
async fn test_entry_002_a_forged_forwarding_header_does_not_buy_a_new_allowance() {
    let w = world().await;
    limits_only(&w.server, &[(Entry::Signup, Scope::Ip, rule(2, 600))]);
    // Nobody is a trusted proxy: the header is not read, so the one real peer is counted.
    w.server.state().set_trusted_proxies(TrustedProxies::none());
    for n in 0..2 {
        let resp = signup_from(&w.server, &format!("203.0.113.{n}"), &format!("forged.{n}")).await;
        assert_eq!(resp.status, StatusCode::ACCEPTED);
    }
    refused(
        signup_from(&w.server, "203.0.113.99", "forged.9").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
}

#[tokio::test]
async fn test_entry_003_the_answer_does_not_tell_whether_the_login_id_exists() {
    let w = world().await;
    limits_only(&w.server, &[(Entry::Signup, Scope::LoginId, rule(2, 3600))]);

    // "alice.dev" is an approved account, "nobody.here" is not an account at all.
    let mut seen = Vec::new();
    for id in ["alice.dev", "nobody.here"] {
        for n in 0..2 {
            // A different address each time, so only the ID is what is counted.
            let resp = signup_from(&w.server, &format!("198.51.100.{n}"), id).await;
            assert_ne!(resp.status, StatusCode::TOO_MANY_REQUESTS, "{id} {n}");
        }
        let resp = signup_from(&w.server, "198.51.100.77", id).await;
        let err = refused(resp, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
        seen.push((err.code, err.message, err.details));
    }
    assert_eq!(seen[0].0, seen[1].0);
    assert_eq!(seen[0].1, seen[1].1);
    // Upper case and spaces are the same ID.
    refused(
        signup_from(&w.server, "198.51.100.78", " NOBODY.HERE ").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
}

#[tokio::test]
async fn test_entry_004_the_limit_over_all_callers_is_audited_once_without_values() {
    let w = world().await;
    limits_only(&w.server, &[(Entry::Signup, Scope::All, rule(2, 3600))]);
    for n in 0..2 {
        assert_eq!(
            signup_from(&w.server, &format!("198.51.100.{n}"), &format!("busy.{n}"))
                .await
                .status,
            StatusCode::ACCEPTED
        );
    }
    for n in 2..6 {
        refused(
            signup_from(&w.server, &format!("198.51.100.{n}"), &format!("busy.{n}")).await,
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
        );
    }
    let rows: Vec<(String, Option<String>, String, Option<String>)> = sqlx::query_as(
        "SELECT action, target_id, result, metadata_json FROM audit_logs WHERE action = 'entry.limit_reached'",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "one entry however many were refused");
    assert_eq!(rows[0].1.as_deref(), Some("signup"));
    assert_eq!(rows[0].2, "DENIED");
    let meta = rows[0].3.clone().unwrap_or_default();
    assert!(!meta.contains("busy") && !meta.contains("198.51"), "{meta}");

    // After the window it opens, trips again, and that is one more entry.
    w.server.clock.advance(3601);
    for n in 10..12 {
        assert_eq!(
            signup_from(&w.server, "198.51.100.1", &format!("busy.{n}"))
                .await
                .status,
            StatusCode::ACCEPTED
        );
    }
    refused(
        signup_from(&w.server, "198.51.100.1", "busy.13").await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs WHERE action = 'entry.limit_reached'")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn test_entry_005_sign_ins_count_failures_only_and_refuse_before_checking_the_password() {
    let w = world().await;
    limits_only(
        &w.server,
        &[
            (Entry::AppLogin, Scope::Ip, rule(3, 600)),
            (Entry::ConsoleLogin, Scope::Ip, rule(3, 600)),
        ],
    );
    let anon = w.server.client();
    for (path, id, pw) in [
        (APP_LOGIN, "alice.dev", ALICE_PASSWORD),
        (CONSOLE_LOGIN, "sysadmin", ADMIN_PASSWORD),
    ] {
        // Correct sign-ins do not use up anything, however many there are.
        for _ in 0..6 {
            assert_eq!(
                login_from(&anon, path, "198.51.100.5", id, pw).await.status,
                StatusCode::OK,
                "{path}"
            );
        }
        // Wrong passwords do, whether the ID exists or not.
        for who in [id, "no.such.user", id] {
            refused(
                login_from(&anon, path, "198.51.100.5", who, "wrong-password-1").await,
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
            );
        }
        // From now on this address is refused, even with the right password.
        let resp = login_from(&anon, path, "198.51.100.5", id, pw).await;
        refused(resp, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
        // Other addresses sign in normally: the account itself is not locked by this limit, so
        // nobody can keep an administrator out by typing wrong passwords from elsewhere.
        assert_eq!(
            login_from(&anon, path, "198.51.100.6", id, pw).await.status,
            StatusCode::OK
        );
    }
    // The failures leave the window and the address works again.
    w.server.clock.advance(601);
    assert_eq!(
        login_from(
            &anon,
            CONSOLE_LOGIN,
            "198.51.100.5",
            "sysadmin",
            ADMIN_PASSWORD
        )
        .await
        .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn test_entry_006_resubmission_has_its_own_limits() {
    let w = world().await;
    limits_only(
        &w.server,
        &[
            (Entry::Resubmit, Scope::Ip, rule(2, 600)),
            (Entry::Signup, Scope::Ip, rule(1, 600)),
        ],
    );
    let body = json!({
        "loginId": "alice.dev",
        "currentPassword": "wrong-password-1",
        "name": "Alice",
        "purpose": "Internal tooling development work",
        "termsVersion": "x",
    });
    let anon = w.server.client();
    for _ in 0..2 {
        let resp = anon
            .post_json_with_headers(RESUBMIT, &body, &from("198.51.100.9"))
            .await;
        assert_ne!(resp.status, StatusCode::TOO_MANY_REQUESTS);
    }
    refused(
        anon.post_json_with_headers(RESUBMIT, &body, &from("198.51.100.9"))
            .await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    // Signup from the same address was counted separately and still has its own allowance.
    assert_eq!(
        signup_from(&w.server, "198.51.100.9", "fresh.one")
            .await
            .status,
        StatusCode::ACCEPTED
    );
}

#[tokio::test]
async fn test_entry_007_server_info_shows_how_addresses_are_read() {
    let w = world().await;
    let status: AdminSystemStatusResponse = expect(
        w.admin.get("/admin/api/system/status").await,
        StatusCode::OK,
    )
    .json();
    assert!(status.trusted_proxies.contains(&"127.0.0.0/8".to_owned()));
    assert!(!status.forwarded_header_ignored);

    // A header from a sender that is not trusted is ignored, and the page says so.
    w.server.state().set_trusted_proxies(TrustedProxies::none());
    let _ = signup_from(&w.server, "198.51.100.1", "who.knows").await;
    let status: AdminSystemStatusResponse = expect(
        w.admin.get("/admin/api/system/status").await,
        StatusCode::OK,
    )
    .json();
    assert!(status.trusted_proxies.is_empty());
    assert!(status.forwarded_header_ignored);
}
