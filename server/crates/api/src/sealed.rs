//! A secret value sealed for one row: a fresh AES-256-GCM key per value, wrapped by the master key
//! like skill content keys, with the row's identity as associated data so a sealed value copied to
//! another row does not open (ADR-0026, ADR-0051). Plaintext lives only in zeroizing buffers.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use synapse_lab_crypto::{decrypt_content, encrypt_content, generate_content_key, WrappedKey};
use zeroize::Zeroizing;

use crate::error::ApiError;
use crate::state::AppState;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedBlob {
    wrapped_key: WrappedKey,
    ciphertext_b64: String,
}

/// Encrypts `plaintext` for the row identified by `aad`.
pub(crate) fn seal_bytes(
    state: &AppState,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<String, ApiError> {
    let key = generate_content_key();
    let wrapped_key = state
        .master_keys
        .wrap_content_key(&key, aad)
        .map_err(|_| ApiError::internal("wrap sealed key"))?;
    let ciphertext =
        encrypt_content(&key, aad, plaintext).map_err(|_| ApiError::internal("encrypt sealed"))?;
    serde_json::to_string(&SealedBlob {
        wrapped_key,
        ciphertext_b64: B64.encode(ciphertext),
    })
    .map_err(|_| ApiError::internal("serialize sealed value"))
}

/// Decrypts a value written by [`seal_bytes`] for the same row.
pub(crate) fn open_bytes(
    state: &AppState,
    aad: &[u8],
    sealed: &str,
) -> Result<Zeroizing<Vec<u8>>, ApiError> {
    let blob: SealedBlob =
        serde_json::from_str(sealed).map_err(|_| ApiError::internal("parse sealed value"))?;
    let key = state
        .master_keys
        .unwrap_content_key(&blob.wrapped_key, aad)
        .map_err(|_| ApiError::internal("unwrap sealed key"))?;
    let ciphertext = B64
        .decode(&blob.ciphertext_b64)
        .map_err(|_| ApiError::internal("decode sealed value"))?;
    let plaintext = decrypt_content(&key, aad, &ciphertext)
        .map_err(|_| ApiError::internal("decrypt sealed value"))?;
    Ok(Zeroizing::new(plaintext.to_vec()))
}
