//! Cryptographic primitives for `adehone-admin`.
//!
//! Covers `docs/content-sharing.md` §4 & `docs/user-approval.md` §7, §11:
//! - AES-256-GCM content encryption with target-bound AAD
//! - Master key (KEK) key wrapping with `kid` rotation support
//! - RFC 9180 HPKE Base mode (`DHKEM(X25519, HKDF-SHA256)` / `HKDF-SHA256` / `AES-256-GCM`)
//! - Ed25519 offline lease signing & verification
//! - Argon2id password hashing + constant-time timing mitigation
//! - SHA-256 token hashing and HMAC-SHA256 login ID reservation

use std::collections::HashMap;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use hpke::aead::AesGcm256 as HpkeAesGcm256;
use hpke::kdf::HkdfSha256 as HpkeHkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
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
    #[error("invalid lease signature or encoding")]
    InvalidLease,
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

/// Device-bound HPKE sealed content key (`DHKEM(X25519, HKDF-SHA256) / HKDF-SHA256 / AES-256-GCM`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HpkeSealedKey {
    pub encapped_key_b64: String,
    pub ciphertext_b64: String,
}

/// Generates an X25519 HPKE key pair `(private_key_bytes, public_key_bytes)` for testing / clients.
pub fn generate_device_hpke_keypair() -> (Zeroizing<Vec<u8>>, Vec<u8>) {
    let mut rng = OsRng;
    let (sk, pk) = X25519HkdfSha256::gen_keypair(&mut rng);
    (
        Zeroizing::new(sk.to_bytes().to_vec()),
        pk.to_bytes().to_vec(),
    )
}

/// Builds canonical HPKE info/AAD context binding server, device, target, and version.
pub fn hpke_context(server_id: &str, device_id: &str, target_id: &str, version: &str) -> Vec<u8> {
    format!("adehone:v1:hpke:{server_id}:{device_id}:{target_id}:{version}").into_bytes()
}

/// Seals a content key to a device's X25519 public key using RFC 9180 HPKE Base mode.
pub fn seal_key_for_device(
    device_public_key: &[u8],
    context: &[u8],
    content_key: &ContentKey,
) -> Result<HpkeSealedKey, CryptoError> {
    let pk = <X25519HkdfSha256 as Kem>::PublicKey::from_bytes(device_public_key)
        .map_err(|_| CryptoError::InvalidKeyMaterial("invalid X25519 public key".into()))?;
    let mut rng = OsRng;
    let (encapped, mut sender_ctx) = hpke::setup_sender::<
        HpkeAesGcm256,
        HpkeHkdfSha256,
        X25519HkdfSha256,
        _,
    >(&OpModeS::Base, &pk, context, &mut rng)
    .map_err(|_| CryptoError::EncryptionFailed)?;

    let ct = sender_ctx
        .seal(content_key.as_ref(), context)
        .map_err(|_| CryptoError::EncryptionFailed)?;

    Ok(HpkeSealedKey {
        encapped_key_b64: B64.encode(encapped.to_bytes()),
        ciphertext_b64: B64.encode(ct),
    })
}

/// Opens a device-bound HPKE sealed key using the device's X25519 private key.
pub fn open_key_for_device(
    device_private_key: &[u8],
    context: &[u8],
    sealed: &HpkeSealedKey,
) -> Result<ContentKey, CryptoError> {
    let sk = <X25519HkdfSha256 as Kem>::PrivateKey::from_bytes(device_private_key)
        .map_err(|_| CryptoError::InvalidKeyMaterial("invalid X25519 private key".into()))?;
    let encapped_bytes = B64
        .decode(&sealed.encapped_key_b64)
        .map_err(|_| CryptoError::DecryptionFailed)?;
    let encapped = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(&encapped_bytes)
        .map_err(|_| CryptoError::DecryptionFailed)?;
    let ct = B64
        .decode(&sealed.ciphertext_b64)
        .map_err(|_| CryptoError::DecryptionFailed)?;

    let mut receiver_ctx = hpke::setup_receiver::<HpkeAesGcm256, HpkeHkdfSha256, X25519HkdfSha256>(
        &OpModeR::Base,
        &sk,
        &encapped,
        context,
    )
    .map_err(|_| CryptoError::DecryptionFailed)?;

    let pt = receiver_ctx
        .open(&ct, context)
        .map_err(|_| CryptoError::DecryptionFailed)?;
    let pt = Zeroizing::new(pt);
    let arr: [u8; 32] = pt
        .as_slice()
        .try_into()
        .map_err(|_| CryptoError::DecryptionFailed)?;
    Ok(Zeroizing::new(arr))
}

/// Ed25519-signed offline lease document (`docs/user-approval.md` §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeasePayload {
    pub v: u32,
    pub kid: String,
    pub user_id: String,
    pub device_id: String,
    pub server_id: String,
    pub issued_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedLease {
    pub payload_b64: String,
    pub signature_b64: String,
}

pub fn generate_lease_signing_key() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

pub fn sign_lease(
    signing_key: &SigningKey,
    payload: &LeasePayload,
) -> Result<SignedLease, CryptoError> {
    let raw = serde_json::to_vec(payload).map_err(|_| CryptoError::InvalidLease)?;
    let sig = signing_key.sign(&raw);
    Ok(SignedLease {
        payload_b64: B64.encode(&raw),
        signature_b64: B64.encode(sig.to_bytes()),
    })
}

pub fn verify_lease(
    verifying_key: &VerifyingKey,
    lease: &SignedLease,
) -> Result<LeasePayload, CryptoError> {
    let raw = B64
        .decode(&lease.payload_b64)
        .map_err(|_| CryptoError::InvalidLease)?;
    let sig_bytes = B64
        .decode(&lease.signature_b64)
        .map_err(|_| CryptoError::InvalidLease)?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| CryptoError::InvalidLease)?;
    let sig = Signature::from_bytes(&sig_arr);
    verifying_key
        .verify(&raw, &sig)
        .map_err(|_| CryptoError::InvalidLease)?;
    serde_json::from_slice(&raw).map_err(|_| CryptoError::InvalidLease)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_encryption_aad_binding_and_hpke_roundtrip() {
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

        // HPKE device key delivery
        let (dev_sk, dev_pk) = generate_device_hpke_keypair();
        let (other_sk, _) = generate_device_hpke_keypair();
        let ctx = hpke_context("srv_1", "dev_1", "pkg_1", "ver_1");
        let sealed = seal_key_for_device(&dev_pk, &ctx, &unwrapped).unwrap();

        let opened = open_key_for_device(&dev_sk, &ctx, &sealed).unwrap();
        assert_eq!(opened.as_ref(), content_key.as_ref());

        // Wrong device key or wrong context fails
        assert!(open_key_for_device(&other_sk, &ctx, &sealed).is_err());
        let wrong_ctx = hpke_context("srv_1", "dev_2", "pkg_1", "ver_1");
        assert!(open_key_for_device(&dev_sk, &wrong_ctx, &sealed).is_err());
    }

    #[test]
    fn ed25519_lease_sign_and_verify() {
        let sk = generate_lease_signing_key();
        let vk = sk.verifying_key();
        let payload = LeasePayload {
            v: 1,
            kid: "lk-1".into(),
            user_id: "usr_1".into(),
            device_id: "dev_1".into(),
            server_id: "srv_1".into(),
            issued_at: 1_796_000_000,
            expires_at: 1_796_086_400,
        };
        let signed = sign_lease(&sk, &payload).unwrap();
        assert_eq!(verify_lease(&vk, &signed).unwrap(), payload);

        let other_vk = generate_lease_signing_key().verifying_key();
        assert!(verify_lease(&other_vk, &signed).is_err());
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
}
