//! Limits on the doors anyone may knock on without signing in (issue #97, ADR-0052).
//!
//! Signup, resubmission and the two sign-ins can be called by anybody, so each is counted per
//! address, per login ID and over all callers. Counts live in memory: a restart clears them, which
//! only ever lets a patient attacker start over, while nothing is written to the database per
//! request. Time comes from the application clock so tests can move it.
//!
//! The check is made **before** any password is hashed or any account is looked up, and the
//! answer depends only on the counts, so a login ID that exists and one that does not look alike.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use serde_json::json;
use sha2::{Digest, Sha256};
use tracing::warn;

use crate::auth_extractors::record_audit_tx;
use crate::client_ip::ClientIp;
use crate::error::ApiError;
use crate::state::AppState;

/// A door that is limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Entry {
    Signup,
    Resubmit,
    /// The linked client's sign-in. Only failures count.
    AppLogin,
    /// The console's sign-in. Only failures count.
    ConsoleLogin,
    /// Finding a forgotten password (ADR-0049 decision 7). Every call counts, whether or not the
    /// account exists.
    PasswordRecovery,
    /// Finding a forgotten login ID. Counted per name.
    LoginIdRecovery,
    /// Asking an administrator for a new password (ADR-0044 decision 6). Counted apart from
    /// [`Entry::PasswordRecovery`] so a person who used up the app route can still reach the
    /// fallback.
    PasswordRecoveryAdmin,
    /// Asking an administrator for a forgotten login ID. Counted per name.
    LoginIdRecoveryAdmin,
}

impl Entry {
    pub fn name(self) -> &'static str {
        match self {
            Entry::Signup => "signup",
            Entry::Resubmit => "resubmit",
            Entry::AppLogin => "app_login",
            Entry::ConsoleLogin => "console_login",
            Entry::PasswordRecovery => "password_recovery",
            Entry::LoginIdRecovery => "login_id_recovery",
            Entry::PasswordRecoveryAdmin => "password_recovery_admin",
            Entry::LoginIdRecoveryAdmin => "login_id_recovery_admin",
        }
    }
}

/// What a count is kept for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Ip,
    LoginId,
    All,
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Scope::Ip => "ip",
            Scope::LoginId => "login_id",
            Scope::All => "all",
        }
    }
}

/// At most `max` counted events in any `window_secs` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub max: u32,
    pub window_secs: i64,
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The limits of ADR-0052 decision 3.
pub fn default_rule(entry: Entry, scope: Scope) -> Option<Rule> {
    let rule = |max, window_secs| Some(Rule { max, window_secs });
    match (entry, scope) {
        (Entry::Signup, Scope::Ip) => rule(5, 10 * MINUTE),
        (Entry::Signup, Scope::LoginId) => rule(5, HOUR),
        (Entry::Signup, Scope::All) => rule(600, HOUR),
        (Entry::Resubmit, Scope::Ip) => rule(10, 10 * MINUTE),
        (Entry::Resubmit, Scope::LoginId) => rule(10, HOUR),
        (Entry::Resubmit, Scope::All) => rule(600, HOUR),
        (Entry::AppLogin | Entry::ConsoleLogin, Scope::Ip) => rule(50, 10 * MINUTE),
        (
            Entry::PasswordRecovery
            | Entry::LoginIdRecovery
            | Entry::PasswordRecoveryAdmin
            | Entry::LoginIdRecoveryAdmin,
            Scope::Ip,
        ) => rule(5, HOUR),
        (
            Entry::PasswordRecovery
            | Entry::LoginIdRecovery
            | Entry::PasswordRecoveryAdmin
            | Entry::LoginIdRecoveryAdmin,
            Scope::LoginId,
        ) => rule(3, DAY),
        (
            Entry::PasswordRecovery
            | Entry::LoginIdRecovery
            | Entry::PasswordRecoveryAdmin
            | Entry::LoginIdRecoveryAdmin,
            Scope::All,
        ) => rule(200, DAY),
        _ => None,
    }
}

/// How many counts the limiter keeps at most. A flood of distinct addresses cannot grow memory
/// past this: the quietest counts are dropped first, and the overall limit still holds.
const MAX_KEYS: usize = 20_000;

/// Why a request was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub retry_after_seconds: u64,
    /// Limits that were reached for the first time in this window by this call.
    pub newly: Vec<Scope>,
}

#[derive(Debug)]
struct Bucket {
    hits: VecDeque<i64>,
    window_secs: i64,
    /// Set while the limit is reached, so the first refusal is told apart from the rest.
    tripped: bool,
}

#[derive(Default)]
struct Inner {
    buckets: HashMap<(Entry, Scope, String), Bucket>,
    /// Test overrides of [`default_rule`]; `None` removes a limit.
    overrides: HashMap<(Entry, Scope), Option<Rule>>,
}

pub struct EntryLimiter {
    inner: Mutex<Inner>,
    enabled: std::sync::atomic::AtomicBool,
}

impl Default for EntryLimiter {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            enabled: std::sync::atomic::AtomicBool::new(true),
        }
    }
}

impl Inner {
    fn rule(&self, entry: Entry, scope: Scope) -> Option<Rule> {
        match self.overrides.get(&(entry, scope)) {
            Some(over) => *over,
            None => default_rule(entry, scope),
        }
    }

    /// Drops counts that left the window. Returns how many are still inside it.
    fn live(&mut self, now: i64, key: &(Entry, Scope, String)) -> usize {
        let Some(bucket) = self.buckets.get_mut(key) else {
            return 0;
        };
        while let Some(front) = bucket.hits.front() {
            if *front <= now - bucket.window_secs {
                bucket.hits.pop_front();
            } else {
                break;
            }
        }
        bucket.hits.len()
    }
}

/// The normal form a login ID is counted under: case and spaces never make a new ID, and the ID
/// itself is not kept, only a hash of it.
fn id_key(login_id: &str) -> String {
    let normalized = login_id.trim().to_ascii_lowercase();
    hex::encode(Sha256::digest(normalized.as_bytes()))
}

impl EntryLimiter {
    /// Switches the whole limiter on or off. Off is for tests that are not about limits.
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    fn is_enabled(&self) -> bool {
        self.enabled.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Replaces one limit (`None` removes it). For tests.
    pub fn set_rule(&self, entry: Entry, scope: Scope, rule: Option<Rule>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.overrides.insert((entry, scope), rule);
    }

    /// Counts one attempt of a door where **every** call counts (signup, resubmission), unless a
    /// limit is already reached. Nothing is counted for a refused call.
    pub fn admit(
        &self,
        now: i64,
        entry: Entry,
        ip_key: &str,
        login_id: Option<&str>,
    ) -> Result<(), Blocked> {
        if !self.is_enabled() {
            return Ok(());
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let keys = Self::keys(entry, ip_key, login_id);
        Self::check_keys(&mut inner, now, &keys)?;
        for key in keys {
            Self::push(&mut inner, now, key);
        }
        Ok(())
    }

    /// Refuses while the address has used up its failures (sign-ins count failures only).
    pub fn check_failures(&self, now: i64, entry: Entry, ip_key: &str) -> Result<(), Blocked> {
        if !self.is_enabled() {
            return Ok(());
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let keys = vec![(entry, Scope::Ip, ip_key.to_owned())];
        Self::check_keys(&mut inner, now, &keys)
    }

    /// Counts one failed sign-in of an address.
    pub fn record_failure(&self, now: i64, entry: Entry, ip_key: &str) {
        if !self.is_enabled() {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::push(&mut inner, now, (entry, Scope::Ip, ip_key.to_owned()));
    }

    fn keys(entry: Entry, ip_key: &str, login_id: Option<&str>) -> Vec<(Entry, Scope, String)> {
        let mut keys = vec![(entry, Scope::Ip, ip_key.to_owned())];
        if let Some(id) = login_id {
            keys.push((entry, Scope::LoginId, id_key(id)));
        }
        keys.push((entry, Scope::All, String::new()));
        keys
    }

    fn check_keys(
        inner: &mut Inner,
        now: i64,
        keys: &[(Entry, Scope, String)],
    ) -> Result<(), Blocked> {
        let mut retry = 0i64;
        let mut newly = Vec::new();
        let mut blocked = false;
        for key in keys {
            let Some(rule) = inner.rule(key.0, key.1) else {
                continue;
            };
            let live = inner.live(now, key);
            if live < rule.max as usize {
                if let Some(b) = inner.buckets.get_mut(key) {
                    b.tripped = false;
                }
                continue;
            }
            blocked = true;
            let Some(bucket) = inner.buckets.get_mut(key) else {
                continue;
            };
            // The count falls below the limit when the oldest counted event leaves the window.
            let free_at = bucket.hits.front().map_or(now, |t| *t + bucket.window_secs);
            retry = retry.max(free_at - now);
            if !bucket.tripped {
                bucket.tripped = true;
                newly.push(key.1);
            }
        }
        if blocked {
            Err(Blocked {
                retry_after_seconds: retry.max(1) as u64,
                newly,
            })
        } else {
            Ok(())
        }
    }

    fn push(inner: &mut Inner, now: i64, key: (Entry, Scope, String)) {
        let Some(rule) = inner.rule(key.0, key.1) else {
            return;
        };
        if !inner.buckets.contains_key(&key) && inner.buckets.len() >= MAX_KEYS {
            Self::sweep_inner(inner, now);
            if inner.buckets.len() >= MAX_KEYS {
                // Still full of live counts: drop the one that was touched longest ago.
                let quietest = inner
                    .buckets
                    .iter()
                    .min_by_key(|(_, b)| b.hits.back().copied().unwrap_or(i64::MIN))
                    .map(|(k, _)| k.clone());
                if let Some(k) = quietest {
                    inner.buckets.remove(&k);
                }
            }
        }
        let bucket = inner.buckets.entry(key.clone()).or_insert_with(|| Bucket {
            hits: VecDeque::new(),
            window_secs: rule.window_secs,
            tripped: false,
        });
        bucket.window_secs = rule.window_secs;
        bucket.hits.push_back(now);
        // Never hold more than the limit: older events add nothing once the limit is reached.
        while bucket.hits.len() > rule.max as usize {
            bucket.hits.pop_front();
        }
    }

    fn sweep_inner(inner: &mut Inner, now: i64) {
        inner.buckets.retain(|_, b| {
            b.hits
                .back()
                .is_some_and(|last| *last > now - b.window_secs)
        });
    }

    /// Forgets counts whose window has passed. Run from the hourly maintenance pass.
    pub fn sweep(&self, now: i64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::sweep_inner(&mut inner, now);
    }

    /// Number of counts kept (tests and diagnostics).
    pub fn key_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .buckets
            .len()
    }
}

/// Turns a refusal into the answer: `429 too_many_attempts` with `Retry-After`. The first time a
/// limit is reached in a window it is also logged once (the address for a per-address limit, never
/// a login ID) and, for the limit over all callers, recorded in the audit log without any value.
pub async fn refuse(
    state: &AppState,
    entry: Entry,
    client: &ClientIp,
    blocked: Blocked,
) -> ApiError {
    for scope in &blocked.newly {
        match scope {
            Scope::Ip => warn!(
                entry = entry.name(),
                scope = scope.name(),
                ip = %client.key(),
                "entry limit reached for an address"
            ),
            _ => warn!(
                entry = entry.name(),
                scope = scope.name(),
                "entry limit reached"
            ),
        }
    }
    if blocked.newly.contains(&Scope::All) {
        if let Err(err) = audit_overall_limit(state, entry).await {
            warn!(code = %err.body.code, "could not record the overall entry limit");
        }
    }
    ApiError::too_many_attempts(blocked.retry_after_seconds)
}

async fn audit_overall_limit(state: &AppState, entry: Entry) -> Result<(), ApiError> {
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin entry limit audit"))?;
    record_audit_tx(
        &mut tx,
        now,
        None,
        "entry.limit_reached",
        "entry",
        Some(entry.name()),
        None,
        "DENIED",
        Some(&json!({ "scope": "all" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit entry limit audit"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter(rule: Rule) -> EntryLimiter {
        let l = EntryLimiter::default();
        l.set_rule(Entry::Signup, Scope::Ip, Some(rule));
        l.set_rule(Entry::Signup, Scope::LoginId, None);
        l.set_rule(Entry::Signup, Scope::All, None);
        l
    }

    #[test]
    fn the_limit_holds_until_the_oldest_event_leaves_the_window() {
        let l = limiter(Rule {
            max: 2,
            window_secs: 100,
        });
        assert!(l.admit(1000, Entry::Signup, "a", None).is_ok());
        assert!(l.admit(1010, Entry::Signup, "a", None).is_ok());
        let blocked = l.admit(1020, Entry::Signup, "a", None).unwrap_err();
        assert_eq!(blocked.retry_after_seconds, 80);
        assert!(l.admit(1099, Entry::Signup, "a", None).is_err());
        assert!(l.admit(1100, Entry::Signup, "a", None).is_ok());
    }

    #[test]
    fn a_refused_call_is_not_counted_and_does_not_extend_the_wait() {
        let l = limiter(Rule {
            max: 1,
            window_secs: 100,
        });
        assert!(l.admit(1000, Entry::Signup, "a", None).is_ok());
        for t in 1001..1050 {
            assert!(l.admit(t, Entry::Signup, "a", None).is_err());
        }
        assert!(l.admit(1100, Entry::Signup, "a", None).is_ok());
    }

    #[test]
    fn addresses_are_counted_apart() {
        let l = limiter(Rule {
            max: 1,
            window_secs: 100,
        });
        assert!(l.admit(1000, Entry::Signup, "a", None).is_ok());
        assert!(l.admit(1000, Entry::Signup, "b", None).is_ok());
        assert!(l.admit(1001, Entry::Signup, "a", None).is_err());
    }

    #[test]
    fn a_login_id_is_counted_whatever_its_case_and_across_addresses() {
        let l = EntryLimiter::default();
        l.set_rule(Entry::Signup, Scope::Ip, None);
        l.set_rule(Entry::Signup, Scope::All, None);
        l.set_rule(
            Entry::Signup,
            Scope::LoginId,
            Some(Rule {
                max: 2,
                window_secs: 100,
            }),
        );
        assert!(l.admit(1, Entry::Signup, "a", Some("Kim")).is_ok());
        assert!(l.admit(2, Entry::Signup, "b", Some(" kim ")).is_ok());
        assert!(l.admit(3, Entry::Signup, "c", Some("KIM")).is_err());
        assert!(l.admit(3, Entry::Signup, "c", Some("lee")).is_ok());
    }

    #[test]
    fn the_overall_limit_is_reported_as_new_only_once_per_window() {
        let l = EntryLimiter::default();
        l.set_rule(Entry::Signup, Scope::Ip, None);
        l.set_rule(Entry::Signup, Scope::LoginId, None);
        l.set_rule(
            Entry::Signup,
            Scope::All,
            Some(Rule {
                max: 1,
                window_secs: 100,
            }),
        );
        assert!(l.admit(1, Entry::Signup, "a", None).is_ok());
        let first = l.admit(2, Entry::Signup, "b", None).unwrap_err();
        assert_eq!(first.newly, vec![Scope::All]);
        let second = l.admit(3, Entry::Signup, "c", None).unwrap_err();
        assert!(second.newly.is_empty());
        // After the window it opens, trips again and is reported again.
        assert!(l.admit(101, Entry::Signup, "a", None).is_ok());
        let again = l.admit(102, Entry::Signup, "b", None).unwrap_err();
        assert_eq!(again.newly, vec![Scope::All]);
    }

    #[test]
    fn only_failures_count_for_a_sign_in() {
        let l = EntryLimiter::default();
        l.set_rule(
            Entry::AppLogin,
            Scope::Ip,
            Some(Rule {
                max: 2,
                window_secs: 100,
            }),
        );
        assert!(l.check_failures(1, Entry::AppLogin, "a").is_ok());
        assert!(l.check_failures(2, Entry::AppLogin, "a").is_ok());
        l.record_failure(3, Entry::AppLogin, "a");
        assert!(l.check_failures(4, Entry::AppLogin, "a").is_ok());
        l.record_failure(5, Entry::AppLogin, "a");
        assert!(l.check_failures(6, Entry::AppLogin, "a").is_err());
        assert!(l.check_failures(6, Entry::AppLogin, "b").is_ok());
        assert!(l.check_failures(103, Entry::AppLogin, "a").is_ok());
    }

    #[test]
    fn a_disabled_limiter_lets_everything_through_and_counts_nothing() {
        let l = limiter(Rule {
            max: 1,
            window_secs: 100,
        });
        l.set_enabled(false);
        for t in 0..10 {
            assert!(l.admit(t, Entry::Signup, "a", None).is_ok());
        }
        assert_eq!(l.key_count(), 0);
    }

    #[test]
    fn sweeping_forgets_finished_windows_only() {
        let l = limiter(Rule {
            max: 5,
            window_secs: 100,
        });
        l.admit(1000, Entry::Signup, "old", None).unwrap();
        l.admit(1090, Entry::Signup, "new", None).unwrap();
        l.sweep(1105);
        assert_eq!(l.key_count(), 1);
    }

    #[test]
    fn memory_is_bounded_by_dropping_the_quietest_counts() {
        let l = limiter(Rule {
            max: 5,
            window_secs: 100_000,
        });
        for i in 0..(MAX_KEYS + 50) {
            l.admit(i as i64, Entry::Signup, &format!("ip{i}"), None)
                .unwrap();
        }
        assert!(l.key_count() <= MAX_KEYS);
    }
}
