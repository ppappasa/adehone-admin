//! Proof that an account's email address is its holder's, by a code mailed to it (issue #93,
//! ADR-0054): who may ask, the code's life and tries, what drops the mark, and that neither the
//! address nor the code is ever kept in the clear (`TEST-VERIFY-001` to `TEST-VERIFY-006`).

use std::sync::{Arc, Mutex};

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::fake_smtp::{fake_smtp, received_messages, six_digit_code};
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::TestClient;

const ACCOUNT: &str = "/admin/api/auth/account";
const REQUEST: &str = "/admin/api/auth/account/email-verification";
const CONFIRM: &str = "/admin/api/auth/account/email-verification/confirm";
const MAIL: &str = "/admin/api/settings/mail";
const MAIL_TEST: &str = "/admin/api/settings/mail/test";
/// The address every account of the shared fixtures signed up with.
const ADDRESS: &str = "applicant@example.com";

type Seen = Arc<Mutex<Vec<String>>>;

/// Sets the mail connection up against a fake server and passes its test send, so the connection
/// counts as available. The test message is forgotten, so a test sees only what it causes.
async fn mail_ready(w: &World) -> Seen {
    let (port, seen) = fake_smtp(true);
    reauth(&w.admin).await;
    expect(
        w.admin
            .put_json(
                MAIL,
                &json!({
                    "version": 0, "host": "127.0.0.1", "port": port, "security": "NONE",
                    "fromAddress": "noreply@corp.example", "reason": "First setup"
                }),
            )
            .await,
        StatusCode::OK,
    );
    let tested: AdminMailTestResponse = expect(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 1, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(tested.ok);
    seen.lock().unwrap().clear();
    seen
}

async fn account(client: &TestClient) -> AdminAccountResponse {
    expect(client.get(ACCOUNT).await, StatusCode::OK).json()
}

async fn alice_console(w: &World) -> TestClient {
    console_login(&w.server, "alice.dev", ALICE_PASSWORD).await
}

/// Asks for a code, lets the queue send it and returns the code that reached the mail server.
async fn mailed_code(w: &World, client: &TestClient, seen: &Seen) -> String {
    let before = received_messages(seen).len();
    expect(
        client.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );
    assert_eq!(w.server.run_mail_outbox().await, 1);
    let messages = received_messages(seen);
    assert_eq!(messages.len(), before + 1, "one message reached the server");
    six_digit_code(messages.last().unwrap()).expect("a six-digit code in the mail")
}

fn wrong(code: &str) -> String {
    format!("{:06}", (code.parse::<u32>().unwrap() + 1) % 1_000_000)
}

#[tokio::test]
async fn test_verify_001_asking_needs_usable_mail_an_address_and_an_unproven_one() {
    let w = world().await;
    let alice = alice_console(&w).await;
    let a = account(&alice).await;
    assert!(!a.email_verification.verified && !a.email_verification.available);
    assert!(a.email_verification.pending.is_none());
    refused(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::CONFLICT,
        "mail_unavailable",
    );

    let seen = mail_ready(&w).await;
    assert!(account(&alice).await.email_verification.available);

    // The bootstrapped administrator has no address at all.
    let admin_account = account(&w.admin).await;
    assert!(!admin_account.email_verification.available);
    refused(
        w.admin.post_json(REQUEST, &json!({})).await,
        StatusCode::CONFLICT,
        "email_not_registered",
    );

    let resp: EmailVerificationRequestResponse = expect(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    )
    .json();
    assert_eq!(resp.resend_after_seconds, 60);
    // The answer comes before anything is sent: the code is only queued.
    assert!(received_messages(&seen).is_empty());
    let pending = account(&alice).await.email_verification.pending.unwrap();
    assert_eq!(pending.delivery, "QUEUED");
    assert_eq!(pending.resend_after_seconds, 60);

    w.server.run_mail_outbox().await;
    let pending = account(&alice).await.email_verification.pending.unwrap();
    assert_eq!(pending.delivery, "SENT");
    assert_eq!(received_messages(&seen).len(), 1);

    // Another code is refused for a minute, then allowed.
    let err = refused(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    assert!(err.details.unwrap()["retryAfterSeconds"].as_u64().unwrap() <= 60);
    w.server.clock.advance(61);
    expect(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );
}

#[tokio::test]
async fn test_verify_002_the_mailed_code_verifies_the_address_once() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice_console(&w).await;
    let code = mailed_code(&w, &alice, &seen).await;

    let verified: AdminAccountResponse = expect(
        alice
            .post_json(CONFIRM, &json!({ "code": format!(" {code} ") }))
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(verified.email_verification.verified);
    assert!(verified.email_verification.pending.is_none());
    assert_eq!(verified.email.as_deref(), Some(ADDRESS));
    assert!(account(&alice).await.email_verification.verified);

    // The code is used up, and there is nothing left to prove.
    refused(
        alice.post_json(CONFIRM, &json!({ "code": code })).await,
        StatusCode::BAD_REQUEST,
        "verification_code_invalid",
    );
    refused(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::CONFLICT,
        "email_already_verified",
    );
    // Another account's mark is its own: bob, with the same address, is still unproven.
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    assert!(!account(&bob).await.email_verification.verified);
    refused(
        bob.post_json(CONFIRM, &json!({ "code": code })).await,
        StatusCode::BAD_REQUEST,
        "verification_code_invalid",
    );

    let actions: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, result FROM audit_logs WHERE action LIKE 'account.email_%' ORDER BY rowid",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(
        actions,
        [
            (
                "account.email_verification_request".into(),
                "SUCCESS".into()
            ),
            ("account.email_verified".into(), "SUCCESS".into()),
            ("account.email_verification_failed".into(), "FAILURE".into()),
            ("account.email_verification_failed".into(), "FAILURE".into()),
        ]
    );
}

#[tokio::test]
async fn test_verify_003_five_wrong_tries_delete_the_code() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice_console(&w).await;
    let code = mailed_code(&w, &alice, &seen).await;

    // Not six digits is a mistake in the form, not a try.
    for bad in ["12345", "1234567", "abcdef", ""] {
        refused(
            alice.post_json(CONFIRM, &json!({ "code": bad })).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    for left in [4, 3, 2, 1] {
        let err = refused(
            alice
                .post_json(CONFIRM, &json!({ "code": wrong(&code) }))
                .await,
            StatusCode::BAD_REQUEST,
            "verification_code_invalid",
        );
        assert_eq!(err.details.unwrap()["remainingAttempts"], left);
    }
    let last = refused(
        alice
            .post_json(CONFIRM, &json!({ "code": wrong(&code) }))
            .await,
        StatusCode::BAD_REQUEST,
        "verification_code_invalid",
    );
    assert!(last.details.is_none());
    // The right code no longer works: a new one has to be asked for.
    refused(
        alice.post_json(CONFIRM, &json!({ "code": code })).await,
        StatusCode::BAD_REQUEST,
        "verification_code_invalid",
    );
    assert!(!account(&alice).await.email_verification.verified);
    assert!(account(&alice).await.email_verification.pending.is_none());

    w.server.clock.advance(61);
    let fresh = mailed_code(&w, &alice, &seen).await;
    expect(
        alice.post_json(CONFIRM, &json!({ "code": fresh })).await,
        StatusCode::OK,
    );
    assert!(account(&alice).await.email_verification.verified);
}

#[tokio::test]
async fn test_verify_004_a_code_lasts_ten_minutes_and_a_new_one_replaces_it() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice_console(&w).await;

    expect(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );
    w.server.clock.advance(61);
    expect(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );
    assert_eq!(w.server.run_mail_outbox().await, 2);
    let messages = received_messages(&seen);
    let first = six_digit_code(&messages[0]).unwrap();
    let second = six_digit_code(&messages[1]).unwrap();
    assert_ne!(first, second);
    // Only the latest code is alive.
    refused(
        alice.post_json(CONFIRM, &json!({ "code": first })).await,
        StatusCode::BAD_REQUEST,
        "verification_code_invalid",
    );
    // The second code is the right one, but ten minutes after it was asked for it has run out.
    w.server.clock.advance(600);
    refused(
        alice.post_json(CONFIRM, &json!({ "code": second })).await,
        StatusCode::BAD_REQUEST,
        "verification_code_invalid",
    );
    assert!(account(&alice).await.email_verification.pending.is_none());
    assert!(!account(&alice).await.email_verification.verified);
}

#[tokio::test]
async fn test_verify_005_changing_the_address_drops_the_mark_and_any_waiting_code() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice_console(&w).await;
    let code = mailed_code(&w, &alice, &seen).await;
    expect(
        alice.post_json(CONFIRM, &json!({ "code": code })).await,
        StatusCode::OK,
    );

    // The same address in other letters is the same mailbox: the mark stays.
    let upper: AdminAccountResponse = expect(
        alice
            .patch_json(
                ACCOUNT,
                &json!({ "currentPassword": ALICE_PASSWORD, "email": "Applicant@Example.com" }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(upper.email_verification.verified);

    // Another address by the account holder: unproven again, and a code goes to the new one.
    let moved: AdminAccountResponse = expect(
        alice
            .patch_json(
                ACCOUNT,
                &json!({ "currentPassword": ALICE_PASSWORD, "email": "alice@corp.example" }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(!moved.email_verification.verified && moved.email_verification.available);
    w.server.clock.advance(61);
    mailed_code(&w, &alice, &seen).await;
    let recipients: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.to_ascii_uppercase().starts_with("RCPT TO"))
        .cloned()
        .collect();
    assert!(recipients.last().unwrap().contains("alice@corp.example"));

    // A code asked for but not sent yet is dropped when the address changes, and a code sent to
    // the old address cannot prove the new one.
    w.server.clock.advance(61);
    expect(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );
    expect(
        alice
            .patch_json(
                ACCOUNT,
                &json!({ "currentPassword": ALICE_PASSWORD, "email": "second@corp.example" }),
            )
            .await,
        StatusCode::OK,
    )
    .json::<AdminAccountResponse>();
    assert_eq!(
        w.server.run_mail_outbox().await,
        0,
        "nothing is sent to the old address"
    );
    let (status, failure, sealed): (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT status, failure, message_sealed FROM mail_outbox ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(status, "FAILED");
    assert_eq!(failure.as_deref(), Some("account_changed"));
    assert!(sealed.is_none());
    assert!(account(&alice).await.email_verification.pending.is_none());

    // An administrator changing the address drops a mark the same way.
    w.server.clock.advance(61);
    let code = mailed_code(&w, &alice, &seen).await;
    expect(
        alice.post_json(CONFIRM, &json!({ "code": code })).await,
        StatusCode::OK,
    );
    reauth(&w.admin).await;
    let detail: AdminUserDetailResponse = expect(
        w.admin
            .get(&format!("/admin/api/users/{}", w.alice_id))
            .await,
        StatusCode::OK,
    )
    .json();
    expect(
        w.admin
            .patch_json(
                &format!("/admin/api/users/{}", w.alice_id),
                &json!({ "version": detail.version, "email": "third@corp.example" }),
            )
            .await,
        StatusCode::OK,
    );
    assert!(!account(&alice).await.email_verification.verified);
}

#[tokio::test]
async fn test_verify_006_neither_the_address_nor_the_code_is_kept_in_the_clear() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice_console(&w).await;
    expect(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );

    // Waiting in the queue, the message is sealed.
    let queued: String = sqlx::query_scalar("SELECT message_sealed FROM mail_outbox")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert!(!queued.contains(ADDRESS) && !queued.contains("example.com"));
    w.server.run_mail_outbox().await;
    let code = six_digit_code(&received_messages(&seen)[0]).unwrap();
    expect(
        alice
            .post_json(CONFIRM, &json!({ "code": wrong(&code) }))
            .await,
        StatusCode::BAD_REQUEST,
    );
    expect(
        alice.post_json(CONFIRM, &json!({ "code": code })).await,
        StatusCode::OK,
    );

    // After it was sent, nothing of it is left, and no table holds the address or the code.
    let sealed: Option<String> = sqlx::query_scalar("SELECT message_sealed FROM mail_outbox")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert!(sealed.is_none());
    let mut dump = String::new();
    for query in [
        "SELECT id || kind || COALESCE(user_id,'') || recipient_mac || status || COALESCE(failure,'') FROM mail_outbox",
        "SELECT user_id || code_mac || address_mac || COALESCE(outbox_id,'') FROM email_verifications",
        "SELECT COALESCE(email_verified_mac,'') || COALESCE(email_verified_at,'') FROM users",
        "SELECT COALESCE(metadata_json,'') || action FROM audit_logs",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(query).fetch_all(&w.server.db).await.unwrap();
        dump.push_str(&rows.join("\n"));
    }
    for forbidden in [code.as_str(), ADDRESS, "example.com"] {
        assert!(
            !dump.contains(forbidden),
            "{forbidden} found in stored facts"
        );
    }
    // The mark is a keyed hash of the address, not the address.
    let mark: Option<String> =
        sqlx::query_scalar("SELECT email_verified_mac FROM users WHERE id = ?")
            .bind(&w.alice_id)
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    let mark = mark.unwrap();
    assert_eq!(mark.len(), 64);
    assert!(mark.bytes().all(|b| b.is_ascii_hexdigit()));
}
