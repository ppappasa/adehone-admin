//! The queue every outgoing message goes through, and the task that sends from it (issue #93,
//! ADR-0054).
//!
//! A request that needs mail writes one row in its own transaction and returns; a task started with
//! the server sends the rows one at a time through the saved connection ([`crate::mail`]), so the
//! answer never waits for the mail server and its timing cannot tell whether a message was sent.
//! The address and the code are sealed in the row only until it is finished; a finished row keeps
//! facts: the kind, the account, the times, how many tries and one fixed failure code. No address,
//! no text and no mail server answer is ever stored or logged.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqlitePool, Transaction};
use synapse_lab_crypto::{generate_prefixed_id, hmac_sha256_hex};
use tracing::{error, info};
use zeroize::{Zeroize, Zeroizing};

use crate::error::ApiError;
use crate::mail::{self, MailFailure};
use crate::sealed::{open_bytes, seal_bytes};
use crate::state::AppState;

/// Tries for one message, the first one included. After the last failed try the row is `FAILED`.
pub const MAX_ATTEMPTS: i64 = 4;

/// Waits before the second, third and fourth try. A longer outage of the mail server is not
/// worth waiting out: a one-time code is only valid for ten minutes.
const RETRY_DELAYS_SECONDS: [i64; 3] = [30, 120, 600];

/// How long a taken row stays taken. A send is cut off after 30 seconds, so a row still `SENDING`
/// after this was left by a stopped process and may be taken again.
const LEASE_SECONDS: i64 = 120;

/// Messages sent in one pass, so one pass cannot run for long when the queue is full.
const BATCH: usize = 20;

/// How often the task looks at the queue when nothing woke it.
const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Finished rows are deleted after this long (the facts are only for the settings screen).
const KEEP_FINISHED_SECONDS: i64 = 30 * 24 * 3600;

/// Send limits, apart from the entrance limits of ADR-0052: those count requests, these count what
/// the mail server is asked to deliver. Per account, per address (several accounts may share one,
/// ADR-0026) and overall, in the last 24 hours. One place to change them.
pub(crate) const PER_ACCOUNT_DAILY: i64 = 5;
pub(crate) const PER_ADDRESS_DAILY: i64 = 5;
pub(crate) const OVERALL_DAILY: i64 = 500;
const WINDOW_SECONDS: i64 = 24 * 3600;

/// What a message is for. Fixes its subject and text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The code that proves an account's email address (ADR-0054 decision 3).
    EmailVerification,
}

impl Kind {
    fn as_db_str(self) -> &'static str {
        match self {
            Self::EmailVerification => "EMAIL_VERIFICATION",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "EMAIL_VERIFICATION" => Some(Self::EmailVerification),
            _ => None,
        }
    }

    /// Subject and text for `code`. Both languages in one message, since an account has no
    /// language setting.
    fn render(self, code: &str, valid_minutes: i64) -> (String, String) {
        match self {
            Self::EmailVerification => (
                "Synapse Lab Console email verification code / 이메일 인증 코드".to_owned(),
                format!(
                    "Your Synapse Lab Console email verification code is: {code}\n\
                     It is valid for {valid_minutes} minutes. If you did not ask for it, ignore \
                     this message.\n\n\
                     Synapse Lab Console 이메일 인증 코드: {code}\n\
                     {valid_minutes}분 동안 유효합니다. 요청하지 않으셨다면 이 메일을 무시하세요.\n"
                ),
            ),
        }
    }
}

/// What a row seals: where to send and the code to send.
#[derive(Serialize, Deserialize)]
struct Envelope {
    to: String,
    code: String,
}

impl Drop for Envelope {
    fn drop(&mut self) {
        self.to.zeroize();
        self.code.zeroize();
    }
}

/// Keeps the `adehone:v1:` prefix of stored-data labels (ADR-0046).
fn aad(id: &str) -> Vec<u8> {
    format!("adehone:v1:mail-outbox:{id}").into_bytes()
}

/// A keyed hash of the address, to count sends per address without keeping the address. The
/// address is lower-cased first.
pub(crate) fn recipient_mac(state: &AppState, address: &str) -> Result<String, ApiError> {
    hmac_sha256_hex(
        state.hmac_secret.as_ref(),
        &format!(
            "synapse-lab:v1:mail-recipient:{}",
            address.trim().to_lowercase()
        ),
    )
    .map_err(|_| ApiError::internal("hmac mail recipient"))
}

/// One message to queue.
pub(crate) struct NewMessage<'a> {
    pub kind: Kind,
    pub user_id: &'a str,
    pub to: &'a str,
    pub code: &'a str,
    /// Seconds after which the message is no longer worth sending.
    pub ttl_seconds: i64,
}

fn limit_reached(oldest_in_window: Option<i64>, now: i64) -> ApiError {
    let wait = oldest_in_window
        .map(|oldest| oldest + WINDOW_SECONDS - now)
        .unwrap_or(1)
        .max(1);
    ApiError::too_many_attempts(wait as u64)
}

/// Refuses (`429`) when sending to this account, this address or anyone has reached its daily
/// limit. Every queued or finished row counts, a failed one too: asking the mail server costs the
/// same.
pub(crate) async fn check_send_limits_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    recipient_mac: &str,
    now: i64,
) -> Result<(), ApiError> {
    let since = now - WINDOW_SECONDS;
    let by_account = count_since(
        tx,
        "SELECT COUNT(*), MIN(created_at) FROM mail_outbox WHERE created_at > ? AND user_id = ?",
        since,
        Some(user_id),
    )
    .await?;
    let by_address = count_since(
        tx,
        "SELECT COUNT(*), MIN(created_at) FROM mail_outbox WHERE created_at > ? AND recipient_mac = ?",
        since,
        Some(recipient_mac),
    )
    .await?;
    let overall = count_since(
        tx,
        "SELECT COUNT(*), MIN(created_at) FROM mail_outbox WHERE created_at > ?",
        since,
        None,
    )
    .await?;
    for ((count, oldest), cap) in [
        (by_account, PER_ACCOUNT_DAILY),
        (by_address, PER_ADDRESS_DAILY),
        (overall, OVERALL_DAILY),
    ] {
        if count >= cap {
            return Err(limit_reached(oldest, now));
        }
    }
    Ok(())
}

async fn count_since(
    tx: &mut Transaction<'_, Sqlite>,
    sql: &str,
    since: i64,
    key: Option<&str>,
) -> Result<(i64, Option<i64>), ApiError> {
    let mut query = sqlx::query_as::<_, (i64, Option<i64>)>(sql).bind(since);
    if let Some(key) = key {
        query = query.bind(key);
    }
    query
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("count queued mail"))
}

/// Queues one message inside the caller's transaction. The caller has checked the limits and wakes
/// the task after the commit ([`AppState::wake_mail_outbox`]).
pub(crate) async fn enqueue_tx(
    tx: &mut Transaction<'_, Sqlite>,
    state: &AppState,
    message: &NewMessage<'_>,
    now: i64,
) -> Result<String, ApiError> {
    let id = generate_prefixed_id("mob");
    let envelope = Zeroizing::new(
        serde_json::to_vec(&Envelope {
            to: message.to.to_owned(),
            code: message.code.to_owned(),
        })
        .map_err(|_| ApiError::internal("encode mail envelope"))?,
    );
    let sealed = seal_bytes(state, &aad(&id), &envelope)?;
    sqlx::query(
        r#"INSERT INTO mail_outbox
           (id, kind, user_id, recipient_mac, message_sealed, status, attempts, next_attempt_at,
            expires_at, created_at)
           VALUES (?, ?, ?, ?, ?, 'QUEUED', 0, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(message.kind.as_db_str())
    .bind(message.user_id)
    .bind(recipient_mac(state, message.to)?)
    .bind(&sealed)
    .bind(now)
    .bind(now + message.ttl_seconds)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("queue mail"))?;
    Ok(id)
}

/// Drops what an account has waiting: messages not yet sent are finished as `account_changed`
/// without ever being sent, and the code waiting to be entered is deleted. Used when the address
/// changes and when the account is deleted, so a code is never sent to an address the account no
/// longer has.
pub(crate) async fn discard_for_user_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    now: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"UPDATE mail_outbox
           SET status = 'FAILED', message_sealed = NULL, finished_at = ?, failure = 'account_changed'
           WHERE user_id = ? AND status IN ('QUEUED', 'SENDING')"#,
    )
    .bind(now)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("discard queued mail"))?;
    sqlx::query("DELETE FROM email_verifications WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("discard email verification"))?;
    Ok(())
}

/// The state of a queued message as the account holder may see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Delivery {
    Queued,
    Sent,
    Failed,
}

pub(crate) async fn delivery_of(db: &SqlitePool, id: &str) -> Result<Option<Delivery>, ApiError> {
    let status: Option<(String,)> = sqlx::query_as("SELECT status FROM mail_outbox WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(|_| ApiError::internal("read queued mail"))?;
    Ok(status.map(|(s,)| match s.as_str() {
        "SENT" => Delivery::Sent,
        "FAILED" => Delivery::Failed,
        _ => Delivery::Queued,
    }))
}

/// Counts for the connection's settings screen. Facts only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Summary {
    pub queued: i64,
    pub sent_last_24h: i64,
    pub failed_last_24h: i64,
    /// The fixed code of the most recent failure, if any message ever failed.
    pub last_failure: Option<String>,
}

pub(crate) async fn summary(db: &SqlitePool, now: i64) -> Result<Summary, ApiError> {
    let since = now - WINDOW_SECONDS;
    let (queued, sent, failed): (i64, i64, i64) = sqlx::query_as(
        r#"SELECT
             COALESCE(SUM(status IN ('QUEUED', 'SENDING')), 0),
             COALESCE(SUM(status = 'SENT' AND finished_at > ?1), 0),
             COALESCE(SUM(status = 'FAILED' AND finished_at > ?1), 0)
           FROM mail_outbox"#,
    )
    .bind(since)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("summarize mail outbox"))?;
    let last_failure: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT failure FROM mail_outbox WHERE status = 'FAILED' ORDER BY finished_at DESC, id DESC LIMIT 1",
    )
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("read last mail failure"))?;
    Ok(Summary {
        queued,
        sent_last_24h: sent,
        failed_last_24h: failed,
        last_failure: last_failure.and_then(|(f,)| f),
    })
}

/// How long to wait after the `attempts`-th try (1-based) failed.
fn retry_delay(attempts: i64) -> i64 {
    let index = (attempts - 1).clamp(0, RETRY_DELAYS_SECONDS.len() as i64 - 1) as usize;
    RETRY_DELAYS_SECONDS[index]
}

/// A refused recipient will be refused again; everything else may pass on a later try.
fn worth_retrying(failure: MailFailure) -> bool {
    !matches!(failure, MailFailure::Rejected)
}

struct Taken {
    id: String,
    kind: String,
    attempts: i64,
    sealed: Option<String>,
    expires_at: i64,
}

/// Takes the next due row, in one statement so two passes cannot take the same row.
async fn take_next(db: &SqlitePool, now: i64) -> Result<Option<Taken>, ApiError> {
    let row: Option<(String, String, i64, Option<String>, i64)> = sqlx::query_as(
        r#"UPDATE mail_outbox
           SET status = 'SENDING', attempts = attempts + 1, next_attempt_at = ?1
           WHERE id = (SELECT id FROM mail_outbox
                       WHERE status IN ('QUEUED', 'SENDING') AND next_attempt_at <= ?2
                       ORDER BY next_attempt_at, id LIMIT 1)
           RETURNING id, kind, attempts, message_sealed, expires_at"#,
    )
    .bind(now + LEASE_SECONDS)
    .bind(now)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("take queued mail"))?;
    Ok(row.map(|(id, kind, attempts, sealed, expires_at)| Taken {
        id,
        kind,
        attempts,
        sealed,
        expires_at,
    }))
}

async fn finish(
    db: &SqlitePool,
    id: &str,
    status: &str,
    failure: Option<&str>,
    now: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"UPDATE mail_outbox
           SET status = ?, message_sealed = NULL, finished_at = ?, failure = ?
           WHERE id = ?"#,
    )
    .bind(status)
    .bind(now)
    .bind(failure)
    .bind(id)
    .execute(db)
    .await
    .map_err(|_| ApiError::internal("finish queued mail"))?;
    Ok(())
}

async fn retry_later(db: &SqlitePool, id: &str, failure: &str, at: i64) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE mail_outbox SET status = 'QUEUED', next_attempt_at = ?, failure = ? WHERE id = ?",
    )
    .bind(at)
    .bind(failure)
    .bind(id)
    .execute(db)
    .await
    .map_err(|_| ApiError::internal("requeue mail"))?;
    Ok(())
}

/// Sends every message that is due, up to a batch, and returns how many it handled. A row whose
/// message expired, whose connection is gone or whose recipient was refused is finished, never
/// retried. No transaction is open while the mail server is used.
pub async fn process_due(state: &AppState) -> Result<usize, ApiError> {
    let mut handled = 0;
    for _ in 0..BATCH {
        let now = state.clock.now_unix();
        let Some(job) = take_next(&state.db, now).await? else {
            break;
        };
        handled += 1;
        if job.expires_at <= now {
            finish(&state.db, &job.id, "FAILED", Some("expired"), now).await?;
            continue;
        }
        let Some(kind) = Kind::parse(&job.kind) else {
            finish(&state.db, &job.id, "FAILED", Some("unknown_kind"), now).await?;
            continue;
        };
        let stored = mail::load(&state.db).await?;
        if !stored.is_configured() {
            finish(&state.db, &job.id, "FAILED", Some("not_configured"), now).await?;
            continue;
        }
        let Some(sealed) = job.sealed.as_deref() else {
            finish(&state.db, &job.id, "FAILED", Some("discarded"), now).await?;
            continue;
        };
        let config = mail::config_from_stored(state, &stored)?;
        let opened = open_bytes(state, &aad(&job.id), sealed)?;
        let envelope: Envelope = serde_json::from_slice(&opened)
            .map_err(|_| ApiError::internal("decode mail envelope"))?;
        let valid_minutes = ((job.expires_at - now).max(60) + 59) / 60;
        let (subject, body) = kind.render(&envelope.code, valid_minutes);
        let outcome = mail::send_message(&config, &envelope.to, &subject, &body).await;
        drop(config);

        let after = state.clock.now_unix();
        match outcome {
            Ok(()) => finish(&state.db, &job.id, "SENT", None, after).await?,
            Err(failure) if worth_retrying(failure) && job.attempts < MAX_ATTEMPTS => {
                retry_later(
                    &state.db,
                    &job.id,
                    failure.code(),
                    after + retry_delay(job.attempts),
                )
                .await?;
            }
            Err(failure) => {
                finish(&state.db, &job.id, "FAILED", Some(failure.code()), after).await?;
            }
        }
    }
    Ok(handled)
}

/// Deletes what is no longer needed: finished rows older than a month, and codes that expired long
/// ago.
pub async fn sweep(state: &AppState) -> Result<(), ApiError> {
    let now = state.clock.now_unix();
    sqlx::query("DELETE FROM mail_outbox WHERE finished_at IS NOT NULL AND finished_at < ?")
        .bind(now - KEEP_FINISHED_SECONDS)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("sweep mail outbox"))?;
    sqlx::query("DELETE FROM email_verifications WHERE expires_at < ?")
        .bind(now - 600)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("sweep email verifications"))?;
    Ok(())
}

/// Starts the task that sends queued mail, for as long as the server lives. It runs a pass when
/// woken by a new message and otherwise every few seconds.
pub fn spawn(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match process_due(&state).await {
                Ok(0) => {}
                Ok(count) => info!(count, "handled queued mail"),
                Err(err) => error!(code = %err.body.code, "mail pass failed; retrying later"),
            }
            tokio::select! {
                _ = state.mail_outbox_wake.notified() => {}
                _ = tokio::time::sleep(POLL_INTERVAL) => {}
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_grow_and_stay_at_the_last_value() {
        assert_eq!(retry_delay(1), 30);
        assert_eq!(retry_delay(2), 120);
        assert_eq!(retry_delay(3), 600);
        assert_eq!(retry_delay(4), 600);
        assert_eq!(retry_delay(0), 30);
    }

    #[test]
    fn only_a_refused_recipient_is_not_tried_again() {
        assert!(!worth_retrying(MailFailure::Rejected));
        for f in [
            MailFailure::ConnectFailed,
            MailFailure::Timeout,
            MailFailure::TlsFailed,
            MailFailure::AuthFailed,
            MailFailure::Other,
        ] {
            assert!(worth_retrying(f));
        }
    }

    #[test]
    fn a_limit_tells_when_the_oldest_send_leaves_the_window() {
        let err = limit_reached(Some(1_000), 1_000 + 3_600);
        assert_eq!(
            err.retry_after_seconds,
            Some((WINDOW_SECONDS - 3_600) as u64)
        );
        // Never zero, so a client does not retry at once.
        assert_eq!(
            limit_reached(Some(0), WINDOW_SECONDS + 5).retry_after_seconds,
            Some(1)
        );
    }

    #[test]
    fn the_verification_text_carries_the_code_and_the_minutes() {
        let (subject, body) = Kind::EmailVerification.render("123456", 10);
        assert!(subject.contains("verification"));
        assert!(body.contains("123456"));
        assert!(body.contains("10 minutes") && body.contains("10분"));
    }
}
