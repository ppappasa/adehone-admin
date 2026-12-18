//! Cryptographic primitives for `synapse-lab-console`.
//!
//! Covers `docs/content-sharing.md` §4 & `docs/user-approval.md` §11:
//! - AES-256-GCM content encryption with target-bound AAD
//! - Master key (KEK) key wrapping with `kid` rotation support
//! - Argon2id password hashing + constant-time timing mitigation
//! - SHA-256 token hashing and HMAC-SHA256 login ID reservation

use std::collections::HashMap;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use zeroize::Zeroizing;

pub type ContentKey = Zeroizing<[u8; 32]>;
pub type MasterKeyBytes = Zeroizing<[u8; 32]>;

const NONCE_LEN: usize = 12;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("encryption failed")]
    EncryptionFailed,
    #[error("decryption or authentication failed")]
    DecryptionFailed,
    #[error("unknown master key id '{0}'")]
    UnknownKeyId(String),
    #[error("invalid key material: {0}")]
    InvalidKeyMaterial(String),
    #[error("password hashing failed: {0}")]
    PasswordHashFailed(String),
}

/// Generates a fresh 256-bit content key using OS CSPRNG.
pub fn generate_content_key() -> ContentKey {
    let mut key = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut *key);
    key
}

/// Builds canonical AAD for skill version content encryption.
///
/// The `adehone:v1:` prefix of this and every other label predates the product name and must not
/// change: ciphertext already written opens only under the same bytes (ADR-0046).
pub fn skill_aad(skill_id: &str, version_id: &str) -> Vec<u8> {
    format!("adehone:v1:skill:{skill_id}:{version_id}").into_bytes()
}

/// Builds canonical AAD for artifact revision content encryption.
pub fn artifact_aad(artifact_id: &str, revision: i64) -> Vec<u8> {
    format!("adehone:v1:artifact:{artifact_id}:{revision}").into_bytes()
}

/// Encrypts content bytes with AES-256-GCM: output format is `nonce (12B) || ciphertext+tag`.
pub fn encrypt_content(
    key: &ContentKey,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new_from_slice(key.as_ref())
        .map_err(|_| CryptoError::InvalidKeyMaterial("AES-256 key length".into()))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ct = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Decrypts content encrypted by [`encrypt_content`], returning zeroizing plaintext bytes.
pub fn decrypt_content(
    key: &ContentKey,
    aad: &[u8],
    blob: &[u8],
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if blob.len() <= NONCE_LEN {
        return Err(CryptoError::DecryptionFailed);
    }
    let (nonce_bytes, ct) = blob.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key.as_ref())
        .map_err(|_| CryptoError::InvalidKeyMaterial("AES-256 key length".into()))?;
    let pt = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), Payload { msg: ct, aad })
        .map_err(|_| CryptoError::DecryptionFailed)?;
    Ok(Zeroizing::new(pt))
}

/// Wrapped content key persisted in server DB (`kid` supports master key rotation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrappedKey {
    pub kid: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

/// In-memory master key ring supporting active key wrapping and historical key unwrapping.
pub struct MasterKeyRing {
    active_kid: String,
    keys: HashMap<String, MasterKeyBytes>,
}

impl MasterKeyRing {
    pub fn new(active_kid: impl Into<String>, active_key: MasterKeyBytes) -> Self {
        let kid = active_kid.into();
        let mut keys = HashMap::new();
        keys.insert(kid.clone(), active_key);
        Self {
            active_kid: kid,
            keys,
        }
    }

    pub fn add_historical_key(&mut self, kid: impl Into<String>, key: MasterKeyBytes) {
        self.keys.insert(kid.into(), key);
    }

    pub fn active_kid(&self) -> &str {
        &self.active_kid
    }

    /// Returns a ring holding only `kid`, used to write that key's check value.
    pub fn only(&self, kid: &str) -> Result<Self, CryptoError> {
        let key = self
            .keys
            .get(kid)
            .ok_or_else(|| CryptoError::UnknownKeyId(kid.to_owned()))?;
        Ok(Self::new(kid, key.clone()))
    }

    pub fn wrap_content_key(
        &self,
        content_key: &ContentKey,
        aad: &[u8],
    ) -> Result<WrappedKey, CryptoError> {
        let kek = self
            .keys
            .get(&self.active_kid)
            .ok_or_else(|| CryptoError::UnknownKeyId(self.active_kid.clone()))?;
        let cipher = Aes256Gcm::new_from_slice(kek.as_ref())
            .map_err(|_| CryptoError::InvalidKeyMaterial("KEK length".into()))?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: content_key.as_ref(),
                    aad,
                },
            )
            .map_err(|_| CryptoError::EncryptionFailed)?;

        Ok(WrappedKey {
            kid: self.active_kid.clone(),
            nonce_b64: B64.encode(nonce_bytes),
            ciphertext_b64: B64.encode(ct),
        })
    }

    pub fn unwrap_content_key(
        &self,
        wrapped: &WrappedKey,
        aad: &[u8],
    ) -> Result<ContentKey, CryptoError> {
        let kek = self
            .keys
            .get(&wrapped.kid)
            .ok_or_else(|| CryptoError::UnknownKeyId(wrapped.kid.clone()))?;
        let nonce_bytes = B64
            .decode(&wrapped.nonce_b64)
            .map_err(|_| CryptoError::DecryptionFailed)?;
        if nonce_bytes.len() != NONCE_LEN {
            return Err(CryptoError::DecryptionFailed);
        }
        let ct = B64
            .decode(&wrapped.ciphertext_b64)
            .map_err(|_| CryptoError::DecryptionFailed)?;

        let cipher = Aes256Gcm::new_from_slice(kek.as_ref())
            .map_err(|_| CryptoError::InvalidKeyMaterial("KEK length".into()))?;
        let pt = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), Payload { msg: &ct, aad })
            .map_err(|_| CryptoError::DecryptionFailed)?;
        let pt = Zeroizing::new(pt);
        let arr: [u8; 32] = pt
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::DecryptionFailed)?;
        Ok(Zeroizing::new(arr))
    }
}

/// Hashes a password with Argon2id and a fresh random salt (PHC string format).
pub fn hash_password(password: &str) -> Result<String, CryptoError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| CryptoError::PasswordHashFailed(e.to_string()))
}

/// Verifies a password against an Argon2id PHC hash string.
pub fn verify_password(password: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Generates a cryptographically secure URL-safe opaque token (256 bits of entropy).
pub fn generate_opaque_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    B64URL.encode(bytes)
}

/// Generates a prefixed identifier matching `^[A-Za-z0-9_-]{1,128}$`.
pub fn generate_prefixed_id(prefix: &str) -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    format!("{prefix}_{}", B64URL.encode(bytes))
}

/// Generates a random temporary password (16 chars, URL-safe alphanumeric + symbols) for admin reset.
pub fn generate_temporary_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*";
    let mut rng = OsRng;
    let mut out = String::with_capacity(16);
    for _ in 0..16 {
        let mut b = [0u8; 1];
        rng.fill_bytes(&mut b);
        out.push(ALPHABET[(b[0] as usize) % ALPHABET.len()] as char);
    }
    out
}

/// SHA-256 hex digest for storing opaque session/CSRF token hashes.
pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

/// HMAC-SHA256 hex digest for `reserved_login_ids`.
pub fn hmac_login_id(secret: &[u8], normalized_login_id: &str) -> Result<String, CryptoError> {
    type HmacSha256 = Hmac<Sha256>;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret)
        .map_err(|_| CryptoError::InvalidKeyMaterial("HMAC secret".into()))?;
    mac.update(normalized_login_id.as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

/// HMAC-SHA256 hex digest of `message` under `secret`, for short-lived values that must not be
/// stored in the clear (the second-factor number, ADR-0049). Callers put a domain prefix in
/// `message` so one secret can serve unrelated uses.
pub fn hmac_sha256_hex(secret: &[u8], message: &str) -> Result<String, CryptoError> {
    type HmacSha256 = Hmac<Sha256>;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret)
        .map_err(|_| CryptoError::InvalidKeyMaterial("HMAC secret".into()))?;
    mac.update(message.as_bytes());
    Ok(hex::encode(mac.finalize().into_bytes()))
}

/// Checks `expected_hex` against the HMAC of `message` in constant time.
pub fn verify_hmac_sha256_hex(secret: &[u8], message: &str, expected_hex: &str) -> bool {
    type HmacSha256 = Hmac<Sha256>;
    let Ok(expected) = hex::decode(expected_hex) else {
        return false;
    };
    let Ok(mut mac) = <HmacSha256 as Mac>::new_from_slice(secret) else {
        return false;
    };
    mac.update(message.as_bytes());
    mac.verify_slice(&expected).is_ok()
}

/// Random four-digit decimal number (`0000`–`9999`) from the system random source, without
/// modulo bias (ADR-0049 decision 2).
pub fn generate_four_digit_code() -> Zeroizing<String> {
    let mut rng = OsRng;
    loop {
        let mut b = [0u8; 2];
        rng.fill_bytes(&mut b);
        let n = u16::from_le_bytes(b);
        // 65_536 = 6 * 10_000 + 5_536: values at or above 60_000 would favour small numbers.
        if n < 60_000 {
            return Zeroizing::new(format!("{:04}", n % 10_000));
        }
    }
}

/// Random six-digit decimal number (`000000`–`999999`) from the system random source, without
/// modulo bias, for the one-time code mailed to a registered address (ADR-0054 decision 3).
pub fn generate_six_digit_code() -> Zeroizing<String> {
    let mut rng = OsRng;
    loop {
        let mut b = [0u8; 4];
        rng.fill_bytes(&mut b);
        let n = u32::from_le_bytes(b);
        // 2^32 = 4294 * 1_000_000 + 967_296: values at or above 4_294_000_000 would favour small
        // numbers.
        if n < 4_294_000_000 {
            return Zeroizing::new(format!("{:06}", n % 1_000_000));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_encryption_aad_binding_and_key_wrapping() {
        let content_key = generate_content_key();
        let aad = skill_aad("pkg_1", "ver_1");
        let plaintext = b"secret skill bundle bytes";

        let blob = encrypt_content(&content_key, &aad, plaintext).unwrap();
        assert_ne!(&blob[NONCE_LEN..], plaintext);

        // Correct AAD decrypts
        let recovered = decrypt_content(&content_key, &aad, &blob).unwrap();
        assert_eq!(recovered.as_slice(), plaintext);

        // Swapped AAD must fail (prevents blob substitution)
        let wrong_aad = skill_aad("pkg_1", "ver_2");
        assert!(decrypt_content(&content_key, &wrong_aad, &blob).is_err());

        // Tampered ciphertext must fail
        let mut tampered = blob.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt_content(&content_key, &aad, &tampered).is_err());

        // Master key wrapping + rotation
        let old_kek = generate_content_key();
        let new_kek = generate_content_key();
        let old_ring = MasterKeyRing::new("mk-1", old_kek.clone());
        let wrapped = old_ring.wrap_content_key(&content_key, &aad).unwrap();
        assert_eq!(wrapped.kid, "mk-1");

        let mut rotated_ring = MasterKeyRing::new("mk-2", new_kek);
        rotated_ring.add_historical_key("mk-1", old_kek);
        let unwrapped = rotated_ring.unwrap_content_key(&wrapped, &aad).unwrap();
        assert_eq!(unwrapped.as_ref(), content_key.as_ref());
        assert!(rotated_ring
            .unwrap_content_key(&wrapped, &wrong_aad)
            .is_err());
    }

    #[test]
    fn argon2id_and_hmac_work() {
        let hash = hash_password("CorrectHorseBatteryStaple!99").unwrap();
        assert!(verify_password("CorrectHorseBatteryStaple!99", &hash));
        assert!(!verify_password("wrong-password", &hash));

        let m1 = hmac_login_id(b"server-hmac-secret", "alice.kim").unwrap();
        let m2 = hmac_login_id(b"server-hmac-secret", "alice.kim").unwrap();
        let m3 = hmac_login_id(b"server-hmac-secret", "bob.lee").unwrap();
        assert_eq!(m1, m2);
        assert_ne!(m1, m3);
    }

    /// TEST-CRYPTO-002: a rename must not reach labels that stored ciphertext is bound to.
    #[test]
    fn stored_content_labels_keep_their_bytes() {
        assert_eq!(skill_aad("pkg_1", "ver_1"), b"adehone:v1:skill:pkg_1:ver_1");
        assert_eq!(artifact_aad("art_1", 2), b"adehone:v1:artifact:art_1:2");
    }

    #[test]
    fn hmac_helpers_round_trip_and_reject_other_input() {
        let secret = [7u8; 32];
        let digest = hmac_sha256_hex(&secret, "domain:id:1234").unwrap();
        assert!(verify_hmac_sha256_hex(&secret, "domain:id:1234", &digest));
        assert!(!verify_hmac_sha256_hex(&secret, "domain:id:1235", &digest));
        assert!(!verify_hmac_sha256_hex(
            &[8u8; 32],
            "domain:id:1234",
            &digest
        ));
        assert!(!verify_hmac_sha256_hex(
            &secret,
            "domain:id:1234",
            "not-hex"
        ));
    }

    #[test]
    fn four_digit_code_is_always_four_digits() {
        for _ in 0..500 {
            let code = generate_four_digit_code();
            assert_eq!(code.len(), 4);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
        }
    }

    #[test]
    fn six_digit_code_is_always_six_digits() {
        for _ in 0..500 {
            let code = generate_six_digit_code();
            assert_eq!(code.len(), 6);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
