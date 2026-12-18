//! `설정 > 연동` mail (SMTP) connection (issue #93, ADR-0051): who may change it, validation, the
//! sealed password that never comes back, the test send and what it changes, and the audit trail
//! (`TEST-MAIL-001` to `TEST-MAIL-006`).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::two_factor_fixtures::*;
use synapse_lab_contract_tests::{TestClient, TestResponse};

const MAIL: &str = "/admin/api/settings/mail";
const MAIL_TEST: &str = "/admin/api/settings/mail/test";

/// A one-connection-at-a-time SMTP server that accepts any message and keeps what it was sent, so
/// a test can check what reached it. Returns the port and the received lines.
fn fake_smtp(accept: bool) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut out = stream.try_clone().unwrap();
            let mut input = BufReader::new(stream);
            let _ = out.write_all(b"220 fake ESMTP\r\n");
            let mut in_data = false;
            let mut line = String::new();
            loop {
                line.clear();
                if input.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let text = line.trim_end().to_owned();
                log.lock().unwrap().push(text.clone());
                if in_data {
                    if text == "." {
                        in_data = false;
                        let _ = out.write_all(b"250 queued\r\n");
                    }
                    continue;
                }
                let upper = text.to_ascii_uppercase();
                let reply: &[u8] = if upper.starts_with("EHLO") || upper.starts_with("HELO") {
                    b"250 fake\r\n"
                } else if upper.starts_with("MAIL FROM") {
                    b"250 ok\r\n"
                } else if upper.starts_with("RCPT TO") {
                    if accept {
                        b"250 ok\r\n"
                    } else {
                        b"550 no such user\r\n"
                    }
                } else if upper == "DATA" {
                    in_data = true;
                    b"354 go ahead\r\n"
                } else if upper == "QUIT" {
                    let _ = out.write_all(b"221 bye\r\n");
                    break;
                } else {
                    b"250 ok\r\n"
                };
                let _ = out.write_all(reply);
            }
        }
    });
    (port, seen)
}

fn save_body(version: i64, port: i64) -> Value {
    json!({
        "version": version,
        "host": "127.0.0.1",
        "port": port,
        "security": "NONE",
        "fromAddress": "noreply@corp.example",
        "fromName": "Synapse Lab",
        "reason": "First setup"
    })
}

fn text(resp: &TestResponse) -> String {
    String::from_utf8_lossy(&resp.body).into_owned()
}

async fn get(admin: &TestClient) -> AdminMailSettingsDto {
    expect(admin.get(MAIL).await, StatusCode::OK).json()
}

#[tokio::test]
async fn test_mail_001_only_system_administrators_read_or_change_it() {
    let w = world().await;
    refused(
        w.alice.get(MAIL).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    grant_role(&w.admin, &w.bob_id, ApiAdminRole::UserAdmin).await;
    let user_admin = console_login(&w.server, "bob.dev", BOB_PASSWORD).await;
    refused(
        user_admin.get(MAIL).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    reauth_with(&user_admin, BOB_PASSWORD).await;
    refused(
        user_admin.put_json(MAIL, &save_body(0, 25)).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    refused(
        user_admin
            .post_json(MAIL_TEST, &json!({ "version": 0, "to": "a@corp.example" }))
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    // Nothing was saved.
    let s = get(&w.admin).await;
    assert!(!s.configured && !s.available && s.version == 0);
}

#[tokio::test]
async fn test_mail_002_saving_needs_reauth_a_reason_and_the_current_version() {
    let w = world().await;
    w.server.clock.advance(301);
    refused(
        w.admin.put_json(MAIL, &save_body(0, 25)).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;

    let mut no_reason = save_body(0, 25);
    no_reason["reason"] = json!("  ");
    refused(
        w.admin.put_json(MAIL, &no_reason).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin.put_json(MAIL, &save_body(5, 25)).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );

    let saved: AdminMailSettingsDto = expect(
        w.admin.put_json(MAIL, &save_body(0, 25)).await,
        StatusCode::OK,
    )
    .json();
    assert!(saved.configured && !saved.available && saved.version == 1);
    assert_eq!(saved.host.as_deref(), Some("127.0.0.1"));
    assert_eq!(saved.security.as_deref(), Some("NONE"));
    assert_eq!(saved.from_name.as_deref(), Some("Synapse Lab"));
    assert!(!saved.has_password);
    // A second save with the old version is refused.
    refused(
        w.admin.put_json(MAIL, &save_body(0, 26)).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
}

#[tokio::test]
async fn test_mail_003_each_field_is_checked() {
    let w = world().await;
    let cases: Vec<(&str, Value)> = vec![
        ("host", json!("mail corp")),
        ("host", json!("")),
        ("port", json!(0)),
        ("port", json!(70000)),
        ("security", json!("SSL")),
        ("fromAddress", json!("not-an-address")),
        ("fromAddress", json!("a@corp.example\r\nBcc: x@y.z")),
        ("fromName", json!("x\r\nBcc: x@y.z")),
        (
            "caPem",
            json!("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----"),
        ),
        ("caPem", json!("hello")),
    ];
    for (field, value) in cases {
        let mut body = save_body(0, 25);
        body[field] = value.clone();
        let err = refused(
            w.admin.put_json(MAIL, &body).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
        assert_eq!(
            err.details.as_ref().and_then(|d| d["field"].as_str()),
            Some(field),
            "{field} = {value}"
        );
    }
    // A password is never sent over an unencrypted connection, and needs a username.
    let mut plain_auth = save_body(0, 25);
    plain_auth["username"] = json!("mailer");
    plain_auth["password"] = json!("s3cret-value");
    let err = refused(
        w.admin.put_json(MAIL, &plain_auth).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(err.details.unwrap()["field"], "security");
    let mut no_user = save_body(0, 25);
    no_user["password"] = json!("s3cret-value");
    let err = refused(
        w.admin.put_json(MAIL, &no_user).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(err.details.unwrap()["field"], "password");
    let mut no_password = save_body(0, 25);
    no_password["security"] = json!("STARTTLS");
    no_password["username"] = json!("mailer");
    let err = refused(
        w.admin.put_json(MAIL, &no_password).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(err.details.unwrap()["field"], "password");
    assert!(!get(&w.admin).await.configured);
}

#[tokio::test]
async fn test_mail_004_the_password_is_sealed_kept_replaced_and_never_returned() {
    let w = world().await;
    let secret = "very-secret-smtp-pw";
    let mut body = save_body(0, 587);
    body["security"] = json!("STARTTLS");
    body["username"] = json!("mailer");
    body["password"] = json!(secret);
    let resp = expect(w.admin.put_json(MAIL, &body).await, StatusCode::OK);
    assert!(!text(&resp).contains(secret));
    let saved: AdminMailSettingsDto = resp.json();
    assert!(saved.has_password && saved.username.as_deref() == Some("mailer"));
    assert!(!text(&expect(w.admin.get(MAIL).await, StatusCode::OK)).contains(secret));

    // Stored sealed, not as text.
    let sealed: String =
        sqlx::query_scalar("SELECT password_sealed FROM mail_settings WHERE id = 1")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert!(!sealed.contains(secret));

    // Leaving the password out keeps it; the sealed value is untouched.
    let mut keep = body.clone();
    keep["version"] = json!(1);
    keep["port"] = json!(2587);
    keep.as_object_mut().unwrap().remove("password");
    keep["reason"] = json!("Port moved");
    let kept: AdminMailSettingsDto =
        expect(w.admin.put_json(MAIL, &keep).await, StatusCode::OK).json();
    assert!(kept.has_password && kept.port == Some(2587));
    let after: String =
        sqlx::query_scalar("SELECT password_sealed FROM mail_settings WHERE id = 1")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(after, sealed);

    // Replacing it seals a new value; dropping the username drops the password.
    let mut replace = keep.clone();
    replace["version"] = json!(2);
    replace["password"] = json!("another-secret-pw");
    replace["reason"] = json!("Rotated");
    expect(w.admin.put_json(MAIL, &replace).await, StatusCode::OK);
    let replaced: String =
        sqlx::query_scalar("SELECT password_sealed FROM mail_settings WHERE id = 1")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_ne!(replaced, sealed);
    let mut anonymous = save_body(3, 25);
    anonymous["reason"] = json!("Moved to the internal relay");
    let off: AdminMailSettingsDto =
        expect(w.admin.put_json(MAIL, &anonymous).await, StatusCode::OK).json();
    assert!(!off.has_password && off.username.is_none());

    // The audit trail holds field names and reasons, never a value.
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_logs WHERE action LIKE 'settings.mail_%' ORDER BY rowid",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    for row in &rows {
        for forbidden in [
            secret,
            "another-secret-pw",
            "127.0.0.1",
            "mailer",
            "corp.example",
        ] {
            assert!(!row.contains(forbidden), "{row}");
        }
    }
    assert!(rows[0].contains("First setup") && rows[0].contains("password"));
}

#[tokio::test]
async fn test_mail_005_a_test_send_marks_only_the_tested_settings_as_available() {
    let w = world().await;
    let (port, seen) = fake_smtp(true);
    expect(
        w.admin.put_json(MAIL, &save_body(0, i64::from(port))).await,
        StatusCode::OK,
    );

    // The recipient must be one address; a stale version is refused.
    refused(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 1, "to": "a@corp.example, b@corp.example" }),
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    refused(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 0, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );

    let result: AdminMailTestResponse = expect(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 1, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(result.ok && result.failure.is_none());
    assert!(result.settings.available && result.settings.tested_at.is_some());
    assert!(get(&w.admin).await.available);
    {
        let lines = seen.lock().unwrap();
        assert!(lines
            .iter()
            .any(|l| l.eq_ignore_ascii_case("RCPT TO:<admin@corp.example>")));
        assert!(lines
            .iter()
            .any(|l| l.contains("MAIL FROM:<noreply@corp.example>")));
    }

    // A second test straight away is spaced out.
    refused(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 1, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );

    // Any change clears the mark; the next test sets it again.
    let mut change = save_body(1, i64::from(port));
    change["reason"] = json!("Display name");
    change["fromName"] = json!("Console");
    let changed: AdminMailSettingsDto =
        expect(w.admin.put_json(MAIL, &change).await, StatusCode::OK).json();
    assert!(!changed.available && changed.tested_at.is_none());

    // The audit trail holds the result, never the recipient.
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT result, COALESCE(metadata_json, '') FROM audit_logs WHERE action = 'settings.mail_test'",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "SUCCESS");
    assert!(!rows[0].1.contains("corp.example"));
}

#[tokio::test]
async fn test_mail_006_a_failed_test_reports_a_fixed_code_and_changes_nothing() {
    let w = world().await;
    // Nothing is saved yet.
    refused(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 0, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::CONFLICT,
        "mail_not_configured",
    );

    // A port nobody listens on.
    let closed = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    expect(
        w.admin
            .put_json(MAIL, &save_body(0, i64::from(closed)))
            .await,
        StatusCode::OK,
    );
    let refused_connection: AdminMailTestResponse = expect(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 1, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(!refused_connection.ok);
    assert_eq!(
        refused_connection.failure.as_deref(),
        Some("connect_failed")
    );
    assert!(!refused_connection.settings.available);

    // A server that refuses the recipient.
    w.server.clock.advance(11);
    let (port, _seen) = fake_smtp(false);
    let mut change = save_body(1, i64::from(port));
    change["reason"] = json!("Other host");
    expect(w.admin.put_json(MAIL, &change).await, StatusCode::OK);
    let rejected: AdminMailTestResponse = expect(
        w.admin
            .post_json(
                MAIL_TEST,
                &json!({ "version": 2, "to": "admin@corp.example" }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(!rejected.ok);
    assert_eq!(rejected.failure.as_deref(), Some("rejected"));
    assert!(!get(&w.admin).await.available);
    let results: Vec<String> = sqlx::query_scalar(
        "SELECT result FROM audit_logs WHERE action = 'settings.mail_test' ORDER BY rowid",
    )
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(results, ["FAILURE", "FAILURE"]);
}

#[tokio::test]
async fn test_mail_007_deleting_clears_everything_and_the_version_keeps_counting() {
    let w = world().await;
    let mut body = save_body(0, 587);
    body["security"] = json!("STARTTLS");
    body["username"] = json!("mailer");
    body["password"] = json!("delete-me-secret");
    expect(w.admin.put_json(MAIL, &body).await, StatusCode::OK);

    refused(
        w.admin
            .delete_json(MAIL, &json!({ "version": 9, "reason": "Retired" }))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    refused(
        w.admin
            .delete_json(MAIL, &json!({ "version": 1, "reason": "" }))
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    let gone: AdminMailSettingsDto = expect(
        w.admin
            .delete_json(MAIL, &json!({ "version": 1, "reason": "Retired" }))
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(!gone.configured && !gone.has_password && gone.version == 2);
    let (sealed,): (Option<String>,) =
        sqlx::query_as("SELECT password_sealed FROM mail_settings WHERE id = 1")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert!(sealed.is_none());
    // Nothing left to delete, and a re-creation continues from version 2.
    refused(
        w.admin
            .delete_json(MAIL, &json!({ "version": 2, "reason": "Again" }))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    refused(
        w.admin.put_json(MAIL, &save_body(0, 25)).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    let again: AdminMailSettingsDto = expect(
        w.admin.put_json(MAIL, &save_body(2, 25)).await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(again.version, 3);
}
