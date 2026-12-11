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

/// A search shared by the pending queues: name or login ID text and request time bounds, already
/// validated, and the `(created_at, id)` cursor the page starts after.
pub(crate) struct QueueSearch<'a> {
    pub q_like: Option<String>,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub cursor: (Option<String>, Option<String>),
}

impl<'a> QueueSearch<'a> {
    pub(crate) fn parse(
        q: Option<&str>,
        from: Option<&'a str>,
        to: Option<&'a str>,
        cursor: Option<&str>,
    ) -> Result<Self, ApiError> {
        Ok(Self {
            q_like: q
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!("%{}%", s.to_ascii_lowercase())),
            from: parse_timestamp(from)?,
            to: parse_timestamp(to)?,
            cursor: decode_cursor(cursor)?,
        })
    }
}

/// One row of a queue with the `(created_at, id)` key it is ordered by.
pub(crate) struct Keyed<T> {
    pub created_at: String,
    pub id: String,
    pub item: T,
}

/// Up to `PAGE_SIZE + 1` rows of one queue past a cursor, newest first, and how many rows match
/// the filters across all pages.
pub(crate) struct KeyedPage<T> {
    pub rows: Vec<Keyed<T>>,
    pub total: u64,
}

/// Merges queues read past the same cursor into one page, newest first. Each queue holds up to
/// `PAGE_SIZE + 1` rows, so the first `PAGE_SIZE + 1` of the merged rows are exactly the next ones
/// across all queues, and the cursor of the last row kept continues every queue at once. IDs of
/// different queues carry different prefixes, so `(created_at, id)` never ties between them.
pub(crate) fn merge_pages<T>(pages: Vec<KeyedPage<T>>) -> (Vec<T>, Option<String>, u64) {
    let total = pages.iter().map(|p| p.total).sum();
    let mut rows: Vec<Keyed<T>> = pages.into_iter().flat_map(|p| p.rows).collect();
    rows.sort_by(|a, b| (&b.created_at, &b.id).cmp(&(&a.created_at, &a.id)));
    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|r| encode_cursor(&r.created_at, &r.id));
    (
        rows.into_iter().map(|r| r.item).collect(),
        next_cursor,
        total,
    )
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn page(prefix: &str, times: &[&str], total: u64) -> KeyedPage<String> {
        KeyedPage {
            rows: times
                .iter()
                .enumerate()
                .map(|(i, t)| Keyed {
                    created_at: (*t).to_owned(),
                    id: format!("{prefix}_{i}"),
                    item: format!("{prefix}@{t}"),
                })
                .collect(),
            total,
        }
    }

    #[test]
    fn merges_newest_first_and_sums_totals() {
        let (items, next, total) = merge_pages(vec![
            page("ver", &["2026-12-11T10:00:00Z", "2026-12-11T08:00:00Z"], 2),
            page("sdr", &["2026-12-11T09:00:00Z"], 1),
        ]);
        assert_eq!(
            items,
            [
                "ver@2026-12-11T10:00:00Z",
                "sdr@2026-12-11T09:00:00Z",
                "ver@2026-12-11T08:00:00Z"
            ]
        );
        assert_eq!(next, None);
        assert_eq!(total, 3);
    }

    #[test]
    fn a_full_page_continues_after_its_last_row() {
        let times: Vec<String> = (0..=PAGE_SIZE)
            .map(|i| format!("2026-12-11T{:02}:{:02}:00Z", 23 - i / 60, 59 - i % 60))
            .collect();
        let refs: Vec<&str> = times.iter().map(String::as_str).collect();
        let (items, next, _) = merge_pages(vec![
            page("ver", &refs[..30], 30),
            page("sdr", &refs[30..], 21),
        ]);
        assert_eq!(items.len(), PAGE_SIZE);
        let last = &times[PAGE_SIZE - 1];
        assert_eq!(next, Some(encode_cursor(last, "sdr_19")));
    }
}
