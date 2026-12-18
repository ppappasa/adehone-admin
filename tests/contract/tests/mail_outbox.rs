//! The queue every outgoing message goes through and the task that sends from it (issue #93,
//! ADR-0054): what a pass does, retries, the facts a finished row keeps, the send limits, the
//! task itself and the summary on the settings screen (`TEST-MAILQ-001` to `TEST-MAILQ-007`).

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::fake_smtp::{fake_smtp, received_messages, six_digit_code};
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::TestClient;
use synapse_lab_domain::Clock;

const ACCOUNT: &str = "/admin/api/auth/account";
const REQUEST: &str = "/admin/api/auth/account/email-verification";
const MAIL: &str = "/admin/api/settings/mail";
const MAIL_TEST: &str = "/admin/api/settings/mail/test";

type Seen = Arc<Mutex<Vec<String>>>;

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

/// Points the saved connection at another port without touching its test mark, as if the mail
/// server had changed or gone away after the connection was tested.
async fn move_mail_server(w: &World, port: u16) {
    sqlx::query("UPDATE mail_settings SET port = ? WHERE id = 1")
        .bind(i64::from(port))
        .execute(&w.server.db)
        .await
        .unwrap();
}

fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn alice(w: &World) -> TestClient {
    console_login(&w.server, "alice.dev", ALICE_PASSWORD).await
}

async fn ask(client: &TestClient) {
    expect(
        client.post_json(REQUEST, &json!({})).await,
        StatusCode::ACCEPTED,
    );
}

/// `(status, attempts, failure, sealed message present, finished)` of the only row.
async fn only_row(w: &World) -> (String, i64, Option<String>, bool, bool) {
    let row: (String, i64, Option<String>, Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT status, attempts, failure, message_sealed, finished_at FROM mail_outbox",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    (row.0, row.1, row.2, row.3.is_some(), row.4.is_some())
}

#[tokio::test]
async fn test_mailq_001_a_pass_sends_the_message_and_the_finished_row_keeps_only_facts() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice(&w).await;
    ask(&alice).await;
    assert_eq!(only_row(&w).await, ("QUEUED".into(), 0, None, true, false));
    assert!(received_messages(&seen).is_empty());

    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(only_row(&w).await, ("SENT".into(), 1, None, false, true));
    let messages = received_messages(&seen);
    assert_eq!(messages.len(), 1);
    assert!(six_digit_code(&messages[0]).is_some());
    assert!(messages[0].contains("10 minutes") && messages[0].contains("10분"));
    // Nothing is due any more.
    assert_eq!(w.server.run_mail_outbox().await, 0);
    assert_eq!(received_messages(&seen).len(), 1);
}

#[tokio::test]
async fn test_mailq_002_a_failed_try_waits_longer_each_time_and_a_late_message_is_dropped() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice(&w).await;
    move_mail_server(&w, closed_port()).await;
    ask(&alice).await;

    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(
        only_row(&w).await,
        (
            "QUEUED".into(),
            1,
            Some("connect_failed".into()),
            true,
            false
        )
    );
    // Not due yet: 30 seconds.
    w.server.clock.advance(29);
    assert_eq!(w.server.run_mail_outbox().await, 0);
    w.server.clock.advance(1);
    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(only_row(&w).await.1, 2);
    // Then 120 seconds.
    w.server.clock.advance(119);
    assert_eq!(w.server.run_mail_outbox().await, 0);
    w.server.clock.advance(1);
    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(only_row(&w).await.1, 3);
    // The next wait is ten minutes, longer than the code lives: it is dropped, never sent late.
    w.server.clock.advance(601);
    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(
        only_row(&w).await,
        ("FAILED".into(), 4, Some("expired".into()), false, true)
    );
    assert!(received_messages(&seen).is_empty());
    let pending_after = account_pending(&alice).await;
    assert!(pending_after.is_none(), "the code itself has run out too");
}

async fn account_pending(client: &TestClient) -> Option<EmailVerificationPendingDto> {
    expect(client.get(ACCOUNT).await, StatusCode::OK)
        .json::<AdminAccountResponse>()
        .email_verification
        .pending
}

#[tokio::test]
async fn test_mailq_003_a_refused_recipient_fails_at_once_and_the_account_screen_says_so() {
    let w = world().await;
    mail_ready(&w).await;
    let alice = alice(&w).await;
    let (port, _refusing) = fake_smtp(false);
    move_mail_server(&w, port).await;
    ask(&alice).await;
    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(
        only_row(&w).await,
        ("FAILED".into(), 1, Some("rejected".into()), false, true)
    );
    assert_eq!(account_pending(&alice).await.unwrap().delivery, "FAILED");
    // It is not tried again.
    w.server.clock.advance(3_000);
    assert_eq!(w.server.run_mail_outbox().await, 0);
}

#[tokio::test]
async fn test_mailq_004_a_message_waits_no_longer_than_its_code_and_needs_a_connection() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice(&w).await;
    ask(&alice).await;
    w.server.clock.advance(601);
    assert_eq!(w.server.run_mail_outbox().await, 1);
    assert_eq!(
        only_row(&w).await,
        ("FAILED".into(), 1, Some("expired".into()), false, true)
    );
    assert!(received_messages(&seen).is_empty());

    // The connection is removed while a message waits.
    ask(&alice).await;
    reauth(&w.admin).await;
    let current: AdminMailSettingsDto = expect(w.admin.get(MAIL).await, StatusCode::OK).json();
    expect(
        w.admin
            .delete_json(
                MAIL,
                &json!({ "version": current.version, "reason": "Moving mail" }),
            )
            .await,
        StatusCode::OK,
    );
    assert_eq!(w.server.run_mail_outbox().await, 1);
    let failure: Option<String> = sqlx::query_scalar(
        "SELECT failure FROM mail_outbox WHERE status = 'FAILED' ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(failure.as_deref(), Some("not_configured"));
}

#[tokio::test]
async fn test_mailq_005_sends_are_limited_per_account_per_address_and_overall() {
    let w = world().await;
    mail_ready(&w).await;
    let alice = alice(&w).await;
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;

    // Five a day for one account.
    for _ in 0..5 {
        ask(&alice).await;
        w.server.clock.advance(61);
    }
    let err = refused(
        alice.post_json(REQUEST, &json!({})).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    let wait = err.details.unwrap()["retryAfterSeconds"].as_u64().unwrap();
    assert!(wait > 80_000 && wait <= 86_400, "{wait}");

    // Bob has asked for nothing, but the address is the same one, with five sends today.
    refused(
        bob.post_json(REQUEST, &json!({})).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    // A day after the oldest, the window has moved on.
    w.server.clock.advance(86_400);
    // (The console sessions ended with the idle time.)
    let alice = self::alice(&w).await;
    let bob = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    ask(&alice).await;
    ask(&bob).await;

    // Everything together: 500 a day, whoever asks.
    let now = w.server.clock.now_unix();
    for i in 0..500 {
        sqlx::query(
            r#"INSERT INTO mail_outbox
               (id, kind, recipient_mac, status, next_attempt_at, expires_at, created_at, finished_at)
               VALUES (?, 'EMAIL_VERIFICATION', ?, 'SENT', ?, ?, ?, ?)"#,
        )
        .bind(format!("mob_fill_{i}"))
        .bind(format!("fill{i}"))
        .bind(now)
        .bind(now)
        .bind(now)
        .bind(now)
        .execute(&w.server.db)
        .await
        .unwrap();
    }
    w.server.clock.advance(61);
    refused(
        bob.post_json(REQUEST, &json!({})).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
}

#[tokio::test]
async fn test_mailq_006_the_task_sends_on_its_own_when_a_message_is_queued() {
    let w = world().await;
    let seen = mail_ready(&w).await;
    let alice = alice(&w).await;
    let task = synapse_lab_api::mail_outbox::spawn(w.server.state().clone());
    ask(&alice).await;
    let mut arrived = false;
    for _ in 0..100 {
        if !received_messages(&seen).is_empty() {
            arrived = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    task.abort();
    assert!(arrived, "the task woke up and sent the message");
    for _ in 0..100 {
        if only_row(&w).await.0 == "SENT" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the row was never marked sent");
}

#[tokio::test]
async fn test_mailq_007_the_settings_screen_shows_counts_and_the_last_failure_only() {
    let w = world().await;
    mail_ready(&w).await;
    let empty: AdminMailSettingsDto = expect(w.admin.get(MAIL).await, StatusCode::OK).json();
    assert_eq!(
        (
            empty.outbox.queued,
            empty.outbox.sent_last_24_hours,
            empty.outbox.failed_last_24_hours
        ),
        (0, 0, 0)
    );
    assert!(empty.outbox.last_failure.is_none());

    let alice = alice(&w).await;
    ask(&alice).await;
    let queued: AdminMailSettingsDto = expect(w.admin.get(MAIL).await, StatusCode::OK).json();
    assert_eq!(queued.outbox.queued, 1);
    w.server.run_mail_outbox().await;
    w.server.clock.advance(61);

    let (port, _refusing) = fake_smtp(false);
    move_mail_server(&w, port).await;
    ask(&alice).await;
    w.server.run_mail_outbox().await;

    let text =
        String::from_utf8_lossy(&expect(w.admin.get(MAIL).await, StatusCode::OK).body).into_owned();
    let summary: AdminMailSettingsDto = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (
            summary.outbox.queued,
            summary.outbox.sent_last_24_hours,
            summary.outbox.failed_last_24_hours
        ),
        (0, 1, 1)
    );
    assert_eq!(summary.outbox.last_failure.as_deref(), Some("rejected"));
    assert!(!text.contains("applicant@example.com"));

    // Facts are kept for a month and then swept; nothing else is touched.
    w.server.clock.advance(31 * 86_400);
    synapse_lab_api::mail_outbox::sweep(w.server.state())
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_outbox")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
