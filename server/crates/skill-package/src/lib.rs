//! In-memory verifier for Orca skill bundle archives (`schemaVersion 1`).
//!
//! Specification: `docs/architecture.md` §4.5.

pub mod error;
pub mod hash;
pub mod limits;
pub mod manifest;
pub mod naming;
pub mod tar_ustar;

use std::cmp::Ordering;
use std::collections::HashSet;

pub use error::SkillPackageError;
pub use hash::{
    classify_bytes, compute_bundle_digest, compute_identity_sha256, compute_skill_digest,
    sha256_hex, FileClassification,
};
pub use manifest::{BundleManifest, ManifestFile, ManifestSkill, PluginJson};

use crate::limits::{
    MANIFEST_JSON_PATH, MAX_DESCRIPTION_CHARS, MAX_METADATA_BYTES, MAX_SINGLE_FILE_BYTES,
    MAX_TOTAL_FILES_BYTES, MAX_TOTAL_FILE_COUNT, PLUGIN_JSON_PATH, SKILLS_PREFIX,
    SUPPORTED_SCHEMA_VERSION,
};
use crate::manifest::parse_skill_md_frontmatter_name;
use crate::naming::{
    cmp_utf16, validate_bundle_name, validate_id, validate_skill_file_path, validate_skill_name,
};
use crate::tar_ustar::parse_gzip_ustar;

/// Server-issued reservation values checked during upload `finalize`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedReservation<'a> {
    pub package_id: &'a str,
    pub version_id: &'a str,
    pub bundle_name: &'a str,
}

/// Verified skill bundle result returned by [`verify_bundle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedBundle {
    pub manifest: BundleManifest,
    pub archive_sha256: String,
    pub compressed_bytes: usize,
    pub total_file_bytes: usize,
    pub total_file_count: usize,
}

/// Verifies a `.tar.gz` Orca v1 skill bundle completely in memory.
pub fn verify_bundle(
    compressed_archive: &[u8],
    reservation: Option<ExpectedReservation<'_>>,
) -> Result<VerifiedBundle, SkillPackageError> {
    let entries = parse_gzip_ustar(compressed_archive)?;

    // ① First entry: plugin.json
    let plugin_entry = entries
        .first()
        .ok_or_else(|| SkillPackageError::MissingArchiveEntry {
            path: PLUGIN_JSON_PATH.into(),
        })?;
    if plugin_entry.path != PLUGIN_JSON_PATH {
        return Err(SkillPackageError::EntryOrderMismatch {
            index: 0,
            expected: PLUGIN_JSON_PATH.into(),
            actual: plugin_entry.path.clone(),
        });
    }
    if plugin_entry.data.len() > MAX_METADATA_BYTES {
        return Err(SkillPackageError::MetadataTooLarge {
            path: PLUGIN_JSON_PATH.into(),
            max_bytes: MAX_METADATA_BYTES,
        });
    }
    let plugin: PluginJson = serde_json::from_slice(&plugin_entry.data)
        .map_err(|e| SkillPackageError::InvalidPluginJson(e.to_string()))?;

    // ② Second entry: dev.orca.skill-sharing/manifest.json
    let manifest_entry = entries
        .get(1)
        .ok_or_else(|| SkillPackageError::MissingArchiveEntry {
            path: MANIFEST_JSON_PATH.into(),
        })?;
    if manifest_entry.path != MANIFEST_JSON_PATH {
        return Err(SkillPackageError::EntryOrderMismatch {
            index: 1,
            expected: MANIFEST_JSON_PATH.into(),
            actual: manifest_entry.path.clone(),
        });
    }
    if manifest_entry.data.len() > MAX_METADATA_BYTES {
        return Err(SkillPackageError::MetadataTooLarge {
            path: MANIFEST_JSON_PATH.into(),
            max_bytes: MAX_METADATA_BYTES,
        });
    }
    let manifest: BundleManifest = serde_json::from_slice(&manifest_entry.data)
        .map_err(|e| SkillPackageError::InvalidManifestJson(e.to_string()))?;

    // Schema & top-level validations
    if manifest.schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(SkillPackageError::UnsupportedSchemaVersion(
            manifest.schema_version,
        ));
    }
    validate_id("packageId", &manifest.package_id)?;
    validate_id("versionId", &manifest.version_id)?;
    validate_bundle_name(&manifest.bundle_name)?;
    if manifest.description.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(SkillPackageError::DescriptionTooLong {
            field: "manifest.description".into(),
            max_chars: MAX_DESCRIPTION_CHARS,
        });
    }

    if plugin.name != manifest.bundle_name {
        return Err(SkillPackageError::PluginManifestMismatch(format!(
            "plugin.name '{}' != manifest.bundleName '{}'",
            plugin.name, manifest.bundle_name
        )));
    }
    if plugin.version != manifest.version_id {
        return Err(SkillPackageError::PluginManifestMismatch(format!(
            "plugin.version '{}' != manifest.versionId '{}'",
            plugin.version, manifest.version_id
        )));
    }

    if let Some(expected) = reservation {
        if manifest.package_id != expected.package_id {
            return Err(SkillPackageError::ReservationMismatch {
                field: "packageId",
                expected: expected.package_id.to_owned(),
                actual: manifest.package_id.clone(),
            });
        }
        if manifest.version_id != expected.version_id {
            return Err(SkillPackageError::ReservationMismatch {
                field: "versionId",
                expected: expected.version_id.to_owned(),
                actual: manifest.version_id.clone(),
            });
        }
        if manifest.bundle_name != expected.bundle_name {
            return Err(SkillPackageError::ReservationMismatch {
                field: "bundleName",
                expected: expected.bundle_name.to_owned(),
                actual: manifest.bundle_name.clone(),
            });
        }
    }

    if manifest.skills.is_empty() {
        return Err(SkillPackageError::EmptySkills);
    }

    let mut seen_skill_ids = HashSet::new();
    let mut seen_skill_names = HashSet::new();
    let mut prev_skill_name: Option<&str> = None;

    let mut entry_cursor = 2usize;
    let mut total_file_count = 0usize;
    let mut total_file_bytes = 0usize;
    let mut computed_skill_digests: Vec<(&str, &str, String)> =
        Vec::with_capacity(manifest.skills.len());

    // ③ Remaining entries must follow manifest skill and file ordering exactly
    for skill in &manifest.skills {
        validate_id("skill.id", &skill.id)?;
        validate_skill_name(&skill.name)?;
        if skill.description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(SkillPackageError::DescriptionTooLong {
                field: format!("skill '{}'.description", skill.name),
                max_chars: MAX_DESCRIPTION_CHARS,
            });
        }

        if !seen_skill_ids.insert(skill.id.as_str()) {
            return Err(SkillPackageError::DuplicateSkill {
                field: "id",
                value: skill.id.clone(),
            });
        }
        if !seen_skill_names.insert(skill.name.as_str()) {
            return Err(SkillPackageError::DuplicateSkill {
                field: "name",
                value: skill.name.clone(),
            });
        }
        if let Some(prev) = prev_skill_name {
            if cmp_utf16(prev, &skill.name) != Ordering::Less {
                return Err(SkillPackageError::SkillsNotSorted {
                    name: skill.name.clone(),
                });
            }
        }
        prev_skill_name = Some(&skill.name);

        let mut prev_file_path: Option<&str> = None;
        let mut seen_paths_lower = HashSet::new();
        let mut saw_skill_md = false;
        let mut file_digest_inputs: Vec<(&str, bool, FileClassification, String)> =
            Vec::with_capacity(skill.files.len());

        for file in &skill.files {
            validate_skill_file_path(&file.path)?;

            if let Some(prev) = prev_file_path {
                if cmp_utf16(prev, &file.path) != Ordering::Less {
                    return Err(SkillPackageError::FilesNotSorted {
                        skill: skill.name.clone(),
                        path: file.path.clone(),
                    });
                }
            }
            prev_file_path = Some(&file.path);

            let lowered = file.path.to_lowercase();
            if !seen_paths_lower.insert(lowered) {
                return Err(SkillPackageError::CaseInsensitiveDuplicatePath {
                    skill: skill.name.clone(),
                    path: file.path.clone(),
                });
            }

            total_file_count += 1;
            if total_file_count > MAX_TOTAL_FILE_COUNT {
                return Err(SkillPackageError::TooManyFiles {
                    max_files: MAX_TOTAL_FILE_COUNT,
                });
            }

            let expected_archive_path = format!("{SKILLS_PREFIX}{}/{}", skill.name, file.path);
            let tar_entry = entries.get(entry_cursor).ok_or_else(|| {
                SkillPackageError::MissingArchiveEntry {
                    path: expected_archive_path.clone(),
                }
            })?;
            if tar_entry.path != expected_archive_path {
                return Err(SkillPackageError::EntryOrderMismatch {
                    index: entry_cursor,
                    expected: expected_archive_path,
                    actual: tar_entry.path.clone(),
                });
            }
            entry_cursor += 1;

            let actual_len = tar_entry.data.len();
            if actual_len > MAX_SINGLE_FILE_BYTES {
                return Err(SkillPackageError::FileTooLarge {
                    path: file.path.clone(),
                    max_bytes: MAX_SINGLE_FILE_BYTES,
                });
            }
            if actual_len as u64 != file.size {
                return Err(SkillPackageError::FileSizeMismatch {
                    path: file.path.clone(),
                    expected: file.size,
                    actual: actual_len as u64,
                });
            }
            if tar_entry.executable != file.executable {
                return Err(SkillPackageError::ExecutableMismatch {
                    path: file.path.clone(),
                    expected: file.executable,
                    actual: tar_entry.executable,
                });
            }

            total_file_bytes = total_file_bytes.checked_add(actual_len).ok_or(
                SkillPackageError::TotalSizeTooLarge {
                    max_bytes: MAX_TOTAL_FILES_BYTES,
                },
            )?;
            if total_file_bytes > MAX_TOTAL_FILES_BYTES {
                return Err(SkillPackageError::TotalSizeTooLarge {
                    max_bytes: MAX_TOTAL_FILES_BYTES,
                });
            }

            let computed_class = classify_bytes(&tar_entry.data);
            if computed_class != file.classification {
                return Err(SkillPackageError::ClassificationMismatch {
                    path: file.path.clone(),
                    expected: file.classification.as_str().into(),
                    actual: computed_class.as_str().into(),
                });
            }

            let computed_sha256 = sha256_hex(&tar_entry.data);
            if computed_sha256 != file.sha256 {
                return Err(SkillPackageError::DigestMismatch {
                    target: format!("{}/{} sha256", skill.name, file.path),
                    expected: file.sha256.clone(),
                    actual: computed_sha256,
                });
            }

            let computed_identity =
                compute_identity_sha256(&tar_entry.data, file.executable, computed_class);
            if computed_identity != file.identity_sha256 {
                return Err(SkillPackageError::DigestMismatch {
                    target: format!("{}/{} identitySha256", skill.name, file.path),
                    expected: file.identity_sha256.clone(),
                    actual: computed_identity,
                });
            }

            if file.path == "SKILL.md" {
                saw_skill_md = true;
                let text = std::str::from_utf8(&tar_entry.data).map_err(|_| {
                    SkillPackageError::InvalidSkillMdFrontmatter {
                        skill: skill.name.clone(),
                        detail: "SKILL.md is not valid UTF-8".into(),
                    }
                })?;
                let fm_name = parse_skill_md_frontmatter_name(&skill.name, text)?;
                if fm_name != skill.name {
                    return Err(SkillPackageError::InvalidSkillMdFrontmatter {
                        skill: skill.name.clone(),
                        detail: format!(
                            "frontmatter name '{fm_name}' != skill name '{}'",
                            skill.name
                        ),
                    });
                }
            }

            file_digest_inputs.push((
                file.path.as_str(),
                file.executable,
                computed_class,
                computed_identity,
            ));
        }

        if !saw_skill_md {
            return Err(SkillPackageError::MissingSkillMd {
                skill: skill.name.clone(),
            });
        }

        let digest_refs: Vec<(&str, bool, FileClassification, &str)> = file_digest_inputs
            .iter()
            .map(|(p, e, c, id)| (*p, *e, *c, id.as_str()))
            .collect();
        let computed_skill_digest = compute_skill_digest(&digest_refs);
        if computed_skill_digest != skill.digest {
            return Err(SkillPackageError::DigestMismatch {
                target: format!("skill '{}' digest", skill.name),
                expected: skill.digest.clone(),
                actual: computed_skill_digest,
            });
        }

        computed_skill_digests.push((
            skill.id.as_str(),
            skill.name.as_str(),
            computed_skill_digest,
        ));
    }

    if let Some(extra) = entries.get(entry_cursor) {
        return Err(SkillPackageError::UnexpectedExtraEntry {
            path: extra.path.clone(),
        });
    }

    let bundle_refs: Vec<(&str, &str, &str)> = computed_skill_digests
        .iter()
        .map(|(id, name, d)| (*id, *name, d.as_str()))
        .collect();
    let computed_bundle_digest = compute_bundle_digest(&bundle_refs);
    if computed_bundle_digest != manifest.bundle_digest {
        return Err(SkillPackageError::DigestMismatch {
            target: "bundleDigest".into(),
            expected: manifest.bundle_digest.clone(),
            actual: computed_bundle_digest,
        });
    }

    Ok(VerifiedBundle {
        manifest,
        archive_sha256: sha256_hex(compressed_archive),
        compressed_bytes: compressed_archive.len(),
        total_file_bytes,
        total_file_count,
    })
}
