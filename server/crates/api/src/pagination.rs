//! Keyset cursors over `(created_at, id)`, matching `ORDER BY created_at DESC, id DESC`.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use base64::Engine;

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
