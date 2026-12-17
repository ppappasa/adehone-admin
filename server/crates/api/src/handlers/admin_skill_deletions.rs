//! Skill deletion requests, administrator side (`docs/skill-registry-design.md` 4.6, 9.3,
//! ADR-0018).
//!
//! Deputy approvers (ADR-0009) are refused by all three: they check the role, not
//! `require_decider`.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use sqlx::FromRow;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, AdminRole, UserStatus};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::notifications::notify_tx;
use crate::handlers::skill_deletion::closed_request;
use crate::pagination::{merge_pages, Keyed, KeyedPage, QueueSearch, PAGE_SIZE};
use crate::skill_catalog::{empty_stats, load_stats};
use crate::skill_review::{
    delete_skill_tx, record_deletion_request_review_tx, ReviewAction, ReviewEntry,
};
use crate::state::AppState;

/// Deputies hold no admin role, so this refuses them (ADR-0009, ADR-0018).
fn require_skill_admin(admin: &AdminAuth) -> Result<(), ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::SkillAdmin])
}

#[derive(Debug, Deserialize)]
pub struct DeletionQueueQuery {
    pub q: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Debug, FromRow)]
struct DeletionRow {
    id: String,
    skill_id: String,
    skill_name: String,
    version: i64,
    owner_id: String,
    owner_login_id: String,
    owner_name: String,
    owner_status: String,
    requested_by_login_id: Option<String>,
    reason: String,
    latest_version_number: Option<i64>,
    has_pending_version: bool,
    created_at: String,
}

const QUEUE_FILTERS: &str = r#"r.status = 'PENDING' AND s.deleted_at IS NULL
    AND (?1 IS NULL OR LOWER(s.name) LIKE ?1 OR LOWER(u.login_id) LIKE ?1)
    AND (?2 IS NULL OR r.created_at >= ?2)
    AND (?3 IS NULL OR r.created_at <= ?3)"#;

/// Lists deletion requests waiting for a decision, newest first. Deputy approvers get `403`.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/skill-deletions",
    tag = "admin-approvals",
    params(
        ("q" = Option<String>, Query, description = "Skill name or owner login ID contains this text"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending deletion requests", body = AdminSkillDeletionRequestListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin; deputies are refused", body = ErrorBody)
    )
)]
pub async fn admin_skill_deletions_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<DeletionQueueQuery>,
) -> Result<Json<AdminSkillDeletionRequestListResponse>, ApiError> {
    require_skill_admin(&admin)?;
    let search = QueueSearch::parse(
        query.q.as_deref(),
        query.from.as_deref(),
        query.to.as_deref(),
        query.cursor.as_deref(),
    )?;
    let page = pending_skill_deletions(&state, &search).await?;
    let (items, next_cursor, total) = merge_pages(vec![page]);
    Ok(Json(AdminSkillDeletionRequestListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// Whether the caller may list and decide deletion requests; deputies may not.
pub(crate) fn decides_skill_deletions(admin: &AdminAuth) -> bool {
    require_skill_admin(admin).is_ok()
}

/// Deletion requests waiting for a decision past the search's cursor, newest first, for the
/// deletion queue and the merged skill queue. The caller checks the role.
pub(crate) async fn pending_skill_deletions(
    state: &AppState,
    search: &QueueSearch<'_>,
) -> Result<KeyedPage<AdminSkillDeletionRequestDto>, ApiError> {
    let (cursor_created_at, cursor_id) = &search.cursor;
    let rows = sqlx::query_as::<_, DeletionRow>(&format!(
        r#"SELECT r.id, r.skill_id, s.name AS skill_name, r.version,
                  s.owner_id, u.login_id AS owner_login_id, COALESCE(u.name, '') AS owner_name,
                  u.status AS owner_status,
                  CASE WHEN ru.status = 'DELETED' THEN NULL ELSE ru.login_id END
                    AS requested_by_login_id,
                  r.reason,
                  (SELECT l.version_number FROM skill_versions l
                   WHERE l.skill_id = s.id AND l.status = 'ACTIVE'
                   ORDER BY l.version_number DESC, l.created_at DESC, l.id DESC LIMIT 1) AS latest_version_number,
                  EXISTS(SELECT 1 FROM skill_versions p
                         WHERE p.skill_id = s.id AND p.status = 'PENDING') AS has_pending_version,
                  r.created_at
           FROM skill_deletion_requests r
           JOIN skills s ON s.id = r.skill_id
           JOIN users u ON u.id = s.owner_id
           LEFT JOIN users ru ON ru.id = r.requested_by
           WHERE {QUEUE_FILTERS}
             AND (?4 IS NULL OR r.created_at < ?4 OR (r.created_at = ?4 AND r.id < ?5))
           ORDER BY r.created_at DESC, r.id DESC
           LIMIT ?6"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .bind(cursor_created_at)
    .bind(cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list deletion requests"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*)
           FROM skill_deletion_requests r
           JOIN skills s ON s.id = r.skill_id
           JOIN users u ON u.id = s.owner_id
           WHERE {QUEUE_FILTERS}"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count deletion requests"))?;

    let mut stats = load_stats(&state.db, state.clock.now_unix()).await?;
    let rows = rows
        .into_iter()
        .map(|row| Keyed {
            created_at: row.created_at.clone(),
            id: row.id.clone(),
            item: AdminSkillDeletionRequestDto {
                stats: stats.remove(&row.skill_id).unwrap_or_else(empty_stats),
                owner_status: UserStatus::from_db_str(&row.owner_status)
                    .unwrap_or(UserStatus::Deleted)
                    .into(),
                latest_version_number: row.latest_version_number.map(|n| n.max(0) as u32),
                id: row.id,
                skill_id: row.skill_id,
                skill_name: row.skill_name,
                version: row.version,
                owner_id: row.owner_id,
                owner_login_id: row.owner_login_id,
                owner_name: row.owner_name,
                requested_by_login_id: row.requested_by_login_id,
                reason: row.reason,
                has_pending_version: row.has_pending_version,
                requested_at: row.created_at,
            },
        })
        .collect();
    Ok(KeyedPage {
        rows,
        total: total.max(0) as u64,
    })
}

struct Decision {
    request_id: String,
    owner_id: String,
    skill_name: String,
}

/// Locks the skill, checks that the request is still pending at the version the administrator
/// saw, and closes it with the decision. Runs inside the caller's transaction.
async fn close_request_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    now_unix: i64,
    admin: &AdminAuth,
    (skill_id, request_id): (&str, &str),
    version: i64,
    (status, decision_reason): (&str, Option<&str>),
) -> Result<Decision, ApiError> {
    // Writing first takes the write lock, so what is checked below cannot change before the
    // decision is stored.
    let locked =
        sqlx::query("UPDATE skills SET version = version WHERE id = ? AND deleted_at IS NULL")
            .bind(skill_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("lock skill for deletion decision"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT status, version FROM skill_deletion_requests WHERE id = ? AND skill_id = ?",
    )
    .bind(request_id)
    .bind(skill_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("lookup deletion request"))?;
    match row {
        None => return Err(ApiError::not_found()),
        Some((current, _)) if current != "PENDING" => return Err(closed_request()),
        Some((_, current_version)) if current_version != version => {
            return Err(ApiError::conflict(
                "version_conflict",
                "Resource was modified concurrently; reload and retry",
            ))
        }
        Some(_) => {}
    }
    let now_iso = format_unix_utc(now_unix);
    sqlx::query(
        r#"UPDATE skill_deletion_requests
           SET status = ?, decided_by = ?, decision_reason = ?, decided_at = ?, closed_at = ?,
               version = version + 1
           WHERE id = ?"#,
    )
    .bind(status)
    .bind(&admin.user_id)
    .bind(decision_reason)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(request_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("decide deletion request"))?;
    let (owner_id, skill_name): (String, String) =
        sqlx::query_as("SELECT owner_id, name FROM skills WHERE id = ?")
            .bind(skill_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("read skill of deletion request"))?;
    Ok(Decision {
        request_id: request_id.to_owned(),
        owner_id,
        skill_name,
    })
}

/// Approves a deletion request: the skill is deleted, a version waiting for review is
/// `WITHDRAWN` and the name is freed, exactly as in a direct deletion.
/// The status change, history (`DELETED`), audit (`skill.delete_approve`) and the owner's
/// `skill.deletion_approved` notification are written in one transaction.
///
/// Needs a recent password re-authentication, like a direct deletion. An owner who is an
/// administrator may approve their own request. `reason` is optional here.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/deletion-requests/{request_id}/approve",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("request_id" = String, Path, description = "Deletion request ID")
    ),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 204, description = "Request approved and skill deleted"),
        (status = 400, description = "Reason longer than 500 characters (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin (deputies are refused), CSRF failure, or recent re-authentication missing (`reauth_required`)", body = ErrorBody),
        (status = 404, description = "Skill or request not found", body = ErrorBody),
        (status = 409, description = "Version conflict, or the request is no longer pending (`deletion_request_closed`)", body = ErrorBody)
    )
)]
pub async fn admin_skill_deletion_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, request_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    require_skill_admin(&admin)?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = match req.reason.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(_) => Some(validate_mandatory_reason(req.reason.as_deref())?),
    };
    approve_one(
        &state,
        &admin,
        (&skill_id, &request_id),
        req.version,
        reason,
        false,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Approves several deletion requests at once (ADR-0028): each exactly like a single approval,
/// in its own transaction, with one outcome per item, so one stale row does not hold back the
/// others. The recent re-authentication is checked once, for the whole request.
#[utoipa::path(
    post,
    path = "/admin/api/skills/deletion-requests/bulk-approve",
    tag = "admin-skills",
    request_body = AdminSkillDeletionBulkApproveRequest,
    responses(
        (status = 200, description = "Per-request approval outcomes", body = AdminSkillDeletionBulkApproveResponse),
        (status = 400, description = "More than 50 items", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin (deputies are refused), CSRF failure, or recent re-authentication missing (`reauth_required`)", body = ErrorBody)
    )
)]
pub async fn admin_skill_deletions_bulk_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminSkillDeletionBulkApproveRequest>,
) -> Result<Json<AdminSkillDeletionBulkApproveResponse>, ApiError> {
    require_skill_admin(&admin)?;
    admin.require_recent_reauth(state.clock.now_unix())?;
    if req.items.len() > PAGE_SIZE {
        return Err(ApiError::bad_request(
            "validation_error",
            "At most 50 deletion requests can be approved at once",
        ));
    }
    let mut results = Vec::with_capacity(req.items.len());
    for item in req.items {
        let outcome = approve_one(
            &state,
            &admin,
            (&item.skill_id, &item.request_id),
            item.version,
            None,
            true,
        )
        .await;
        results.push(AdminSkillDeletionBulkApproveResultItemDto {
            skill_id: item.skill_id,
            request_id: item.request_id,
            ok: outcome.is_ok(),
            error_code: outcome.err().map(|e| e.body.code),
        });
    }
    Ok(Json(AdminSkillDeletionBulkApproveResponse { results }))
}

/// Approves one deletion request and deletes the skill, in one transaction with its history,
/// audit record (`skill.delete_approve`, or `skill.delete_bulk_approve` in a bulk decision) and
/// the owner's notification. The caller checks the role and the re-authentication.
async fn approve_one(
    state: &AppState,
    admin: &AdminAuth,
    (skill_id, request_id): (&str, &str),
    version: i64,
    reason: Option<String>,
    bulk: bool,
) -> Result<(), ApiError> {
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin deletion approve tx"))?;
    let decision = close_request_tx(
        &mut tx,
        now_unix,
        admin,
        (skill_id, request_id),
        version,
        ("APPROVED", reason.as_deref()),
    )
    .await?;
    let withdrawn = delete_skill_tx(
        &mut tx,
        now_unix,
        skill_id,
        &admin.user_id,
        reason.as_deref(),
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if bulk {
            "skill.delete_bulk_approve"
        } else {
            "skill.delete_approve"
        },
        "skill",
        Some(skill_id),
        None,
        "SUCCESS",
        Some(&json!({
            "requestId": decision.request_id,
            "skillName": decision.skill_name,
            "reason": reason,
            "withdrawnVersionId": withdrawn,
            "ownDecision": decision.owner_id == admin.user_id,
        })),
    )
    .await?;
    notify_tx(
        &mut tx,
        now_unix,
        &decision.owner_id,
        "skill.deletion_approved",
        "스킬 폐기 요청이 승인되었습니다",
        &format!("{} 스킬이 폐기되었습니다.", decision.skill_name),
        Some(&NotificationRefDto {
            ref_type: "skill".to_owned(),
            skill_id: Some(skill_id.to_owned()),
            version_id: None,
            group_id: None,
            request_id: None,
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit deletion approve"))?;
    Ok(())
}

/// Rejects a deletion request with a reason the owner can read; the skill stays. The status
/// change, history (`DELETE_REQUEST_REJECTED`), audit (`skill.delete_reject`) and the owner's
/// `skill.deletion_rejected` notification are written in one transaction.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/deletion-requests/{request_id}/reject",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("request_id" = String, Path, description = "Deletion request ID")
    ),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 204, description = "Request rejected"),
        (status = 400, description = "Reason missing (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin (deputies are refused), or CSRF failure", body = ErrorBody),
        (status = 404, description = "Skill or request not found", body = ErrorBody),
        (status = 409, description = "Version conflict, or the request is no longer pending (`deletion_request_closed`)", body = ErrorBody)
    )
)]
pub async fn admin_skill_deletion_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, request_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    require_skill_admin(&admin)?;
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    let now_unix = state.clock.now_unix();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin deletion reject tx"))?;
    let decision = close_request_tx(
        &mut tx,
        now_unix,
        &admin,
        (&skill_id, &request_id),
        req.version,
        ("REJECTED", Some(&reason)),
    )
    .await?;
    record_deletion_request_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id: &skill_id,
            version_id: None,
            action: ReviewAction::DeleteRequestRejected,
            scope: None,
            reason: Some(&reason),
            actor_id: Some(&admin.user_id),
        },
        &decision.request_id,
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "skill.delete_reject",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        Some(&json!({
            "requestId": decision.request_id,
            "skillName": decision.skill_name,
            "reason": reason,
            "ownDecision": decision.owner_id == admin.user_id,
        })),
    )
    .await?;
    notify_tx(
        &mut tx,
        now_unix,
        &decision.owner_id,
        "skill.deletion_rejected",
        "스킬 폐기 요청이 반려되었습니다",
        &format!(
            "{} 스킬의 폐기 요청이 반려되었습니다. 사유: {reason}",
            decision.skill_name
        ),
        Some(&NotificationRefDto {
            ref_type: "skill".to_owned(),
            skill_id: Some(skill_id.clone()),
            version_id: None,
            group_id: None,
            request_id: None,
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit deletion reject"))?;
    Ok(StatusCode::NO_CONTENT)
}
