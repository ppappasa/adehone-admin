//! Email and phone number of an account or a signup submission, encrypted at rest (ADR-0026).
//!
//! Both values are sealed together into one column: a fresh AES-256-GCM key per value, wrapped by
//! the master key like skill content keys, with the row's identity as associated data so a sealed
//! value copied to another row does not open. Plaintext lives only in memory, in zeroizing
//! buffers, while a response is built.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use synapse_lab_crypto::{decrypt_content, encrypt_content, generate_content_key, WrappedKey};
use synapse_lab_domain::{mask_email, mask_phone};
use zeroize::Zeroizing;

use crate::error::ApiError;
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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedContact {
    wrapped_key: WrappedKey,
    ciphertext_b64: String,
}

/// Encrypts `contact` for the row identified by `aad`.
pub(crate) fn seal(state: &AppState, aad: &[u8], contact: &Contact) -> Result<String, ApiError> {
    let key = generate_content_key();
    let wrapped_key = state
        .master_keys
        .wrap_content_key(&key, aad)
        .map_err(|_| ApiError::internal("wrap contact key"))?;
    let plaintext = Zeroizing::new(
        serde_json::to_vec(contact).map_err(|_| ApiError::internal("encode contact"))?,
    );
    let ciphertext = encrypt_content(&key, aad, &plaintext)
        .map_err(|_| ApiError::internal("encrypt contact"))?;
    serde_json::to_string(&SealedContact {
        wrapped_key,
        ciphertext_b64: B64.encode(ciphertext),
    })
    .map_err(|_| ApiError::internal("serialize sealed contact"))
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
    let blob: SealedContact =
        serde_json::from_str(sealed).map_err(|_| ApiError::internal("parse sealed contact"))?;
    let key = state
        .master_keys
        .unwrap_content_key(&blob.wrapped_key, aad)
        .map_err(|_| ApiError::internal("unwrap contact key"))?;
    let ciphertext = B64
        .decode(&blob.ciphertext_b64)
        .map_err(|_| ApiError::internal("decode sealed contact"))?;
    let plaintext = decrypt_content(&key, aad, &ciphertext)
        .map_err(|_| ApiError::internal("decrypt contact"))?;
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
