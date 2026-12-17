use std::collections::HashSet;
use std::sync::Arc;

use axum::async_trait;
use axum::extract::FromRequestParts;
use axum::http::header::{AUTHORIZATION, COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method};
use serde_json::Value;
use sqlx::{Sqlite, SqlitePool, Transaction};
use synapse_lab_crypto::{generate_prefixed_id, hash_token};
use synapse_lab_domain::{format_unix_utc, AdminRole, DelegateKind};

use crate::delegation::active_delegations;
use crate::dto::AdminSettingsDto;
use crate::error::ApiError;
use crate::state::AppState;

pub const ADMIN_COOKIE_NAME: &str = "synapse_lab_console_session";
pub const CSRF_HEADER_NAME: &str = "x-csrf-token";
/// Idle timeouts an account may choose for its console sessions, in minutes
/// (`users.console_idle_minutes`, default 30). There is no "no limit" choice (ADR-0023).
pub const CONSOLE_IDLE_PRESETS_MINUTES: [u32; 5] = [15, 30, 60, 180, 360];
pub const ADMIN_REAUTH_WINDOW_SECONDS: i64 = 5 * 60; // 5 minutes
/// Approval records are kept 90 days by default, read notifications 30 and unread ones 90
/// (ADR-0008, ADR-0019, ADR-0036). Every period is a whole number of days from 1 to 365.
pub const DEFAULT_RETENTION_DAYS: u32 = 90;
pub const DEFAULT_READ_NOTIFICATION_DAYS: u32 = 30;
pub const DEFAULT_UNREAD_NOTIFICATION_DAYS: u32 = 90;
pub const MAX_RETENTION_DAYS: u32 = 365;

/// Authenticated desktop app context (`/v1/synapse-lab/*`).
/// Verified against DB on every request (`users.status == 'ACTIVE'`, non-revoked session).
#[derive(Debug, Clone)]
pub struct AppAuth {
    pub session_id: String,
    pub user_id: String,
    pub login_id: String,
    pub name: String,
    pub department: Option<String>,
    pub family_id: String,
    /// `false` while an administrator has switched the user's skill access off (ADR-0011).
    pub skill_access: bool,
}

/// An app request that may only be made with skill access: every skill and skill share route.
/// Derefs to [`AppAuth`]. Checked right after authentication, so an unknown skill gets the same
/// `403 skill_access_denied` as a known one.
#[derive(Debug, Clone)]
pub struct SkillAuth(pub AppAuth);

impl std::ops::Deref for SkillAuth {
    type Target = AppAuth;
    fn deref(&self) -> &AppAuth {
        &self.0
    }
}

/// Authenticated admin console context (`/admin/api/*`).
/// Strictly cookie-based; never accepts app Bearer tokens.
#[derive(Debug, Clone)]
pub struct AdminAuth {
    pub session_id: String,
    pub user_id: String,
    pub login_id: String,
    pub name: String,
    pub roles: HashSet<AdminRole>,
    /// Deputy appointments in effect. They grant nothing through [`AdminAuth::require_role`].
    pub delegations: HashSet<DelegateKind>,
    /// Active groups where this account is the designated leader.
    pub leader_group_ids: HashSet<String>,
    /// Active groups where this account is a member (includes `leader_group_ids`).
    pub member_group_ids: HashSet<String>,
    pub reauth_at_unix: Option<i64>,
    pub csrf_token_hash: String,
    /// The account's own console idle timeout in minutes (ADR-0023).
    pub idle_minutes: u32,
}

impl AdminAuth {
    pub fn has_any_role(&self, allowed: &[AdminRole]) -> bool {
        allowed.iter().any(|r| self.roles.contains(r))
    }

    pub fn require_role(&self, allowed: &[AdminRole]) -> Result<(), ApiError> {
        if self.has_any_role(allowed) {
            Ok(())
        } else {
            Err(ApiError::forbidden("forbidden", "Insufficient admin role"))
        }
    }

    /// Whether the caller may directly create/delete groups, set initial leaders, and decide
    /// group create/delete requests (`SYSTEM_ADMIN` or `USER_ADMIN`).
    pub fn is_group_admin(&self) -> bool {
        self.has_any_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])
    }

    pub fn is_group_leader(&self) -> bool {
        !self.leader_group_ids.is_empty()
    }

    pub fn leads_group(&self, group_id: &str) -> bool {
        self.leader_group_ids.contains(group_id)
    }

    pub fn is_member_of(&self, group_id: &str) -> bool {
        self.member_group_ids.contains(group_id)
    }

    /// Whether the roles decide this kind in their own right, with the management that goes
    /// with it.
    pub fn manages(&self, kind: DelegateKind) -> bool {
        self.has_any_role(&kind.deciding_roles())
    }

    /// Whether pending requests of this kind may be decided globally, by role or as a deputy.
    pub fn decides(&self, kind: DelegateKind) -> bool {
        self.manages(kind) || self.delegations.contains(&kind)
    }

    /// Whether the caller has any user-approval access (global decider or group leader).
    pub fn can_decide_users(&self) -> bool {
        self.decides(DelegateKind::User) || self.is_group_leader()
    }

    /// Whether the caller has any skill-approval access (global decider or group leader).
    pub fn can_decide_skills(&self) -> bool {
        self.decides(DelegateKind::Skill) || self.is_group_leader()
    }

    /// Whether the caller may open the `콘텐츠 통제 > 스킬` screen (global skill manager or group leader).
    pub fn can_view_skills_panel(&self) -> bool {
        self.manages(DelegateKind::Skill) || self.is_group_leader()
    }

    /// Admits deputies. Endpoints that do not call this stay closed to them.
    pub fn require_decider(&self, kind: DelegateKind) -> Result<(), ApiError> {
        if self.decides(kind) {
            Ok(())
        } else {
            Err(ApiError::forbidden("forbidden", "Insufficient admin role"))
        }
    }

    pub fn require_recent_reauth(&self, now_unix: i64) -> Result<(), ApiError> {
        match self.reauth_at_unix {
            Some(ts) if now_unix - ts <= ADMIN_REAUTH_WINDOW_SECONDS => Ok(()),
            _ => Err(ApiError::forbidden(
                "reauth_required",
                "Recent password re-authentication is required for this action",
            )),
        }
    }
}

pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(AUTHORIZATION)?.to_str().ok()?;
    raw.strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub fn extract_cookie<'a>(headers: &'a HeaderMap, cookie_name: &str) -> Option<&'a str> {
    for val in headers.get_all(COOKIE) {
        let Ok(s) = val.to_str() else {
            continue;
        };
        for pair in s.split(';') {
            let trimmed = pair.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == cookie_name {
                    let token = v.trim();
                    if !token.is_empty() {
                        return Some(token);
                    }
                }
            }
        }
    }
    None
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for AppAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let token = extract_bearer_token(&parts.headers)
            .ok_or_else(|| ApiError::unauthorized("unauthorized", "Missing Bearer access token"))?;
        let token_hash = hash_token(token);
        let now_unix = state.clock.now_unix();

        let row = sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                String,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
            ),
        >(
            r#"SELECT s.id, s.user_id, s.family_id, s.expires_at,
                      u.login_id, COALESCE(u.name, ''), u.department, u.status,
                      s.revoked_at, u.skill_access_revoked_at
               FROM app_sessions s
               JOIN users u ON u.id = s.user_id
               WHERE s.access_hash = ?"#,
        )
        .bind(&token_hash)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("app auth lookup"))?;

        let Some((
            session_id,
            user_id,
            family_id,
            expires_at,
            login_id,
            name,
            department,
            status,
            session_revoked_at,
            skill_access_revoked_at,
        )) = row
        else {
            return Err(ApiError::unauthorized(
                "session_revoked",
                "Session is invalid or revoked",
            ));
        };

        let expires_unix = expires_at.parse::<i64>().unwrap_or(0);
        if session_revoked_at.is_some() || status != "ACTIVE" || expires_unix <= now_unix {
            return Err(ApiError::unauthorized(
                "session_revoked",
                "Session has expired or been revoked",
            ));
        }

        Ok(Self {
            session_id,
            user_id,
            login_id,
            name,
            department,
            family_id,
            skill_access: skill_access_revoked_at.is_none(),
        })
    }
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for SkillAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let auth = AppAuth::from_request_parts(parts, state).await?;
        if !auth.skill_access {
            return Err(ApiError::forbidden(
                "skill_access_denied",
                "Skill access is switched off for this account",
            ));
        }
        Ok(Self(auth))
    }
}

/// An admin session checked exactly like [`AdminAuth`] but without sliding the idle timeout.
/// For requests the console sends on its own, which must not keep a session alive.
#[derive(Debug, Clone)]
pub struct PassiveAdminAuth(pub AdminAuth);

#[async_trait]
impl FromRequestParts<Arc<AppState>> for PassiveAdminAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        authenticate_admin(parts, state, IdleTimeout::Keep)
            .await
            .map(Self)
    }
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for AdminAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        authenticate_admin(parts, state, IdleTimeout::Slide).await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdleTimeout {
    Slide,
    Keep,
}

async fn authenticate_admin(
    parts: &mut Parts,
    state: &Arc<AppState>,
    idle_timeout: IdleTimeout,
) -> Result<AdminAuth, ApiError> {
    // Explicitly ignore Authorization: Bearer — admin API uses cookie sessions only.
    let cookie_token = extract_cookie(&parts.headers, ADMIN_COOKIE_NAME)
        .ok_or_else(|| ApiError::unauthorized("unauthorized", "Admin console login is required"))?;
    let token_hash = hash_token(cookie_token);
    let now_unix = state.clock.now_unix();

    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            String,
            String,
            String,
            String,
            i64,
        ),
    >(
        r#"SELECT s.id, s.user_id, s.csrf_hash, s.reauth_at, s.expires_at,
                      u.login_id, COALESCE(u.name, ''), u.status, u.console_idle_minutes
               FROM admin_sessions s
               JOIN users u ON u.id = s.user_id
               WHERE s.token_hash = ?"#,
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin auth lookup"))?;

    let Some((
        session_id,
        user_id,
        csrf_hash,
        reauth_at,
        expires_at,
        login_id,
        name,
        status,
        idle_minutes,
    )) = row
    else {
        return Err(ApiError::unauthorized(
            "unauthorized",
            "Admin session is invalid or expired",
        ));
    };

    let expires_unix = expires_at.parse::<i64>().unwrap_or(0);
    if status != "ACTIVE" || expires_unix <= now_unix {
        return Err(ApiError::unauthorized(
            "unauthorized",
            "Admin session has expired",
        ));
    }

    // Enforce CSRF token header on all mutating requests.
    if !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
        let provided_csrf = parts
            .headers
            .get(CSRF_HEADER_NAME)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ApiError::forbidden("csrf_invalid", "Missing X-CSRF-Token header"))?;
        if hash_token(provided_csrf) != csrf_hash {
            return Err(ApiError::forbidden(
                "csrf_invalid",
                "Invalid X-CSRF-Token header",
            ));
        }
    }

    let role_rows =
        sqlx::query_as::<_, (String,)>("SELECT role FROM admin_roles WHERE user_id = ?")
            .bind(&user_id)
            .fetch_all(&state.db)
            .await
            .map_err(|_| ApiError::internal("admin role lookup"))?;

    let roles: HashSet<AdminRole> = role_rows
        .into_iter()
        .filter_map(|(r,)| AdminRole::from_db_str(&r))
        .collect();
    let delegations = active_delegations(&state.db, &user_id, now_unix).await?;

    let leader_rows = sqlx::query_as::<_, (String,)>(
        "SELECT id FROM groups WHERE leader_id = ? AND deleted_at IS NULL AND disabled_at IS NULL",
    )
    .bind(&user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("group leader lookup"))?;
    let leader_group_ids: HashSet<String> = leader_rows.into_iter().map(|(id,)| id).collect();

    let member_rows = sqlx::query_as::<_, (String,)>(
        r#"SELECT gm.group_id
           FROM group_members gm
           JOIN groups g ON g.id = gm.group_id
           WHERE gm.user_id = ? AND g.deleted_at IS NULL AND g.disabled_at IS NULL"#,
    )
    .bind(&user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("group membership lookup"))?;
    let mut member_group_ids: HashSet<String> = member_rows.into_iter().map(|(id,)| id).collect();
    member_group_ids.extend(leader_group_ids.iter().cloned());

    if idle_timeout == IdleTimeout::Slide {
        // Slide the account's idle timeout forward.
        let new_expires = (now_unix + idle_minutes * 60).to_string();
        let _ = sqlx::query("UPDATE admin_sessions SET expires_at = ? WHERE id = ?")
            .bind(&new_expires)
            .bind(&session_id)
            .execute(&state.db)
            .await;
    }

    let reauth_at_unix = reauth_at.and_then(|s| s.parse::<i64>().ok());

    Ok(AdminAuth {
        session_id,
        user_id,
        login_id,
        name,
        roles,
        delegations,
        leader_group_ids,
        member_group_ids,
        reauth_at_unix,
        csrf_token_hash: csrf_hash,
        idle_minutes: u32::try_from(idle_minutes).unwrap_or(30),
    })
}

/// Inserts an immutable audit log entry inside an active database transaction.
#[allow(clippy::too_many_arguments)]
pub async fn record_audit_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    actor_id: Option<&str>,
    action: &str,
    target_type: &str,
    target_id: Option<&str>,
    client_ip: Option<&str>,
    result: &str,
    metadata: Option<&Value>,
) -> Result<(), ApiError> {
    let id = generate_prefixed_id("aud");
    let created_at = format_unix_utc(now_unix);
    let metadata_json = metadata.map(|m| m.to_string());
    sqlx::query(
        r#"INSERT INTO audit_logs
           (id, created_at, actor_id, action, target_type, target_id, client_ip, result, metadata_json)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(&created_at)
    .bind(actor_id)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(client_ip)
    .bind(result)
    .bind(&metadata_json)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("audit log insert"))?;
    Ok(())
}

/// Loads effective server policy settings with safe defaults.
pub async fn load_settings(db: &SqlitePool) -> Result<AdminSettingsDto, ApiError> {
    let row = sqlx::query_as::<_, (String, i64)>(
        "SELECT value_json, version FROM policies WHERE key = 'server_settings'",
    )
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load settings"))?;

    if let Some((raw, version)) = row {
        if let Some(mut parsed) = parse_stored_settings(&raw) {
            parsed.version = version;
            return Ok(parsed);
        }
    }

    Ok(AdminSettingsDto {
        version: 1,
        signup_enabled: true,
        max_pending_signups: 500,
        auto_delete_enabled: true,
        user_approval_retention_days: DEFAULT_RETENTION_DAYS,
        skill_approval_retention_days: DEFAULT_RETENTION_DAYS,
        read_notification_retention_days: DEFAULT_READ_NOTIFICATION_DAYS,
        unread_notification_retention_days: DEFAULT_UNREAD_NOTIFICATION_DAYS,
    })
}

/// The privacy terms in force, as `(version, text)` (ADR-0029). Signups show and check these.
pub async fn load_published_terms(db: &SqlitePool) -> Result<(String, String), ApiError> {
    sqlx::query_as::<_, (String, String)>(
        "SELECT version, text FROM terms_versions \
         WHERE published_at IS NOT NULL AND retired_at IS NULL",
    )
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load published terms"))?
    .ok_or_else(|| ApiError::internal("no terms in force"))
}

/// Settings saved by an earlier version lack newer fields. They are filled so that every other
/// saved value survives the upgrade and no period changes:
///
/// - The single `retentionDays` of the first retention release becomes both approval periods.
/// - Notification periods take the values that used to be fixed in code (ADR-0019).
/// - A period saved above the new limit of 365 days is held to it, which keeps the stored value
///   valid for the next update.
fn parse_stored_settings(raw: &str) -> Option<AdminSettingsDto> {
    let mut value: Value = serde_json::from_str(raw).ok()?;
    let fields = value.as_object_mut()?;
    fields
        .entry("autoDeleteEnabled")
        .or_insert(Value::Bool(true));
    let legacy = fields
        .remove("retentionDays")
        .and_then(|v| v.as_u64())
        .map_or(DEFAULT_RETENTION_DAYS, |days| {
            days.clamp(1, u64::from(MAX_RETENTION_DAYS)) as u32
        });
    for (key, default) in [
        ("userApprovalRetentionDays", legacy),
        ("skillApprovalRetentionDays", legacy),
        (
            "readNotificationRetentionDays",
            DEFAULT_READ_NOTIFICATION_DAYS,
        ),
        (
            "unreadNotificationRetentionDays",
            DEFAULT_UNREAD_NOTIFICATION_DAYS,
        ),
    ] {
        let field = fields.entry(key).or_insert(Value::from(default));
        if let Some(days) = field.as_u64() {
            *field = Value::from(days.clamp(1, u64::from(MAX_RETENTION_DAYS)));
        }
    }
    serde_json::from_value(value).ok()
}
