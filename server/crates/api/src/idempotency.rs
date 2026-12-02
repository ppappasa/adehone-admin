//! `Idempotency-Key` handling shared by the skill and artifact APIs (`docs/content-sharing.md` §3).

use axum::http::{HeaderMap, StatusCode};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::error::ApiError;

pub(crate) const IDEMPOTENCY_TTL_SECONDS: i64 = 24 * 3600; // 24 hours

pub(crate) fn extract_idempotency_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) fn hash_json_payload<T: Serialize>(payload: &T) -> String {
    let mut hasher = Sha256::new();
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    hasher.update(&bytes);
    hex::encode(hasher.finalize())
}

/// Returns the stored response for a repeated request, or `409` when the key was used for a
/// different request body.
pub(crate) async fn lookup_idempotency(
    db: &SqlitePool,
    scope_key: &str,
    route: &str,
    key: &str,
    req_hash: &str,
) -> Result<Option<(StatusCode, String)>, ApiError> {
    let existing = sqlx::query_as::<_, (String, i64, String)>(
        r#"SELECT request_hash, response_status, response_body_json
           FROM idempotency_keys
           WHERE scope_key = ? AND route = ? AND idempotency_key = ?"#,
    )
    .bind(scope_key)
    .bind(route)
    .bind(key)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("idempotency lookup"))?;

    if let Some((stored_hash, stored_status, stored_body)) = existing {
        if stored_hash != req_hash {
            return Err(ApiError::conflict(
                "idempotency_conflict",
                "Idempotency-Key was already used with a different request payload",
            ));
        }
        let status = StatusCode::from_u16(stored_status as u16).unwrap_or(StatusCode::OK);
        return Ok(Some((status, stored_body)));
    }
    Ok(None)
}

pub(crate) enum Claim {
    Claimed,
    /// Another request already holds this key and has committed.
    Duplicate,
}

/// Reserves the key as the first statement of a transaction. SQLite serializes writers, so of
/// two concurrent identical requests the second fails here after the first commits instead of
/// performing the work twice.
pub(crate) async fn claim_idempotency_tx(
    tx: &mut Transaction<'_, Sqlite>,
    scope_key: &str,
    route: &str,
    key: &str,
    req_hash: &str,
    expires_unix: i64,
) -> Result<Claim, ApiError> {
    let inserted = sqlx::query(
        r#"INSERT INTO idempotency_keys
           (scope_key, route, idempotency_key, request_hash, response_status, response_body_json, expires_at)
           VALUES (?, ?, ?, ?, 0, '{}', ?)"#,
    )
    .bind(scope_key)
    .bind(route)
    .bind(key)
    .bind(req_hash)
    .bind(expires_unix.to_string())
    .execute(&mut **tx)
    .await;
    match inserted {
        Ok(_) => Ok(Claim::Claimed),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Ok(Claim::Duplicate),
        Err(_) => Err(ApiError::internal("claim idempotency key")),
    }
}

/// Stores the response for a key reserved with [`claim_idempotency_tx`].
pub(crate) async fn complete_idempotency_tx(
    tx: &mut Transaction<'_, Sqlite>,
    scope_key: &str,
    route: &str,
    key: &str,
    status: StatusCode,
    body_json: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"UPDATE idempotency_keys SET response_status = ?, response_body_json = ?
           WHERE scope_key = ? AND route = ? AND idempotency_key = ?"#,
    )
    .bind(i64::from(status.as_u16()))
    .bind(body_json)
    .bind(scope_key)
    .bind(route)
    .bind(key)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("complete idempotency key"))?;
    Ok(())
}
