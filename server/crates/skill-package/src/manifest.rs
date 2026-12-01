use serde::{Deserialize, Serialize};

use crate::error::SkillPackageError;
use crate::hash::FileClassification;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginJson {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleManifest {
    pub schema_version: u32,
    pub package_id: String,
    pub version_id: String,
    pub bundle_name: String,
    pub description: String,
    pub created_at: String,
    pub skills: Vec<ManifestSkill>,
    pub bundle_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub digest: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestFile {
    pub path: String,
    pub size: u64,
    pub executable: bool,
    pub classification: FileClassification,
    pub sha256: String,
    pub identity_sha256: String,
}

/// Extracts `name` from YAML frontmatter at the top of `SKILL.md`.
pub fn parse_skill_md_frontmatter_name(
    skill_name: &str,
    content: &str,
) -> Result<String, SkillPackageError> {
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut lines = trimmed.lines();
    let Some(first) = lines.next() else {
        return Err(SkillPackageError::InvalidSkillMdFrontmatter {
            skill: skill_name.to_owned(),
            detail: "empty SKILL.md".into(),
        });
    };
    if first.trim() != "---" {
        return Err(SkillPackageError::InvalidSkillMdFrontmatter {
            skill: skill_name.to_owned(),
            detail: "missing opening YAML frontmatter delimiter '---'".into(),
        });
    }

    let mut found_name = None;
    let mut closed = false;
    for line in lines {
        let t = line.trim();
        if t == "---" {
            closed = true;
            break;
        }
        if let Some(rest) = line.strip_prefix("name:") {
            let val = rest.trim();
            let unquoted = val
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(val);
            found_name = Some(unquoted.to_owned());
        }
    }

    if !closed {
        return Err(SkillPackageError::InvalidSkillMdFrontmatter {
            skill: skill_name.to_owned(),
            detail: "unclosed YAML frontmatter".into(),
        });
    }

    found_name.ok_or_else(|| SkillPackageError::InvalidSkillMdFrontmatter {
        skill: skill_name.to_owned(),
        detail: "missing 'name' field in frontmatter".into(),
    })
}
