use thiserror::Error;

/// Structured errors returned when verifying an Orca v1 skill bundle archive.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SkillPackageError {
    #[error("compressed archive exceeds limit of {max_bytes} bytes (got {actual_bytes})")]
    CompressedTooLarge {
        max_bytes: usize,
        actual_bytes: usize,
    },

    #[error("expanded tar stream exceeds limit of {max_bytes} bytes")]
    ExpandedTooLarge { max_bytes: usize },

    #[error("gzip decompression failed: {0}")]
    GzipInvalid(String),

    #[error("invalid tar archive: {0}")]
    TarInvalid(String),

    #[error("tar header checksum mismatch at entry {index}")]
    TarChecksumMismatch { index: usize },

    #[error("non-regular tar entry '{path}' (typeflag 0x{typeflag:02x}) is forbidden")]
    NonRegularEntry { path: String, typeflag: u8 },

    #[error("unexpected trailing data after tar end-of-archive blocks")]
    TrailingTarData,

    #[error("metadata file '{path}' exceeds {max_bytes} bytes")]
    MetadataTooLarge { path: String, max_bytes: usize },

    #[error(
        "archive entry order mismatch at index {index}: expected '{expected}', got '{actual}'"
    )]
    EntryOrderMismatch {
        index: usize,
        expected: String,
        actual: String,
    },

    #[error("unexpected extra archive entry '{path}'")]
    UnexpectedExtraEntry { path: String },

    #[error("missing expected archive entry '{path}'")]
    MissingArchiveEntry { path: String },

    #[error("invalid plugin.json: {0}")]
    InvalidPluginJson(String),

    #[error("invalid manifest.json: {0}")]
    InvalidManifestJson(String),

    #[error("unsupported schemaVersion: expected 1, got {0}")]
    UnsupportedSchemaVersion(u32),

    #[error("plugin.json mismatch: {0}")]
    PluginManifestMismatch(String),

    #[error("invalid identifier '{field}': {value}")]
    InvalidIdentifier { field: &'static str, value: String },

    #[error("invalid bundle name: {0}")]
    InvalidBundleName(String),

    #[error("invalid skill name: {0}")]
    InvalidSkillName(String),

    #[error("description for '{field}' exceeds {max_chars} characters")]
    DescriptionTooLong { field: String, max_chars: usize },

    #[error("bundle must contain at least one skill")]
    EmptySkills,

    #[error("duplicate skill {field}: '{value}'")]
    DuplicateSkill { field: &'static str, value: String },

    #[error("skills are not sorted in ascending UTF-16 order at '{name}'")]
    SkillsNotSorted { name: String },

    #[error("files in skill '{skill}' are not sorted in ascending UTF-16 order at '{path}'")]
    FilesNotSorted { skill: String, path: String },

    #[error("invalid file path '{path}': {reason}")]
    InvalidPath { path: String, reason: &'static str },

    #[error("forbidden OS metadata file: '{path}'")]
    ForbiddenOsMetadata { path: String },

    #[error("case-insensitive duplicate path '{path}' in skill '{skill}'")]
    CaseInsensitiveDuplicatePath { skill: String, path: String },

    #[error("file '{path}' exceeds single-file limit of {max_bytes} bytes")]
    FileTooLarge { path: String, max_bytes: usize },

    #[error("total bundle file size exceeds {max_bytes} bytes")]
    TotalSizeTooLarge { max_bytes: usize },

    #[error("total bundle file count exceeds {max_files}")]
    TooManyFiles { max_files: usize },

    #[error("entry '{path}' size mismatch: manifest {expected}, tar {actual}")]
    FileSizeMismatch {
        path: String,
        expected: u64,
        actual: u64,
    },

    #[error("entry '{path}' executable flag mismatch: manifest {expected}, tar {actual}")]
    ExecutableMismatch {
        path: String,
        expected: bool,
        actual: bool,
    },

    #[error("skill '{skill}' is missing required SKILL.md")]
    MissingSkillMd { skill: String },

    #[error("SKILL.md in skill '{skill}' has invalid or mismatched frontmatter name: {detail}")]
    InvalidSkillMdFrontmatter { skill: String, detail: String },

    #[error("file '{path}' classification mismatch: manifest '{expected}', computed '{actual}'")]
    ClassificationMismatch {
        path: String,
        expected: String,
        actual: String,
    },

    #[error("digest mismatch for {target}: expected '{expected}', computed '{actual}'")]
    DigestMismatch {
        target: String,
        expected: String,
        actual: String,
    },

    #[error("reservation mismatch for '{field}': expected '{expected}', got '{actual}'")]
    ReservationMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
}
