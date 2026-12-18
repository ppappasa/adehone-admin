//! Email and phone number of an account or a signup submission, encrypted at rest (ADR-0026).
//!
//! Both values are sealed together into one column: a fresh AES-256-GCM key per value, wrapped by
//! the master key like skill content keys, with the row's identity as associated data so a sealed
//! value copied to another row does not open. Plaintext lives only in memory, in zeroizing
//! buffers, while a response is built.

use serde::{Deserialize, Serialize};
use synapse_lab_crypto::{hmac_sha256_hex, verify_hmac_sha256_hex};
use synapse_lab_domain::{mask_email, mask_phone};
use zeroize::Zeroizing;

use crate::error::ApiError;
use crate::sealed::{open_bytes, seal_bytes};
use crate::state::AppState;

/// Associated data for an account's current contact details.
pub(crate) fn user_aad(user_id: &str) -> Vec<u8> {
    format!("adehone:v1:contact:user:{user_id}").into_bytes()
}

/// Associated data for the contact details kept with one signup submission.
pub(crate) fn application_aad(history_id: &str) -> Vec<u8> {
    format!("adehone:v1:contact:signup-application:{history_id}").into_bytes()
}

/// Decrypted contact details. Either may be absent on an account made by `bootstrap-admin` that an
/// administrator gave only one of them.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Contact {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
}

impl Drop for Contact {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        if let Some(v) = self.email.as_mut() {
            v.zeroize();
        }
        if let Some(v) = self.phone.as_mut() {
            v.zeroize();
        }
    }
}

impl Contact {
    /// The values hidden for display: `j***@corp.example.com`, `***-****-5678`.
    pub fn masked(&self) -> (Option<String>, Option<String>) {
        (
            self.email.as_deref().map(mask_email),
            self.phone.as_deref().map(mask_phone),
        )
    }
}

/// Encrypts `contact` for the row identified by `aad`.
pub(crate) fn seal(state: &AppState, aad: &[u8], contact: &Contact) -> Result<String, ApiError> {
    let plaintext = Zeroizing::new(
        serde_json::to_vec(contact).map_err(|_| ApiError::internal("encode contact"))?,
    );
    seal_bytes(state, aad, &plaintext)
}

/// Decrypts a value written by [`seal`] for the same row. `None` stays `None`.
pub(crate) fn open(
    state: &AppState,
    aad: &[u8],
    sealed: Option<&str>,
) -> Result<Option<Contact>, ApiError> {
    let Some(sealed) = sealed else {
        return Ok(None);
    };
    let plaintext = open_bytes(state, aad, sealed)?;
    serde_json::from_slice(&plaintext)
        .map(Some)
        .map_err(|_| ApiError::internal("decode contact"))
}

/// The masked values of a sealed column, for detail screens.
pub(crate) fn open_masked(
    state: &AppState,
    aad: &[u8],
    sealed: Option<&str>,
) -> Result<(Option<String>, Option<String>), ApiError> {
    Ok(open(state, aad, sealed)?
        .map(|c| c.masked())
        .unwrap_or_default())
}

/// The keyed hash that stands for "this account has this email address": what a code is tied to
/// and what the verified mark stores (ADR-0054 decision 2). The address is lower-cased first, so a
/// change of letter case alone does not drop a mark. Nothing here is searchable across accounts:
/// the account is part of the message.
pub(crate) fn email_mac(state: &AppState, user_id: &str, email: &str) -> Result<String, ApiError> {
    hmac_sha256_hex(
        state.hmac_secret.as_ref(),
        &format!(
            "synapse-lab:v1:email-verified:{user_id}:{}",
            email.trim().to_lowercase()
        ),
    )
    .map_err(|_| ApiError::internal("hmac email"))
}

/// Whether `stored_mark` (the account's `email_verified_mac`) proves the address on file now.
/// False without a mark, without an address, or when the address is not the one that was proven.
pub(crate) fn email_is_verified(
    state: &AppState,
    user_id: &str,
    contact: &Contact,
    stored_mark: Option<&str>,
) -> bool {
    let (Some(email), Some(mark)) = (contact.email.as_deref(), stored_mark) else {
        return false;
    };
    verify_hmac_sha256_hex(
        state.hmac_secret.as_ref(),
        &format!(
            "synapse-lab:v1:email-verified:{user_id}:{}",
            email.trim().to_lowercase()
        ),
        mark,
    )
}
