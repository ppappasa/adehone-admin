//! The mail (SMTP) connection of this installation (issue #93, ADR-0051): validating what an
//! administrator types, loading the saved row, and one test send.
//!
//! Nothing here logs or returns the password, the recipient of a test or a server's own error
//! text. A failed send is reduced to one fixed [`MailFailure`] code, so the screen cannot be used
//! to read banners or errors of whatever host was typed.

use std::time::Duration;

use lettre::address::Address;
use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use zeroize::Zeroizing;

use crate::error::ApiError;
use crate::sealed::{open_bytes, seal_bytes};
use crate::state::AppState;

/// Associated data of the sealed SMTP password. The row is unique, so the label is the identity.
/// Keeps the `adehone:v1:` prefix of stored-data labels (ADR-0046).
const PASSWORD_AAD: &[u8] = b"adehone:v1:mail-settings:smtp-password";

/// How long connecting, the TLS handshake and each SMTP command may take.
const SMTP_TIMEOUT: Duration = Duration::from_secs(10);

const MAX_PASSWORD_CHARS: usize = 512;
const MAX_USERNAME_CHARS: usize = 255;
const MAX_FROM_NAME_CHARS: usize = 100;
const MAX_CA_PEM_BYTES: usize = 16 * 1024;

/// Encryption of the connection. Stored as `TLS`, `STARTTLS` or `NONE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    /// TLS from the first byte (usually port 465).
    Tls,
    /// Plain start, then upgraded; refused when the server cannot (usually port 587).
    StartTls,
    /// No encryption, for a relay inside the company network (usually port 25).
    None,
}

impl Security {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "TLS" => Some(Self::Tls),
            "STARTTLS" => Some(Self::StartTls),
            "NONE" => Some(Self::None),
            _ => None,
        }
    }

    pub(crate) fn as_db_str(self) -> &'static str {
        match self {
            Self::Tls => "TLS",
            Self::StartTls => "STARTTLS",
            Self::None => "NONE",
        }
    }
}

/// Why a test send failed. The codes are fixed, never a server's own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailFailure {
    /// The host did not answer, or refused the connection.
    ConnectFailed,
    /// No answer within [`SMTP_TIMEOUT`].
    Timeout,
    /// The encrypted connection could not be made (certificate, protocol, no STARTTLS).
    TlsFailed,
    /// The server refused the account or the password.
    AuthFailed,
    /// The server refused the sender or the recipient.
    Rejected,
    /// Any other answer.
    Other,
}

impl MailFailure {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::ConnectFailed => "connect_failed",
            Self::Timeout => "timeout",
            Self::TlsFailed => "tls_failed",
            Self::AuthFailed => "auth_failed",
            Self::Rejected => "rejected",
            Self::Other => "send_failed",
        }
    }
}

/// A validated connection, ready to be saved or used.
pub(crate) struct MailConfig {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: Option<String>,
    pub password: Option<Zeroizing<String>>,
    pub from_address: String,
    pub from_name: Option<String>,
    pub ca_pem: Option<String>,
}

fn field_error(field: &'static str, message: &'static str) -> ApiError {
    ApiError::bad_request("validation_error", message)
        .with_details(serde_json::json!({ "field": field }))
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Host name or address: letters, digits, `.`, `-`, and `:` / brackets for an IPv6 literal.
pub(crate) fn validate_host(raw: &str) -> Result<String, ApiError> {
    let host = raw.trim();
    let ok = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'));
    if !ok {
        return Err(field_error(
            "host",
            "host must be a host name or an address of up to 253 characters",
        ));
    }
    Ok(host.to_owned())
}

pub(crate) fn validate_port(port: i64) -> Result<u16, ApiError> {
    u16::try_from(port)
        .ok()
        .filter(|p| *p >= 1)
        .ok_or_else(|| field_error("port", "port must be between 1 and 65535"))
}

pub(crate) fn validate_username(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > MAX_USERNAME_CHARS || has_control(name) {
        return Err(field_error(
            "username",
            "username must be 1 to 255 characters without control characters",
        ));
    }
    Ok(name.to_owned())
}

pub(crate) fn validate_password(raw: &str) -> Result<Zeroizing<String>, ApiError> {
    if raw.is_empty() || raw.chars().count() > MAX_PASSWORD_CHARS || has_control(raw) {
        return Err(field_error(
            "password",
            "password must be 1 to 512 characters without control characters",
        ));
    }
    Ok(Zeroizing::new(raw.to_owned()))
}

/// The sender address: one plain address, no display name, no angle brackets.
pub(crate) fn validate_from_address(raw: &str) -> Result<String, ApiError> {
    let value = raw.trim();
    if value.len() > 254 || has_control(value) || value.contains(['<', '>', ' ']) {
        return Err(field_error(
            "fromAddress",
            "from address must be one email address",
        ));
    }
    value
        .parse::<Address>()
        .map(|a| a.to_string())
        .map_err(|_| field_error("fromAddress", "from address must be one email address"))
}

pub(crate) fn validate_from_name(raw: &str) -> Result<Option<String>, ApiError> {
    let name = raw.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().count() > MAX_FROM_NAME_CHARS || has_control(name) {
        return Err(field_error(
            "fromName",
            "from name must be up to 100 characters without control characters",
        ));
    }
    Ok(Some(name.to_owned()))
}

/// A private CA for the mail server, pasted as PEM: one or more certificates, nothing else that
/// matters. Private keys are refused outright so a wrong paste is never stored.
pub(crate) fn validate_ca_pem(raw: &str) -> Result<Option<String>, ApiError> {
    let pem = raw.trim();
    if pem.is_empty() {
        return Ok(None);
    }
    let bad = |message: &'static str| field_error("caPem", message);
    if pem.len() > MAX_CA_PEM_BYTES {
        return Err(bad("CA certificate must be at most 16 KiB"));
    }
    if pem.contains("PRIVATE KEY") {
        return Err(bad("CA certificate must not contain a private key"));
    }
    if !pem.contains("-----BEGIN CERTIFICATE-----") {
        return Err(bad("CA certificate must be PEM text"));
    }
    match Certificate::from_pem(pem.as_bytes()) {
        Ok(_) => Ok(Some(pem.to_owned())),
        Err(_) => Err(bad("CA certificate could not be read")),
    }
}

/// Plain text over the network carries no account: a password is only sent encrypted.
pub(crate) fn check_security_matches_account(
    security: Security,
    has_username: bool,
) -> Result<(), ApiError> {
    if security == Security::None && has_username {
        return Err(field_error(
            "security",
            "an account and password need an encrypted connection (TLS or STARTTLS)",
        ));
    }
    Ok(())
}

/// The saved row as stored.
pub(crate) struct StoredMail {
    pub version: i64,
    pub host: Option<String>,
    pub port: Option<i64>,
    pub security: Option<String>,
    pub username: Option<String>,
    pub password_sealed: Option<String>,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
    pub ca_pem: Option<String>,
    pub tested_at: Option<String>,
    pub updated_at: Option<String>,
}

impl StoredMail {
    pub(crate) fn is_configured(&self) -> bool {
        self.host.is_some()
    }

    /// Saved and passed a test send as it is now. Features that send mail look only at this
    /// (ADR-0051 decision 5).
    pub(crate) fn is_available(&self) -> bool {
        self.is_configured() && self.tested_at.is_some()
    }
}

type MailRow = (
    i64,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(crate) async fn load<'e, E>(executor: E) -> Result<StoredMail, ApiError>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: MailRow = sqlx::query_as(
        r#"SELECT version, host, port, security, username, password_sealed, from_address,
                  from_name, ca_pem, tested_at, updated_at
           FROM mail_settings WHERE id = 1"#,
    )
    .fetch_one(executor)
    .await
    .map_err(|_| ApiError::internal("load mail settings"))?;
    Ok(StoredMail {
        version: row.0,
        host: row.1,
        port: row.2,
        security: row.3,
        username: row.4,
        password_sealed: row.5,
        from_address: row.6,
        from_name: row.7,
        ca_pem: row.8,
        tested_at: row.9,
        updated_at: row.10,
    })
}

pub(crate) fn seal_password(state: &AppState, password: &str) -> Result<String, ApiError> {
    seal_bytes(state, PASSWORD_AAD, password.as_bytes())
}

/// Turns a saved row into a usable connection, opening the sealed password.
pub(crate) fn config_from_stored(
    state: &AppState,
    stored: &StoredMail,
) -> Result<MailConfig, ApiError> {
    let (Some(host), Some(port), Some(security), Some(from_address)) = (
        stored.host.clone(),
        stored.port,
        stored.security.as_deref().and_then(Security::parse),
        stored.from_address.clone(),
    ) else {
        return Err(ApiError::new(
            http::StatusCode::CONFLICT,
            "mail_not_configured",
            "The mail connection is not set up",
        ));
    };
    let password = match stored.password_sealed.as_deref() {
        Some(sealed) => {
            let bytes = open_bytes(state, PASSWORD_AAD, sealed)?;
            Some(Zeroizing::new(
                String::from_utf8(bytes.to_vec())
                    .map_err(|_| ApiError::internal("decode mail password"))?,
            ))
        }
        None => None,
    };
    Ok(MailConfig {
        host,
        port: u16::try_from(port).map_err(|_| ApiError::internal("stored mail port"))?,
        security,
        username: stored.username.clone(),
        password,
        from_address,
        from_name: stored.from_name.clone(),
        ca_pem: stored.ca_pem.clone(),
    })
}

/// Remembers when the last test send started, so two tests are never closer than a few seconds.
#[derive(Default)]
pub struct TestGuard {
    last_unix: std::sync::Mutex<Option<i64>>,
}

impl TestGuard {
    /// Takes the slot for a test at `now`, or says how long to wait (`429`).
    pub(crate) fn claim(&self, now: i64, min_interval: i64) -> Result<(), ApiError> {
        let mut last = self.last_unix.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = *last {
            let wait = prev + min_interval - now;
            if wait > 0 {
                return Err(ApiError::too_many_attempts(wait as u64));
            }
        }
        *last = Some(now);
        Ok(())
    }
}

fn classify(err: &lettre::transport::smtp::Error) -> MailFailure {
    if err.is_timeout() {
        return MailFailure::Timeout;
    }
    if err.is_tls() {
        return MailFailure::TlsFailed;
    }
    if let Some(status) = err.status() {
        // 530 / 534 / 535 / 538 and 454 are the authentication answers.
        let code = format!("{status}");
        if matches!(code.as_str(), "530" | "534" | "535" | "538" | "454") {
            return MailFailure::AuthFailed;
        }
        if err.is_permanent() {
            return MailFailure::Rejected;
        }
        return MailFailure::Other;
    }
    if err.is_client() {
        return MailFailure::Other;
    }
    MailFailure::ConnectFailed
}

/// Sends one fixed test message to `to` through `config` and reports only whether it was
/// accepted. The recipient is never stored or logged.
pub(crate) async fn send_test(config: &MailConfig, to: &str) -> Result<(), MailFailure> {
    send_message(
        config,
        to,
        "Synapse Lab Console mail test / 메일 연결 시험",
        "This is a test message from Synapse Lab Console. No action is needed.\n\
         Synapse Lab Console의 메일 연결 시험 메시지입니다. 따로 하실 일은 없습니다.\n",
    )
    .await
}

/// Sends one plain-text message through `config` and reports only whether it was accepted. Neither
/// the recipient nor the text is stored or logged here.
pub(crate) async fn send_message(
    config: &MailConfig,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<(), MailFailure> {
    let to_address: Address = to.parse().map_err(|_| MailFailure::Rejected)?;
    let from_address: Address = config
        .from_address
        .parse()
        .map_err(|_| MailFailure::Rejected)?;
    let message = Message::builder()
        .from(Mailbox::new(config.from_name.clone(), from_address))
        .to(Mailbox::new(None, to_address))
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body.to_owned())
        .map_err(|_| MailFailure::Other)?;

    let tls = || -> Result<TlsParameters, MailFailure> {
        let mut builder = TlsParameters::builder(config.host.clone());
        if let Some(pem) = config.ca_pem.as_deref() {
            let cert = Certificate::from_pem(pem.as_bytes()).map_err(|_| MailFailure::TlsFailed)?;
            builder = builder.add_root_certificate(cert);
        }
        builder.build_rustls().map_err(|_| MailFailure::TlsFailed)
    };
    let mut transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&config.host)
        .port(config.port)
        .timeout(Some(SMTP_TIMEOUT));
    transport = match config.security {
        Security::Tls => transport.tls(Tls::Wrapper(tls()?)),
        Security::StartTls => transport.tls(Tls::Required(tls()?)),
        Security::None => transport.tls(Tls::None),
    };
    if let (Some(user), Some(password)) = (config.username.as_deref(), config.password.as_deref()) {
        transport = transport.credentials(Credentials::new(user.to_owned(), password.clone()));
    }
    let transport = transport.build();
    match tokio::time::timeout(SMTP_TIMEOUT * 3, transport.send(message)).await {
        Err(_) => Err(MailFailure::Timeout),
        Ok(Err(err)) => Err(classify(&err)),
        Ok(Ok(_)) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_accepts_names_and_addresses_only() {
        for ok in ["mail.corp.example", "10.0.0.5", "[::1]", "relay_1.corp"] {
            assert!(validate_host(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "  ",
            "mail corp",
            "mail.corp/x",
            "a@b",
            "smtp://mail",
            "mail\n.corp",
        ] {
            assert!(validate_host(bad).is_err(), "{bad:?}");
        }
        assert!(validate_host(&"a".repeat(254)).is_err());
    }

    #[test]
    fn port_stays_in_range() {
        assert_eq!(validate_port(587).unwrap(), 587);
        assert!(validate_port(0).is_err());
        assert!(validate_port(65536).is_err());
        assert!(validate_port(-1).is_err());
    }

    #[test]
    fn from_address_is_one_plain_address() {
        assert_eq!(
            validate_from_address(" noreply@corp.example ").unwrap(),
            "noreply@corp.example"
        );
        for bad in [
            "",
            "noreply",
            "Name <a@corp.example>",
            "a@corp.example, b@corp.example",
            "a@corp.example\r\nBcc: x@y.z",
        ] {
            assert!(validate_from_address(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn from_name_may_be_empty_but_never_holds_a_line_break() {
        assert_eq!(validate_from_name("  ").unwrap(), None);
        assert_eq!(
            validate_from_name("Synapse Lab").unwrap().as_deref(),
            Some("Synapse Lab")
        );
        assert!(validate_from_name("a\r\nBcc: x@y.z").is_err());
        assert!(validate_from_name(&"가".repeat(101)).is_err());
    }

    #[test]
    fn a_password_needs_an_encrypted_connection() {
        assert!(check_security_matches_account(Security::None, true).is_err());
        assert!(check_security_matches_account(Security::None, false).is_ok());
        assert!(check_security_matches_account(Security::StartTls, true).is_ok());
        assert!(check_security_matches_account(Security::Tls, true).is_ok());
    }

    #[test]
    fn ca_pem_refuses_keys_and_non_certificates() {
        assert_eq!(validate_ca_pem("  ").unwrap(), None);
        assert!(validate_ca_pem("hello").is_err());
        assert!(validate_ca_pem(
            "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----"
        )
        .is_err());
        assert!(validate_ca_pem(&format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
            "A".repeat(20000)
        ))
        .is_err());
    }

    #[test]
    fn security_round_trips_through_its_stored_text() {
        for s in [Security::Tls, Security::StartTls, Security::None] {
            assert_eq!(Security::parse(s.as_db_str()), Some(s));
        }
        assert_eq!(Security::parse("tls"), None);
    }
}
