//! Keyset cursors over `(created_at, id)`, matching `ORDER BY created_at DESC, id DESC`.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use base64::Engine;

use axum::http::StatusCode;

use crate::error::ApiError;

pub(crate) const PAGE_SIZE: usize = 50;

pub(crate) fn encode_cursor(created_at: &str, id: &str) -> String {
    B64URL.encode(format!("{created_at}\n{id}"))
}

pub(crate) fn decode_cursor(
    cursor: Option<&str>,
) -> Result<(Option<String>, Option<String>), ApiError> {
    let Some(raw) = cursor.filter(|c| !c.is_empty()) else {
        return Ok((None, None));
    };
    B64URL
        .decode(raw)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| {
            let (created_at, id) = text.split_once('\n')?;
            Some((Some(created_at.to_owned()), Some(id.to_owned())))
        })
        .ok_or_else(|| ApiError::bad_request("validation_error", "Invalid cursor"))
}

/// A cursor for a list that can be sorted several ways. `recent` keeps the `(created_at, id)`
/// format; the other sorts carry their name, so a cursor cannot be replayed under another sort
/// (`422`). A cursor that is not a cursor at all is `400`, as for [`decode_cursor`].
pub(crate) fn encode_sorted_cursor(sort: &str, key: &str, id: &str) -> String {
    B64URL.encode(format!("{sort}\n{key}\n{id}"))
}

pub(crate) fn decode_sorted_cursor(
    cursor: Option<&str>,
    sort: &str,
) -> Result<Option<(String, String)>, ApiError> {
    let Some(raw) = cursor.filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    let text = B64URL
        .decode(raw)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| ApiError::bad_request("validation_error", "Invalid cursor"))?;
    let parts: Vec<&str> = text.split('\n').collect();
    let mismatch = || {
        ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
            "This cursor belongs to another sort",
        )
    };
    match (sort, parts.as_slice()) {
        ("recent", [created_at, id]) => Ok(Some(((*created_at).to_owned(), (*id).to_owned()))),
        ("recent", [_, _, _]) => Err(mismatch()),
        (_, [tag, key, id]) if *tag == sort => Ok(Some(((*key).to_owned(), (*id).to_owned()))),
        (_, [_, _, _] | [_, _]) => Err(mismatch()),
        _ => Err(ApiError::bad_request("validation_error", "Invalid cursor")),
    }
}

/// List time filters are compared as text, so they must use the stored format exactly
/// (`2026-12-01T00:00:00Z`). Empty means no bound.
pub(crate) fn parse_timestamp(value: Option<&str>) -> Result<Option<&str>, ApiError> {
    const SHAPE: &[u8] = b"0000-00-00T00:00:00Z";
    let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let matches_shape = raw.len() == SHAPE.len()
        && raw.bytes().zip(SHAPE).all(|(c, &s)| match s {
            b'0' => c.is_ascii_digit(),
            literal => c == literal,
        });
    if matches_shape {
        Ok(Some(raw))
    } else {
        Err(ApiError::bad_request(
            "validation_error",
            "Timestamps must look like 2026-12-01T00:00:00Z",
        ))
    }
}

/// An optional choice among fixed lowercase values; anything else is a validation error.
pub(crate) fn parse_choice<'a>(
    value: Option<&'a str>,
    allowed: &[&str],
    name: &str,
) -> Result<Option<&'a str>, ApiError> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(v) if allowed.contains(&v) => Ok(Some(v)),
        Some(_) => Err(ApiError::bad_request(
            "validation_error",
            &format!("{name} must be one of {}", allowed.join(", ")),
        )),
    }
}
