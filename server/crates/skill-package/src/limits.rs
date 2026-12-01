/// Archive and bundle size/structure limits (`docs/architecture.md` §4.5).
pub const MAX_COMPRESSED_BYTES: usize = 40 * 1024 * 1024; // 40 MiB
pub const MAX_EXPANDED_TAR_BYTES: usize = 40 * 1024 * 1024; // 40 MiB
pub const MAX_METADATA_BYTES: usize = 1024 * 1024; // 1 MiB (plugin.json / manifest.json)
pub const MAX_TOTAL_FILES_BYTES: usize = 32 * 1024 * 1024; // 32 MiB
pub const MAX_SINGLE_FILE_BYTES: usize = 4 * 1024 * 1024; // 4 MiB
pub const MAX_TOTAL_FILE_COUNT: usize = 512;
pub const MAX_PATH_DEPTH: usize = 16;
pub const MAX_DESCRIPTION_CHARS: usize = 4_096;
pub const MAX_ID_LEN: usize = 128;
pub const MAX_NAME_LEN: usize = 64;

pub const PLUGIN_JSON_PATH: &str = "plugin.json";
pub const MANIFEST_JSON_PATH: &str = "dev.orca.skill-sharing/manifest.json";
pub const SKILLS_PREFIX: &str = "skills/";
pub const SUPPORTED_SCHEMA_VERSION: u32 = 1;
