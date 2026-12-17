use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use proptest::prelude::*;
use rstest::rstest;
use serde::Deserialize;
use synapse_lab_skill_package::error::SkillPackageError;
use synapse_lab_skill_package::naming::{
    cmp_utf16, validate_bundle_name, validate_id, validate_skill_file_path, validate_skill_name,
};
use synapse_lab_skill_package::{verify_bundle, ExpectedReservation};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExpectedCatalog {
    schema_version: u32,
    fixtures: Vec<FixtureCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureCase {
    filename: String,
    expect_valid: bool,
    package_id: Option<String>,
    version_id: Option<String>,
    bundle_name: Option<String>,
    bundle_digest: Option<String>,
    archive_sha256: Option<String>,
    skill_digests: Option<HashMap<String, String>>,
    expected_error: Option<String>,
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../contract/fixtures/skill-package")
}

fn error_variant_name(err: &SkillPackageError) -> &'static str {
    match err {
        SkillPackageError::CompressedTooLarge { .. } => "CompressedTooLarge",
        SkillPackageError::ExpandedTooLarge { .. } => "ExpandedTooLarge",
        SkillPackageError::GzipInvalid(_) => "GzipInvalid",
        SkillPackageError::TarInvalid(_) => "TarInvalid",
        SkillPackageError::TarChecksumMismatch { .. } => "TarChecksumMismatch",
        SkillPackageError::NonRegularEntry { .. } => "NonRegularEntry",
        SkillPackageError::TrailingTarData => "TrailingTarData",
        SkillPackageError::MetadataTooLarge { .. } => "MetadataTooLarge",
        SkillPackageError::EntryOrderMismatch { .. } => "EntryOrderMismatch",
        SkillPackageError::UnexpectedExtraEntry { .. } => "UnexpectedExtraEntry",
        SkillPackageError::MissingArchiveEntry { .. } => "MissingArchiveEntry",
        SkillPackageError::InvalidPluginJson(_) => "InvalidPluginJson",
        SkillPackageError::InvalidManifestJson(_) => "InvalidManifestJson",
        SkillPackageError::UnsupportedSchemaVersion(_) => "UnsupportedSchemaVersion",
        SkillPackageError::PluginManifestMismatch(_) => "PluginManifestMismatch",
        SkillPackageError::InvalidIdentifier { .. } => "InvalidIdentifier",
        SkillPackageError::InvalidBundleName(_) => "InvalidBundleName",
        SkillPackageError::InvalidSkillName(_) => "InvalidSkillName",
        SkillPackageError::DescriptionTooLong { .. } => "DescriptionTooLong",
        SkillPackageError::EmptySkills => "EmptySkills",
        SkillPackageError::DuplicateSkill { .. } => "DuplicateSkill",
        SkillPackageError::SkillsNotSorted { .. } => "SkillsNotSorted",
        SkillPackageError::FilesNotSorted { .. } => "FilesNotSorted",
        SkillPackageError::InvalidPath { .. } => "InvalidPath",
        SkillPackageError::ForbiddenOsMetadata { .. } => "ForbiddenOsMetadata",
        SkillPackageError::CaseInsensitiveDuplicatePath { .. } => "CaseInsensitiveDuplicatePath",
        SkillPackageError::FileTooLarge { .. } => "FileTooLarge",
        SkillPackageError::TotalSizeTooLarge { .. } => "TotalSizeTooLarge",
        SkillPackageError::TooManyFiles { .. } => "TooManyFiles",
        SkillPackageError::FileSizeMismatch { .. } => "FileSizeMismatch",
        SkillPackageError::ExecutableMismatch { .. } => "ExecutableMismatch",
        SkillPackageError::MissingSkillMd { .. } => "MissingSkillMd",
        SkillPackageError::InvalidSkillMdFrontmatter { .. } => "InvalidSkillMdFrontmatter",
        SkillPackageError::ClassificationMismatch { .. } => "ClassificationMismatch",
        SkillPackageError::DigestMismatch { .. } => "DigestMismatch",
        SkillPackageError::ReservationMismatch { .. } => "ReservationMismatch",
    }
}

#[test]
fn verifies_all_orca_reference_fixtures() {
    let dir = fixtures_dir();
    let raw = fs::read_to_string(dir.join("expected.json")).expect("expected.json must exist");
    let catalog: ExpectedCatalog = serde_json::from_str(&raw).expect("valid expected.json");
    assert_eq!(catalog.schema_version, 1);
    assert!(!catalog.fixtures.is_empty());

    for case in &catalog.fixtures {
        let bytes = fs::read(dir.join(&case.filename))
            .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", case.filename));
        let res = verify_bundle(&bytes, None);

        if case.expect_valid {
            let verified = res.unwrap_or_else(|e| {
                panic!("expected {} to be valid, got error: {e}", case.filename)
            });
            assert_eq!(
                verified.manifest.package_id,
                case.package_id.as_deref().unwrap()
            );
            assert_eq!(
                verified.manifest.version_id,
                case.version_id.as_deref().unwrap()
            );
            assert_eq!(
                verified.manifest.bundle_name,
                case.bundle_name.as_deref().unwrap()
            );
            assert_eq!(
                verified.manifest.bundle_digest,
                case.bundle_digest.as_deref().unwrap()
            );
            assert_eq!(
                verified.archive_sha256,
                case.archive_sha256.as_deref().unwrap()
            );
            if let Some(expected_digests) = &case.skill_digests {
                for skill in &verified.manifest.skills {
                    assert_eq!(
                        expected_digests.get(&skill.name).map(String::as_str),
                        Some(skill.digest.as_str()),
                        "skill digest mismatch for {}",
                        skill.name
                    );
                }
            }
        } else {
            let err = res.expect_err(&format!("expected {} to fail", case.filename));
            assert_eq!(
                error_variant_name(&err),
                case.expected_error.as_deref().unwrap(),
                "fixture {} returned unexpected error: {err}",
                case.filename
            );
        }
    }
}

#[test]
fn verifies_reservation_match_and_rejects_mismatch() {
    let bytes =
        fs::read(fixtures_dir().join("valid-multi-skill.tar.gz")).expect("valid fixture exists");

    let ok = verify_bundle(
        &bytes,
        Some(ExpectedReservation {
            package_id: "pkg_01JSYNLAB001",
            version_id: "ver_01JSYNLAB001",
            bundle_name: "corp.dev-tools",
        }),
    );
    assert!(ok.is_ok());

    let bad = verify_bundle(
        &bytes,
        Some(ExpectedReservation {
            package_id: "pkg_DIFFERENT",
            version_id: "ver_01JSYNLAB001",
            bundle_name: "corp.dev-tools",
        }),
    );
    assert!(matches!(
        bad,
        Err(SkillPackageError::ReservationMismatch {
            field: "packageId",
            ..
        })
    ));
}

#[test]
fn utf16_ordering_matches_javascript() {
    // U+1F600 (0xD83D 0xDE00) < U+E000 (0xE000) in UTF-16, opposite in UTF-8.
    let emoji = "notes/\u{1F600}.txt";
    let pua = "notes/\u{E000}.txt";
    assert_eq!(cmp_utf16(emoji, pua), std::cmp::Ordering::Less);
    assert!(emoji.as_bytes() > pua.as_bytes());
}

#[rstest]
#[case("corp.dev-tools", true)]
#[case("a", true)]
#[case("foo..bar", false)]
#[case("foo--bar", false)]
#[case(".leading", false)]
#[case("trailing-", false)]
#[case("한글번들", false)]
#[case("UpperCase", false)]
#[case("con", false)]
fn test_bundle_name_rules(#[case] input: &str, #[case] expected_ok: bool) {
    assert_eq!(validate_bundle_name(input).is_ok(), expected_ok);
}

#[rstest]
#[case("alpha-helper", true)]
#[case("0skill", true)]
#[case("-bad", false)]
#[case("bad.dot", false)]
#[case("nul", false)]
#[case("com1", false)]
fn test_skill_name_rules(#[case] input: &str, #[case] expected_ok: bool) {
    assert_eq!(validate_skill_name(input).is_ok(), expected_ok);
}

#[rstest]
#[case("SKILL.md", true)]
#[case("scripts/run.sh", true)]
#[case("/abs/path.txt", false)]
#[case("a/../b.txt", false)]
#[case("a\\b.txt", false)]
#[case(".DS_Store", false)]
#[case("sub/._resource", false)]
#[case("sub/Thumbs.db", false)]
#[case("sub/lpt1.sh", false)]
#[case("bad:colon.txt", false)]
#[case("e\u{0301}.txt", false)] // NFD decomposed 'é', must reject non-NFC
#[case("\u{00E9}.txt", true)] // NFC 'é'
fn test_skill_file_path_rules(#[case] input: &str, #[case] expected_ok: bool) {
    assert_eq!(validate_skill_file_path(input).is_ok(), expected_ok);
}

proptest! {
    #[test]
    fn accepts_valid_ids(id in "[A-Za-z0-9_-]{1,128}") {
        prop_assert!(validate_id("id", &id).is_ok());
    }

    #[test]
    fn rejects_empty_or_overlong_ids(extra in "[A-Za-z0-9_-]{129,160}") {
        prop_assert!(validate_id("id", "").is_err());
        prop_assert!(validate_id("id", &extra).is_err());
    }

    #[test]
    fn rejects_paths_deeper_than_16(depth in 17usize..25) {
        let path = (0..depth).map(|i| format!("d{i}")).collect::<Vec<_>>().join("/");
        prop_assert!(validate_skill_file_path(&path).is_err());
    }
}
