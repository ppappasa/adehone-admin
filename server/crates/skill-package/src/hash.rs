use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileClassification {
    Text,
    Binary,
}

impl FileClassification {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Binary => "binary",
        }
    }
}

/// Classifies a file as `text` if it contains no NUL byte and is valid UTF-8; otherwise `binary`.
pub fn classify_bytes(bytes: &[u8]) -> FileClassification {
    if !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok() {
        FileClassification::Text
    } else {
        FileClassification::Binary
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Computes Orca `identitySha256`:
/// - For non-executable text files: strips UTF-8 BOM if present, normalizes CRLF/CR to LF, then hashes.
/// - Otherwise: hashes raw bytes unchanged.
pub fn compute_identity_sha256(
    bytes: &[u8],
    executable: bool,
    classification: FileClassification,
) -> String {
    if executable || classification != FileClassification::Text {
        return sha256_hex(bytes);
    }

    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let mut normalized = Vec::with_capacity(stripped.len());
    let mut i = 0;
    while i < stripped.len() {
        if stripped[i] == b'\r' {
            normalized.push(b'\n');
            if i + 1 < stripped.len() && stripped[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else {
            normalized.push(stripped[i]);
            i += 1;
        }
    }

    sha256_hex(&normalized)
}

#[derive(Serialize)]
struct SkillDigestEntry<'a> {
    path: &'a str,
    executable: bool,
    classification: FileClassification,
    #[serde(rename = "identitySha256")]
    identity_sha256: &'a str,
}

#[derive(Serialize)]
struct BundleDigestEntry<'a> {
    id: &'a str,
    name: &'a str,
    digest: &'a str,
}

/// Computes `sha256(JSON.stringify([{path, executable, classification, identitySha256}]))`.
pub fn compute_skill_digest(files: &[(&str, bool, FileClassification, &str)]) -> String {
    let entries: Vec<SkillDigestEntry<'_>> = files
        .iter()
        .map(
            |&(path, executable, classification, identity_sha256)| SkillDigestEntry {
                path,
                executable,
                classification,
                identity_sha256,
            },
        )
        .collect();
    // SAFETY: SkillDigestEntry contains only infallible primitive JSON types.
    let json = serde_json::to_vec(&entries).unwrap_or_default();
    sha256_hex(&json)
}

/// Computes `sha256(JSON.stringify([{id, name, digest}]))`.
pub fn compute_bundle_digest(skills: &[(&str, &str, &str)]) -> String {
    let entries: Vec<BundleDigestEntry<'_>> = skills
        .iter()
        .map(|&(id, name, digest)| BundleDigestEntry { id, name, digest })
        .collect();
    let json = serde_json::to_vec(&entries).unwrap_or_default();
    sha256_hex(&json)
}
