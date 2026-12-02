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
