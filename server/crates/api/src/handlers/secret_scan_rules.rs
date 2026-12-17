//! Secret scan rule management (`/admin/api/secret-scan/*`, `docs/skill-registry-design.md` 5.13,
//! ADR-0021). The console calls these "필터 규칙".
//!
//! `SYSTEM_ADMIN` changes rules with a reason and recent re-authentication; `SKILL_ADMIN` reads and
//! tries patterns. Deputy approvers are refused like every other non-admin. Every change grows the
//! rule set version and is audited with the values before and after, in one transaction. Sample
//! text sent to the test endpoint is used in memory only and is never stored, audited or logged.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use sqlx::{FromRow, Sqlite, Transaction};
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, AdminRole};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::secret_scan::{
    compile_pattern, load_rules_version, test_sample, AllowList, MAX_ALLOW_CHARS,
    MAX_ALLOW_ENTRIES, MAX_DESCRIPTION_CHARS, MAX_NAME_CHARS, MAX_PATTERN_CHARS, MAX_RULES,
    MAX_TEST_SAMPLE_BYTES,
};
use crate::state::AppState;

const READERS: [AdminRole; 2] = [AdminRole::SystemAdmin, AdminRole::SkillAdmin];

const RULE_SELECT: &str = r#"
SELECT r.id, r.name, r.kind, r.pattern, r.match_type, r.case_insensitive, r.description,
       r.action, r.allow_json, r.created_at, r.updated_at,
       (SELECT login_id FROM users WHERE id = r.updated_by) AS updated_by_login_id, r.version
FROM secret_scan_rules r
"#;

#[derive(Debug, Clone, FromRow)]
struct RuleRow {
    id: String,
    name: String,
    kind: String,
    pattern: String,
    match_type: String,
    case_insensitive: bool,
    description: String,
    action: String,
    allow_json: String,
    created_at: String,
    updated_at: String,
    updated_by_login_id: Option<String>,
    version: i64,
}

fn action_from_db(raw: &str) -> Result<ApiSecretScanAction, ApiError> {
    match raw {
        "reject" => Ok(ApiSecretScanAction::Reject),
        "warn" => Ok(ApiSecretScanAction::Warn),
        "off" => Ok(ApiSecretScanAction::Off),
        _ => Err(ApiError::internal("unknown secret scan rule action")),
    }
}

fn action_to_db(action: ApiSecretScanAction) -> &'static str {
    match action {
        ApiSecretScanAction::Reject => "reject",
        ApiSecretScanAction::Warn => "warn",
        ApiSecretScanAction::Off => "off",
    }
}

impl RuleRow {
    fn into_dto(self) -> Result<SecretScanRuleDto, ApiError> {
        Ok(SecretScanRuleDto {
            kind: if self.kind == "builtin" {
                ApiSecretScanRuleKind::Builtin
            } else {
                ApiSecretScanRuleKind::Custom
            },
            match_type: ApiSecretScanMatchType::from_db(&self.match_type)
                .ok_or_else(|| ApiError::internal("unknown secret scan rule match type"))?,
            action: action_from_db(&self.action)?,
            allow: serde_json::from_str(&self.allow_json)
                .map_err(|_| ApiError::internal("read secret scan allow-list"))?,
            id: self.id,
            name: self.name,
            pattern: self.pattern,
            case_insensitive: self.case_insensitive,
            description: self.description,
            created_at: self.created_at,
            updated_at: self.updated_at,
            updated_by_login_id: self.updated_by_login_id,
            version: self.version,
        })
    }
}

/// What the audit log keeps of a rule. Rules are not secret.
fn snapshot(rule: &SecretScanRuleDto) -> Value {
    json!({
        "id": rule.id,
        "name": rule.name,
        "kind": rule.kind,
        "pattern": rule.pattern,
        "matchType": rule.match_type,
        "caseInsensitive": rule.case_insensitive,
        "description": rule.description,
        "action": rule.action,
        "allow": rule.allow,
    })
}

fn invalid(message: &str) -> ApiError {
    ApiError::bad_request("validation_error", message.to_owned())
}

fn builtin_readonly() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "builtin_rule_readonly",
        "A built-in rule's name, pattern and description cannot change and it cannot be deleted",
    )
}

fn version_conflict() -> ApiError {
    ApiError::conflict("version_conflict", "The rule was changed meanwhile")
}

fn checked_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(invalid("name must be 1 to 100 characters"));
    }
    Ok(name.to_owned())
}

/// The pattern is kept as typed: leading or trailing spaces can matter to a `TEXT` rule.
fn checked_pattern(pattern: &str) -> Result<(), ApiError> {
    if pattern.trim().is_empty() || pattern.chars().count() > MAX_PATTERN_CHARS {
        return Err(invalid("pattern must be 1 to 500 characters"));
    }
    Ok(())
}

fn checked_description(description: &str) -> Result<String, ApiError> {
    let description = description.trim();
    if description.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(invalid("description must be at most 500 characters"));
    }
    Ok(description.to_owned())
}

fn checked_allow(entries: &[SecretScanAllowEntryDto]) -> Result<AllowList, ApiError> {
    if entries.len() > MAX_ALLOW_ENTRIES {
        return Err(invalid("allow takes at most 50 entries"));
    }
    if entries
        .iter()
        .any(|e| e.value.is_empty() || e.value.chars().count() > MAX_ALLOW_CHARS)
    {
        return Err(invalid("allow entries must be 1 to 500 characters"));
    }
    Ok(AllowList::compile(entries)?)
}

async fn fetch_rule(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
) -> Result<Option<RuleRow>, ApiError> {
    sqlx::query_as::<_, RuleRow>(&format!("{RULE_SELECT} WHERE r.id = ?"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("load secret scan rule"))
}

/// Grows the rule set version by one and returns it.
async fn bump_rules_version(
    tx: &mut Transaction<'_, Sqlite>,
    now_iso: &str,
) -> Result<u32, ApiError> {
    sqlx::query(
        r#"INSERT INTO policies (key, value_json, version, updated_at)
           VALUES ('secret_scan_rules', '{}', 2, ?)
           ON CONFLICT(key) DO UPDATE SET version = version + 1, updated_at = excluded.updated_at"#,
    )
    .bind(now_iso)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("grow secret scan rule version"))?;
    load_rules_version(&mut **tx).await
}

#[allow(clippy::too_many_arguments)]
async fn audit_rule(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    admin: &AdminAuth,
    action: &str,
    rule_id: &str,
    reason: &str,
    rules_version: u32,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), ApiError> {
    record_audit_tx(
        tx,
        now_unix,
        Some(&admin.user_id),
        action,
        "secret_scan_rule",
        Some(rule_id),
        None,
        "SUCCESS",
        Some(&json!({
            "reason": reason,
            "rulesVersion": rules_version,
            "before": before,
            "after": after,
        })),
    )
    .await
}

/// Lists every rule, built-in rules first.
#[utoipa::path(
    get,
    path = "/admin/api/secret-scan/rules",
    tag = "admin-secret-scan",
    responses(
        (status = 200, description = "Rules and the current rule set version", body = SecretScanRuleListResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody)
    )
)]
pub async fn admin_secret_scan_rules_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<SecretScanRuleListResponse>, ApiError> {
    admin.require_role(&READERS)?;
    let rows = sqlx::query_as::<_, RuleRow>(&format!(
        "{RULE_SELECT} ORDER BY CASE r.kind WHEN 'builtin' THEN 0 ELSE 1 END, r.created_at, r.id"
    ))
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list secret scan rules"))?;
    let items = rows
        .into_iter()
        .map(RuleRow::into_dto)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(SecretScanRuleListResponse {
        rules_version: load_rules_version(&state.db).await?,
        max_rules: MAX_RULES,
        items,
    }))
}

/// Adds a custom rule. Applies from the next finalization; existing versions are not re-scanned.
#[utoipa::path(
    post,
    path = "/admin/api/secret-scan/rules",
    tag = "admin-secret-scan",
    request_body = SecretScanRuleCreateRequest,
    responses(
        (status = 201, description = "Rule added; the rule set version grew by one", body = SecretScanRuleDto),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin (`forbidden`) and recent re-authentication (`reauth_required`)", body = ErrorBody),
        (status = 409, description = "100 rules already exist, built-in rules included (`rule_limit_reached`)", body = ErrorBody),
        (status = 422, description = "The pattern does not compile for the linear-time engine (`invalid_pattern`)", body = ErrorBody)
    )
)]
pub async fn admin_secret_scan_rule_create(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<SecretScanRuleCreateRequest>,
) -> Result<(StatusCode, Json<SecretScanRuleDto>), ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let name = checked_name(&req.name)?;
    checked_pattern(&req.pattern)?;
    let description = checked_description(req.description.as_deref().unwrap_or(""))?;
    checked_allow(&req.allow)?;
    let match_type = req.match_type.unwrap_or(ApiSecretScanMatchType::Text);
    let case_insensitive = req.case_insensitive.unwrap_or(true);
    compile_pattern(&req.pattern, match_type, case_insensitive)?;
    let action = req.action.unwrap_or(ApiSecretScanAction::Warn);
    let allow_json = serde_json::to_string(&req.allow)
        .map_err(|_| ApiError::internal("serialize secret scan allow-list"))?;

    let now_iso = format_unix_utc(now_unix);
    let id = generate_prefixed_id("custom");
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin secret scan rule tx"))?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM secret_scan_rules")
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("count secret scan rules"))?;
    if count >= i64::from(MAX_RULES) {
        return Err(ApiError::conflict(
            "rule_limit_reached",
            "At most 100 rules, built-in rules included",
        ));
    }
    sqlx::query(
        r#"INSERT INTO secret_scan_rules
           (id, name, kind, pattern, match_type, case_insensitive, description, action,
            allow_json, created_by, updated_by, created_at, updated_at, version)
           VALUES (?, ?, 'custom', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)"#,
    )
    .bind(&id)
    .bind(&name)
    .bind(&req.pattern)
    .bind(match_type.as_db())
    .bind(case_insensitive)
    .bind(&description)
    .bind(action_to_db(action))
    .bind(&allow_json)
    .bind(&admin.user_id)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert secret scan rule"))?;
    let rules_version = bump_rules_version(&mut tx, &now_iso).await?;
    let rule = fetch_rule(&mut tx, &id)
        .await?
        .ok_or_else(|| ApiError::internal("read new secret scan rule"))?
        .into_dto()?;
    audit_rule(
        &mut tx,
        now_unix,
        &admin,
        "scan_rule.create",
        &id,
        &reason,
        rules_version,
        None,
        Some(snapshot(&rule)),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit secret scan rule"))?;
    Ok((StatusCode::CREATED, Json(rule)))
}

/// Changes a rule. Only the fields sent change; a built-in rule takes `action` and `allow` only.
#[utoipa::path(
    patch,
    path = "/admin/api/secret-scan/rules/{id}",
    tag = "admin-secret-scan",
    params(("id" = String, Path, description = "Rule ID")),
    request_body = SecretScanRuleUpdateRequest,
    responses(
        (status = 200, description = "Rule changed; the rule set version grew by one", body = SecretScanRuleDto),
        (status = 400, description = "Invalid fields or nothing to change (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin (`forbidden`) and recent re-authentication (`reauth_required`)", body = ErrorBody),
        (status = 404, description = "Unknown rule", body = ErrorBody),
        (status = 409, description = "The rule changed meanwhile (`version_conflict`)", body = ErrorBody),
        (status = 422, description = "`invalid_pattern`, or a built-in rule's name, pattern or description (`builtin_rule_readonly`)", body = ErrorBody)
    )
)]
pub async fn admin_secret_scan_rule_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<SecretScanRuleUpdateRequest>,
) -> Result<Json<SecretScanRuleDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let new_name = req.name.as_deref().map(checked_name).transpose()?;
    if let Some(pattern) = &req.pattern {
        checked_pattern(pattern)?;
    }
    let new_description = req
        .description
        .as_deref()
        .map(checked_description)
        .transpose()?;
    if let Some(allow) = &req.allow {
        checked_allow(allow)?;
    }

    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin secret scan rule tx"))?;
    let Some(row) = fetch_rule(&mut tx, &id).await? else {
        return Err(ApiError::not_found());
    };
    let before = row.into_dto()?;
    if before.version != req.version {
        return Err(version_conflict());
    }
    let touches_definition = new_name.is_some()
        || req.pattern.is_some()
        || req.match_type.is_some()
        || req.case_insensitive.is_some()
        || new_description.is_some();
    if before.kind == ApiSecretScanRuleKind::Builtin && touches_definition {
        return Err(builtin_readonly());
    }

    let mut after = before.clone();
    if let Some(name) = new_name {
        after.name = name;
    }
    if let Some(pattern) = req.pattern {
        after.pattern = pattern;
    }
    if let Some(match_type) = req.match_type {
        after.match_type = match_type;
    }
    if let Some(case_insensitive) = req.case_insensitive {
        after.case_insensitive = case_insensitive;
    }
    if let Some(description) = new_description {
        after.description = description;
    }
    if let Some(action) = req.action {
        after.action = action;
    }
    if let Some(allow) = req.allow {
        after.allow = allow;
    }

    let definition_changed = after.name != before.name
        || after.pattern != before.pattern
        || after.match_type != before.match_type
        || after.case_insensitive != before.case_insensitive
        || after.description != before.description;
    let action_changed = after.action != before.action;
    let allow_changed = after.allow != before.allow;
    if !(definition_changed || action_changed || allow_changed) {
        return Err(invalid("nothing to change"));
    }
    if definition_changed {
        compile_pattern(&after.pattern, after.match_type, after.case_insensitive)?;
    }
    let allow_json = serde_json::to_string(&after.allow)
        .map_err(|_| ApiError::internal("serialize secret scan allow-list"))?;

    let updated = sqlx::query(
        r#"UPDATE secret_scan_rules
           SET name = ?, pattern = ?, match_type = ?, case_insensitive = ?, description = ?,
               action = ?, allow_json = ?, updated_by = ?, updated_at = ?, version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(&after.name)
    .bind(&after.pattern)
    .bind(after.match_type.as_db())
    .bind(after.case_insensitive)
    .bind(&after.description)
    .bind(action_to_db(after.action))
    .bind(&allow_json)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .bind(&id)
    .bind(before.version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update secret scan rule"))?;
    if updated.rows_affected() != 1 {
        return Err(version_conflict());
    }
    let rules_version = bump_rules_version(&mut tx, &now_iso).await?;

    // One audit entry per kind of change, each with its own before and after.
    if definition_changed {
        let pick = |r: &SecretScanRuleDto| {
            json!({
                "name": r.name,
                "pattern": r.pattern,
                "matchType": r.match_type,
                "caseInsensitive": r.case_insensitive,
                "description": r.description,
            })
        };
        audit_rule(
            &mut tx,
            now_unix,
            &admin,
            "scan_rule.update",
            &id,
            &reason,
            rules_version,
            Some(pick(&before)),
            Some(pick(&after)),
        )
        .await?;
    }
    if action_changed {
        audit_rule(
            &mut tx,
            now_unix,
            &admin,
            "scan_rule.action_change",
            &id,
            &reason,
            rules_version,
            Some(json!({ "action": before.action })),
            Some(json!({ "action": after.action })),
        )
        .await?;
    }
    if allow_changed {
        audit_rule(
            &mut tx,
            now_unix,
            &admin,
            "scan_rule.allowlist_change",
            &id,
            &reason,
            rules_version,
            Some(json!({ "allow": before.allow })),
            Some(json!({ "allow": after.allow })),
        )
        .await?;
    }
    let rule = fetch_rule(&mut tx, &id)
        .await?
        .ok_or_else(|| ApiError::internal("read changed secret scan rule"))?
        .into_dto()?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit secret scan rule"))?;
    Ok(Json(rule))
}

/// Deletes a custom rule.
#[utoipa::path(
    delete,
    path = "/admin/api/secret-scan/rules/{id}",
    tag = "admin-secret-scan",
    params(("id" = String, Path, description = "Rule ID")),
    request_body = SecretScanRuleDeleteRequest,
    responses(
        (status = 204, description = "Rule deleted; the rule set version grew by one"),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin (`forbidden`) and recent re-authentication (`reauth_required`)", body = ErrorBody),
        (status = 404, description = "Unknown rule", body = ErrorBody),
        (status = 409, description = "The rule changed meanwhile (`version_conflict`)", body = ErrorBody),
        (status = 422, description = "Built-in rules cannot be deleted (`builtin_rule_readonly`)", body = ErrorBody)
    )
)]
pub async fn admin_secret_scan_rule_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<SecretScanRuleDeleteRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin secret scan rule tx"))?;
    let Some(row) = fetch_rule(&mut tx, &id).await? else {
        return Err(ApiError::not_found());
    };
    let before = row.into_dto()?;
    if before.kind == ApiSecretScanRuleKind::Builtin {
        return Err(builtin_readonly());
    }
    if before.version != req.version {
        return Err(version_conflict());
    }
    let deleted = sqlx::query("DELETE FROM secret_scan_rules WHERE id = ? AND version = ?")
        .bind(&id)
        .bind(req.version)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("delete secret scan rule"))?;
    if deleted.rows_affected() != 1 {
        return Err(version_conflict());
    }
    let rules_version = bump_rules_version(&mut tx, &now_iso).await?;
    audit_rule(
        &mut tx,
        now_unix,
        &admin,
        "scan_rule.delete",
        &id,
        &reason,
        rules_version,
        Some(snapshot(&before)),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit secret scan rule"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tries a pattern on sample text, in memory. Returns positions only, never the matched text.
#[utoipa::path(
    post,
    path = "/admin/api/secret-scan/test",
    tag = "admin-secret-scan",
    request_body = SecretScanTestRequest,
    responses(
        (status = 200, description = "Match positions", body = SecretScanTestResponse),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody),
        (status = 413, description = "Sample larger than 64 KiB", body = ErrorBody),
        (status = 422, description = "The pattern does not compile (`invalid_pattern`)", body = ErrorBody)
    )
)]
pub async fn admin_secret_scan_test(
    State(_state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<SecretScanTestRequest>,
) -> Result<Json<SecretScanTestResponse>, ApiError> {
    admin.require_role(&READERS)?;
    if req.sample.len() > MAX_TEST_SAMPLE_BYTES {
        return Err(ApiError::payload_too_large("sample must be at most 64 KiB"));
    }
    checked_pattern(&req.pattern)?;
    let allow = checked_allow(&req.allow)?;
    let regex = compile_pattern(
        &req.pattern,
        req.match_type.unwrap_or(ApiSecretScanMatchType::Regex),
        req.case_insensitive.unwrap_or(false),
    )?;
    let (matches, truncated) = test_sample(&regex, &allow, &req.sample, req.path.as_deref());
    Ok(Json(SecretScanTestResponse { matches, truncated }))
}
