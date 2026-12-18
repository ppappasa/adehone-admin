use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Instant;

use sqlx::SqlitePool;
use synapse_lab_crypto::{generate_prefixed_id, hash_password, MasterKeyRing};
use synapse_lab_domain::{
    format_unix_utc, normalize_and_validate_login_id, validate_department, validate_name,
    validate_password, Clock, SystemClock,
};
use synapse_lab_storage::LocalFsBlobStore;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

use crate::keystore::ServerKeys;

/// Shared server application state.
pub struct AppState {
    pub db: SqlitePool,
    pub blobs: LocalFsBlobStore,
    pub master_keys: MasterKeyRing,
    pub server_id: String,
    pub hmac_secret: Zeroizing<[u8; 32]>,
    pub dummy_password_hash: String,
    pub clock: Arc<dyn Clock>,
    pub archive_validation_permits: Arc<Semaphore>,
    pub started_at: Instant,
    /// Time one bundle's secret scan may take, in milliseconds (`docs/skill-registry-design.md`
    /// 5.13). Tests lower it to provoke `503 secret_scan_timeout`.
    pub secret_scan_budget_ms: AtomicU64,
    /// Origin users reach this server at (`SYNAPSE_LAB_PUBLIC_URL`), set once at start. The server
    /// cannot learn it from a request behind a TLS proxy, so it stays empty until configured.
    public_origin: OnceLock<String>,
    /// Reads of the second-factor waiting list, per account (ADR-0049 decision 5).
    pub two_factor_list_guard: crate::two_factor::ListGuard,
    /// Spacing of the mail connection's test sends (ADR-0051).
    pub mail_test_guard: crate::mail::TestGuard,
    /// Counts of the open entrances: signup, resubmission and both sign-ins (issue #97, ADR-0052).
    pub entry_limiter: crate::entry_limit::EntryLimiter,
    /// Proxies whose `X-Forwarded-For` is believed (`SYNAPSE_LAB_TRUSTED_PROXIES`).
    trusted_proxies: RwLock<crate::client_ip::TrustedProxies>,
    /// When a header from an untrusted sender was last reported, to log it once in a while.
    forwarded_warned_at: AtomicI64,
    /// Requests for an administrator's help that are still being filed. They are filed after the
    /// answer is sent, so the answer's timing cannot tell whether an account matched (ADR-0053).
    recovery_requests_in_flight: AtomicUsize,
    /// Wakes the task that sends queued mail when a message is added (ADR-0054).
    pub(crate) mail_outbox_wake: tokio::sync::Notify,
}

/// Ends the count of one recovery request being filed.
pub(crate) struct RecoveryRequestGuard(Arc<AppState>);

impl Drop for RecoveryRequestGuard {
    fn drop(&mut self) {
        self.0
            .recovery_requests_in_flight
            .fetch_sub(1, Ordering::SeqCst);
    }
}

impl AppState {
    /// Secrets come from [`crate::keystore`]; the state never generates its own.
    pub fn new(
        db: SqlitePool,
        blobs: LocalFsBlobStore,
        keys: ServerKeys,
        max_concurrent_archive_validations: usize,
    ) -> Arc<Self> {
        Self::with_clock(
            db,
            blobs,
            keys,
            Arc::new(SystemClock),
            max_concurrent_archive_validations,
        )
    }

    pub fn with_clock(
        db: SqlitePool,
        blobs: LocalFsBlobStore,
        keys: ServerKeys,
        clock: Arc<dyn Clock>,
        max_concurrent_archive_validations: usize,
    ) -> Arc<Self> {
        // Precompute a valid Argon2id hash once for constant-time non-existent account verification.
        let dummy_password_hash = hash_password("dummy-timing-mitigation-secret-value")
            .expect("dummy Argon2id hash must succeed");
        Arc::new(Self {
            db,
            blobs,
            master_keys: keys.master_keys,
            server_id: keys.server_id,
            hmac_secret: keys.login_hmac_secret,
            dummy_password_hash,
            clock,
            archive_validation_permits: Arc::new(Semaphore::new(
                max_concurrent_archive_validations.max(1),
            )),
            started_at: Instant::now(),
            secret_scan_budget_ms: AtomicU64::new(crate::secret_scan::SCAN_BUDGET_MS),
            public_origin: OnceLock::new(),
            two_factor_list_guard: crate::two_factor::ListGuard::default(),
            mail_test_guard: crate::mail::TestGuard::default(),
            entry_limiter: crate::entry_limit::EntryLimiter::default(),
            trusted_proxies: RwLock::new(crate::client_ip::TrustedProxies::loopback()),
            forwarded_warned_at: AtomicI64::new(i64::MIN),
            recovery_requests_in_flight: AtomicUsize::new(0),
            mail_outbox_wake: tokio::sync::Notify::new(),
        })
    }

    /// Sets the origin users reach this server at, from `SYNAPSE_LAB_PUBLIC_URL`. Takes the value
    /// once; a later call is refused.
    pub fn set_public_url(&self, raw: &str) -> Result<(), PublicUrlError> {
        let origin = normalize_public_origin(raw)?;
        self.public_origin
            .set(origin)
            .map_err(|_| PublicUrlError::AlreadySet)
    }

    /// Counts a recovery request that is being filed; the guard ends the count when dropped.
    pub(crate) fn begin_recovery_request(self: &Arc<Self>) -> RecoveryRequestGuard {
        self.recovery_requests_in_flight
            .fetch_add(1, Ordering::SeqCst);
        RecoveryRequestGuard(Arc::clone(self))
    }

    /// Waits until every recovery request answered so far has been filed. Tests use it to read
    /// the queue right after the answer.
    pub async fn wait_recovery_requests_filed(&self) {
        while self.recovery_requests_in_flight.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// Tells the task that sends queued mail there is something to send. Called after the
    /// transaction that queued it has committed.
    pub(crate) fn wake_mail_outbox(&self) {
        self.mail_outbox_wake.notify_one();
    }

    /// Replaces the list of trusted proxies (default: loopback only).
    pub fn set_trusted_proxies(&self, proxies: crate::client_ip::TrustedProxies) {
        *self
            .trusted_proxies
            .write()
            .unwrap_or_else(|e| e.into_inner()) = proxies;
    }

    /// The trusted proxies, as shown in `설정 > 서버 정보`.
    pub fn trusted_proxies(&self) -> crate::client_ip::TrustedProxies {
        self.trusted_proxies
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Finds the address of a caller (see [`crate::client_ip`]). A forwarding header sent by
    /// someone who is not a trusted proxy is not read; that is logged at most every ten minutes,
    /// since it usually means the proxy list is wrong for this installation.
    pub fn resolve_client(
        &self,
        peer: Option<std::net::IpAddr>,
        forwarded: &[&str],
    ) -> crate::client_ip::Resolved {
        let resolved = crate::client_ip::resolve(peer, forwarded, &self.trusted_proxies());
        if resolved.ignored_header {
            let now = self.clock.now_unix();
            let last = self.forwarded_warned_at.load(Ordering::Relaxed);
            if now.saturating_sub(last) >= 600
                && self
                    .forwarded_warned_at
                    .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                tracing::warn!(
                    peer = %resolved.ip,
                    "X-Forwarded-For came from an address that is not a trusted proxy and was \
                     ignored; if a reverse proxy sits in front, list it in SYNAPSE_LAB_TRUSTED_PROXIES"
                );
            }
        }
        resolved
    }

    /// Whether a forwarding header from an untrusted sender has been seen since start.
    pub fn forwarded_header_ignored(&self) -> bool {
        self.forwarded_warned_at.load(Ordering::Relaxed) != i64::MIN
    }

    /// Address of one open page for the linked client's link, when the origin is known
    /// (ADR-0035 decision 6, ADR-0044 decision 4). The path is one of the constants below.
    pub fn page_url(&self, path: &str) -> Option<String> {
        self.public_origin
            .get()
            .map(|origin| format!("{origin}{path}"))
    }
}

/// Path of the signup web page. Outside `/console/`, so it needs no console session.
pub const SIGNUP_PAGE_PATH: &str = "/signup";

/// Path of the resubmission-after-rejection page (ADR-0044 decision 1).
pub const SIGNUP_RESUBMIT_PAGE_PATH: &str = "/signup/resubmit";

/// Path of the forgotten-password page (ADR-0044 decision 1).
pub const RECOVERY_PASSWORD_PAGE_PATH: &str = "/recovery/password";

/// Path of the forgotten-login-ID page (ADR-0044 decision 1).
pub const RECOVERY_LOGIN_ID_PAGE_PATH: &str = "/recovery/login-id";

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PublicUrlError {
    #[error(
        "the public URL must be http:// or https:// followed by a host and optional port only"
    )]
    Invalid,
    #[error("the public URL was already set")]
    AlreadySet,
}

/// Accepts `http(s)://host[:port]` with an optional trailing `/` and nothing else: no user
/// info, path, query or fragment, so the link built from it can carry no secret.
fn normalize_public_origin(raw: &str) -> Result<String, PublicUrlError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or(PublicUrlError::Invalid)?;
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) if !rest.ends_with(']') => (h, Some(p)),
        _ => (rest, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'));
    let port_ok = port.map_or(true, |p| {
        !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit())
    });
    if !host_ok || !port_ok {
        return Err(PublicUrlError::Invalid);
    }
    Ok(trimmed.to_string())
}

/// Bootstraps an initial `SYSTEM_ADMIN` exclusively through server CLI or test setup (never
/// shipped as default credentials). `department` is optional free text (ADR-0015).
pub async fn bootstrap_system_admin(
    db: &SqlitePool,
    clock: &dyn Clock,
    login_id: &str,
    name: &str,
    password: &str,
    department: Option<&str>,
) -> anyhow::Result<String> {
    let normalized_login = normalize_and_validate_login_id(login_id)?;
    let valid_name = validate_name(name)?;
    let valid_department = validate_department(department)?;
    validate_password(password, &normalized_login)?;
    let pw_hash = hash_password(password)?;
    let now_iso = format_unix_utc(clock.now_unix());

    let mut tx = db.begin().await?;

    let user_id = generate_prefixed_id("usr");
    sqlx::query(
        r#"INSERT INTO users
           (id, login_id, password_hash, name, department, purpose, status, version,
            must_change_password, failed_count, approved_at, created_at)
           VALUES (?, ?, ?, ?, ?, 'Initial system administrator bootstrap', 'ACTIVE', 1, 0, 0, ?, ?)"#,
    )
    .bind(&user_id)
    .bind(&normalized_login)
    .bind(&pw_hash)
    .bind(&valid_name)
    .bind(&valid_department)
    .bind(&now_iso)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO admin_roles (user_id, role, granted_by, granted_at) VALUES (?, 'SYSTEM_ADMIN', NULL, ?)",
    )
    .bind(&user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await?;

    let audit_id = generate_prefixed_id("aud");
    sqlx::query(
        r#"INSERT INTO audit_logs
           (id, created_at, actor_id, action, target_type, target_id, client_ip, result, metadata_json)
           VALUES (?, ?, NULL, 'system.bootstrap_admin', 'user', ?, 'cli', 'SUCCESS', NULL)"#,
    )
    .bind(&audit_id)
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(user_id)
}

#[cfg(test)]
mod public_origin_tests {
    use super::*;

    #[test]
    fn accepts_a_bare_origin_and_drops_the_trailing_slash() {
        assert_eq!(
            normalize_public_origin("https://admin.corp.example/").unwrap(),
            "https://admin.corp.example"
        );
        assert_eq!(
            normalize_public_origin(" http://10.0.0.5:8080 ").unwrap(),
            "http://10.0.0.5:8080"
        );
    }

    #[test]
    fn refuses_anything_that_could_carry_more_than_an_origin() {
        for bad in [
            "",
            "admin.corp.example",
            "ftp://admin.corp.example",
            "https://user:pw@admin.corp.example",
            "https://admin.corp.example/path",
            "https://admin.corp.example?x=1",
            "https://admin.corp.example#frag",
            "https://admin corp.example",
            "https://admin.corp.example:port",
            "https://",
        ] {
            assert_eq!(
                normalize_public_origin(bad),
                Err(PublicUrlError::Invalid),
                "{bad}"
            );
        }
    }
}
