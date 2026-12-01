use std::cmp::Ordering;
use unicode_normalization::is_nfc;

use crate::error::SkillPackageError;
use crate::limits::{MAX_ID_LEN, MAX_NAME_LEN, MAX_PATH_DEPTH};

const WINDOWS_RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Compare two strings in UTF-16 code unit order (matching JavaScript / Orca sorting).
pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

pub fn validate_id(field: &'static str, value: &str) -> Result<(), SkillPackageError> {
    if value.is_empty()
        || value.len() > MAX_ID_LEN
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(SkillPackageError::InvalidIdentifier {
            field,
            value: value.to_owned(),
        });
    }
    Ok(())
}

/// Validates bundle name: 1..=64 chars `[a-z0-9.-]`, no `..` or `--`,
/// cannot start or end with `.` or `-`, and not a Windows reserved name.
pub fn validate_bundle_name(name: &str) -> Result<(), SkillPackageError> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(SkillPackageError::InvalidBundleName(name.to_owned()));
    }
    let bytes = name.as_bytes();
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'.' || *b == b'-')
    {
        return Err(SkillPackageError::InvalidBundleName(name.to_owned()));
    }
    if matches!(bytes[0], b'.' | b'-') || matches!(bytes[bytes.len() - 1], b'.' | b'-') {
        return Err(SkillPackageError::InvalidBundleName(name.to_owned()));
    }
    if name.contains("..") || name.contains("--") || is_windows_reserved(name) {
        return Err(SkillPackageError::InvalidBundleName(name.to_owned()));
    }
    Ok(())
}

/// Validates skill name: `^[a-z0-9][a-z0-9-]{0,63}$`, excluding Windows reserved names.
pub fn validate_skill_name(name: &str) -> Result<(), SkillPackageError> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(SkillPackageError::InvalidSkillName(name.to_owned()));
    }
    let bytes = name.as_bytes();
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return Err(SkillPackageError::InvalidSkillName(name.to_owned()));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
    {
        return Err(SkillPackageError::InvalidSkillName(name.to_owned()));
    }
    if is_windows_reserved(name) {
        return Err(SkillPackageError::InvalidSkillName(name.to_owned()));
    }
    Ok(())
}

/// Validates a relative skill file path (`docs/architecture.md` §4.5).
pub fn validate_skill_file_path(path: &str) -> Result<(), SkillPackageError> {
    if path.is_empty() {
        return Err(SkillPackageError::InvalidPath {
            path: path.to_owned(),
            reason: "empty path",
        });
    }
    if !is_nfc(path) {
        return Err(SkillPackageError::InvalidPath {
            path: path.to_owned(),
            reason: "path is not UTF-8 NFC normalized",
        });
    }
    if path.starts_with('/') || path.ends_with('/') {
        return Err(SkillPackageError::InvalidPath {
            path: path.to_owned(),
            reason: "leading or trailing slash is forbidden",
        });
    }
    if path.contains('\\') {
        return Err(SkillPackageError::InvalidPath {
            path: path.to_owned(),
            reason: "backslash is forbidden",
        });
    }

    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > MAX_PATH_DEPTH {
        return Err(SkillPackageError::InvalidPath {
            path: path.to_owned(),
            reason: "path depth exceeds limit",
        });
    }

    for seg in segments {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(SkillPackageError::InvalidPath {
                path: path.to_owned(),
                reason: "empty or dot traversal segment is forbidden",
            });
        }
        if is_os_metadata_name(seg) {
            return Err(SkillPackageError::ForbiddenOsMetadata {
                path: path.to_owned(),
            });
        }
        if seg.ends_with(' ') || seg.ends_with('.') {
            return Err(SkillPackageError::InvalidPath {
                path: path.to_owned(),
                reason: "segment cannot end with space or dot",
            });
        }
        for ch in seg.chars() {
            if (ch as u32) < 0x20
                || ch == '\x7f'
                || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*')
            {
                return Err(SkillPackageError::InvalidPath {
                    path: path.to_owned(),
                    reason: "forbidden control or Windows character",
                });
            }
        }
        if is_windows_reserved(seg) {
            return Err(SkillPackageError::InvalidPath {
                path: path.to_owned(),
                reason: "Windows reserved filename",
            });
        }
    }

    Ok(())
}

pub fn is_windows_reserved(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    let lower = stem.to_ascii_lowercase();
    WINDOWS_RESERVED.contains(&lower.as_str())
}

pub fn is_os_metadata_name(segment: &str) -> bool {
    if segment.starts_with("._") {
        return true;
    }
    matches!(
        segment.to_ascii_lowercase().as_str(),
        ".ds_store" | "thumbs.db" | "desktop.ini"
    )
}
