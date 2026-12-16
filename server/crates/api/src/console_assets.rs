//! Serves the embedded admin console under `/console` (docs/architecture.md §4.4, §4.6).
//!
//! Only files baked in at build time are served, so there is no filesystem lookup and no path
//! traversal surface. Unknown paths without a file extension fall back to `index.html` so the
//! single-page app can handle its own routes; missing files (`/console/assets/x.js`) stay 404.

use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, REFERRER_POLICY};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};

use crate::error::ApiError;

include!(concat!(env!("OUT_DIR"), "/console_assets.rs"));

const PREFIX: &str = "/console/";

/// `true` when the binary was built with a console bundle.
pub fn is_embedded() -> bool {
    CONSOLE_ASSETS
        .iter()
        .any(|(path, _, _)| *path == "index.html")
}

fn lookup(path: &str) -> Option<&'static (&'static str, &'static [u8], &'static str)> {
    CONSOLE_ASSETS.iter().find(|(p, _, _)| *p == path)
}

fn asset_response(path: &str, bytes: &'static [u8], content_type: &'static str) -> Response {
    // Vite fingerprints everything under assets/, so it can be cached forever. index.html must
    // always be revalidated or a new release would keep pointing at deleted bundles.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [(CONTENT_TYPE, content_type), (CACHE_CONTROL, cache)],
        bytes,
    )
        .into_response()
}

pub async fn console_root() -> Redirect {
    Redirect::permanent(PREFIX)
}

/// The open account pages (`/signup`, `/signup/resubmit`, `/recovery/password`,
/// `/recovery/login-id`; ADR-0035, ADR-0044): the console bundle's second entry, open without a
/// session; the page picks what to draw from the path. It sets no cookie and keeps the console's CSP.
pub async fn signup_page() -> Response {
    let Some((path, bytes, content_type)) = lookup("signup.html") else {
        return ApiError::not_found().into_response();
    };
    let mut res = asset_response(path, bytes, content_type);
    res.headers_mut().insert(
        REFERRER_POLICY,
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    res
}

pub async fn console_asset(uri: Uri) -> Response {
    let Some(rel) = uri.path().strip_prefix(PREFIX) else {
        return ApiError::not_found().into_response();
    };
    let rel = if rel.is_empty() { "index.html" } else { rel };

    if let Some((path, bytes, content_type)) = lookup(rel) {
        return asset_response(path, bytes, content_type);
    }
    let last_segment = rel.rsplit('/').next().unwrap_or(rel);
    if !last_segment.contains('.') {
        if let Some((path, bytes, content_type)) = lookup("index.html") {
            return asset_response(path, bytes, content_type);
        }
    }
    ApiError::not_found().into_response()
}
