//! Per-user notification inbox (`docs/skill-registry-design.md` 5.10, 7, ADR-0019).
//!
//! Notifications are written by [`notify_tx`] in the same transaction as the state change they
//! report. These routes need a valid app session but not skill access, so they never return
//! `403 skill_access_denied`.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use sqlx::{Sqlite, Transaction};
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::format_unix_utc;

use crate::auth_extractors::AppAuth;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::pagination::{decode_cursor, encode_cursor, PAGE_SIZE};
use crate::state::AppState;

const MAX_READ_IDS: usize = 100;

#[derive(Debug, Deserialize)]
pub struct NotificationsQuery {
    pub unread: Option<String>,
    pub cursor: Option<String>,
}

/// Lists the caller's notifications, newest first, 50 per page.
///
/// Notifications are independent of the skill access permission: this route never returns
/// `403 skill_access_denied`.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/notifications",
    tag = "synapse-lab-notifications",
    params(
        ("unread" = Option<bool>, Query, description = "`true` returns only unread notifications"),
        ("cursor" = Option<String>, Query, description = "Opaque cursor from `nextCursor`")
    ),
    responses(
        (status = 200, description = "Paginated notifications", body = NotificationListResponse),
        (status = 400, description = "Invalid `unread` or `cursor` (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_notifications_list(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Query(query): Query<NotificationsQuery>,
) -> Result<Json<NotificationListResponse>, ApiError> {
    let unread_only = match query.unread.as_deref() {
        None | Some("" | "false") => false,
        Some("true") => true,
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "unread must be true or false",
            ))
        }
    };
    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    #[allow(clippy::type_complexity)]
    let mut rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT id, kind, title, body, ref_json, created_at, read_at
           FROM notifications
           WHERE user_id = ?1
             AND (?2 IS NULL OR created_at < ?2 OR (created_at = ?2 AND id < ?3))
             AND (?4 = 0 OR read_at IS NULL)
           ORDER BY created_at DESC, id DESC
           LIMIT ?5"#,
    )
    .bind(&auth.user_id)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .bind(i64::from(unread_only))
    .bind((PAGE_SIZE + 1) as i64)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("notification list"))?;

    let next_cursor = if rows.len() > PAGE_SIZE {
        rows.truncate(PAGE_SIZE);
        rows.last().map(|r| encode_cursor(&r.5, &r.0))
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(
            |(id, kind, title, body, ref_json, created_at, read_at)| NotificationDto {
                id,
                kind,
                title,
                body,
                reference: ref_json.and_then(|j| serde_json::from_str(&j).ok()),
                created_at,
                read_at,
            },
        )
        .collect();
    Ok(Json(NotificationListResponse { items, next_cursor }))
}

/// Marks notifications read. Ids that do not exist or belong to someone else are ignored.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/notifications/read",
    tag = "synapse-lab-notifications",
    request_body = NotificationsReadRequest,
    responses(
        (status = 204, description = "Marked read"),
        (status = 400, description = "Neither or both of `ids` and `all`, or more than 100 ids (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_notifications_read(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    ApiJson(body): ApiJson<NotificationsReadRequest>,
) -> Result<StatusCode, ApiError> {
    let now = format_unix_utc(state.clock.now_unix());
    match (body.ids, body.all) {
        (Some(ids), None | Some(false)) => {
            if ids.is_empty() || ids.len() > MAX_READ_IDS {
                return Err(ApiError::bad_request(
                    "validation_error",
                    "ids must hold 1 to 100 entries",
                ));
            }
            let ids_json =
                serde_json::to_string(&ids).map_err(|_| ApiError::internal("notification ids"))?;
            sqlx::query(
                r#"UPDATE notifications SET read_at = ?1
                   WHERE user_id = ?2 AND read_at IS NULL
                     AND id IN (SELECT value FROM json_each(?3))"#,
            )
            .bind(&now)
            .bind(&auth.user_id)
            .bind(&ids_json)
            .execute(&state.db)
            .await
            .map_err(|_| ApiError::internal("notification read"))?;
        }
        (None, Some(true)) => {
            sqlx::query(
                "UPDATE notifications SET read_at = ?1 WHERE user_id = ?2 AND read_at IS NULL",
            )
            .bind(&now)
            .bind(&auth.user_id)
            .execute(&state.db)
            .await
            .map_err(|_| ApiError::internal("notification read"))?;
        }
        _ => {
            return Err(ApiError::bad_request(
                "validation_error",
                "Send exactly one of ids or all: true",
            ))
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Number of the user's unread notifications, for `session/status`.
pub async fn unread_count(state: &AppState, user_id: &str) -> Result<u32, ApiError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE user_id = ? AND read_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("notification count"))?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Records a notification inside the caller's transaction. `title` and `body` are plain text made
/// by the server and must never hold secret values (the secret scan reports paths and rule ids
/// only).
pub async fn notify_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    user_id: &str,
    kind: &str,
    title: &str,
    body: &str,
    reference: Option<&NotificationRefDto>,
) -> Result<String, ApiError> {
    let id = generate_prefixed_id("ntf");
    let ref_json = reference
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| ApiError::internal("notification ref"))?;
    sqlx::query(
        r#"INSERT INTO notifications (id, user_id, kind, title, body, ref_json, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(&ref_json)
    .bind(format_unix_utc(now_unix))
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("notification insert"))?;
    Ok(id)
}

/// The reference of a notification about a skill or one of its versions.
pub fn skill_ref(skill_id: &str, version_id: Option<&str>) -> NotificationRefDto {
    NotificationRefDto {
        ref_type: "skill".to_owned(),
        skill_id: Some(skill_id.to_owned()),
        version_id: version_id.map(str::to_owned),
        group_id: None,
        request_id: None,
    }
}

/// The reference of a notification about a group or group request.
pub fn group_ref(group_id: Option<&str>, request_id: Option<&str>) -> NotificationRefDto {
    NotificationRefDto {
        ref_type: "group".to_owned(),
        skill_id: None,
        version_id: None,
        group_id: group_id.map(str::to_owned),
        request_id: request_id.map(str::to_owned),
    }
}

/// The reference of a notification about a request to reset the account's registered device.
pub fn device_reset_ref(request_id: &str) -> NotificationRefDto {
    NotificationRefDto {
        ref_type: "device_reset".to_owned(),
        skill_id: None,
        version_id: None,
        group_id: None,
        request_id: Some(request_id.to_owned()),
    }
}

/// ` v3` for an approved version, empty when the version has no number.
pub async fn version_label_tx(
    tx: &mut Transaction<'_, Sqlite>,
    version_id: &str,
) -> Result<String, ApiError> {
    let number: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT version_number FROM skill_versions WHERE id = ?")
            .bind(version_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("lookup version number"))?;
    Ok(number
        .and_then(|(n,)| n)
        .map(|n| format!(" v{n}"))
        .unwrap_or_default())
}
