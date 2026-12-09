//! Secret scan of a bundle at finalization (`docs/skill-registry-design.md` 5.12, ADR-0021).
//!
//! The scan runs over the decrypted archive in memory. It reports only where a match is (path,
//! line) and which rule found it. **The matched text is never kept**: it is not stored, logged,
//! returned or put in an error, and the regex engine used has no look-around or back-references,
//! so a rule cannot take more than linear time.

use adehone_skill_package::tar_ustar::parse_gzip_ustar;
use adehone_skill_package::{classify_bytes, FileClassification};
use regex::{Regex, RegexBuilder};
use sqlx::SqlitePool;

use crate::dto::{SkillAutoRejectionDto, SkillScanFindingDto};
use crate::error::ApiError;

/// Findings listed in a response and kept with the version; the rest are only counted.
pub(crate) const MAX_LISTED_FINDINGS: usize = 50;
/// Findings named in the one-line summary.
const SUMMARY_FINDINGS: usize = 3;
/// Compiled size limit for a rule, so a rule table entry cannot use much memory.
const REGEX_SIZE_LIMIT: usize = 1 << 20;

/// The code of an automatic rejection by the secret scan.
pub(crate) const SECRET_DETECTED: &str = "secret_detected";

struct Rule {
    id: String,
    name: String,
    regex: Regex,
}

/// The rules in force and the version of the rule set they came from.
pub(crate) struct RuleSet {
    pub version: u32,
    rules: Vec<Rule>,
}

/// Result of a scan: the total number of findings and the first ones in bundle order.
pub(crate) struct Scan {
    pub total: u32,
    pub findings: Vec<SkillScanFindingDto>,
}

/// Reads the rules that reject (`action = 'reject'`) with the current rule set version.
pub(crate) async fn load_rules(db: &SqlitePool) -> Result<RuleSet, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id, name, pattern FROM secret_scan_rules WHERE action = 'reject' ORDER BY id",
    )
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load secret scan rules"))?;
    let (version,): (i64,) =
        sqlx::query_as("SELECT version FROM policies WHERE key = 'secret_scan_rules'")
            .fetch_optional(db)
            .await
            .map_err(|_| ApiError::internal("load secret scan rule version"))?
            .unwrap_or((1,));

    let mut rules = Vec::with_capacity(rows.len());
    for (id, name, pattern) in rows {
        // A pattern that does not compile is a configuration fault: refusing the upload is safer
        // than silently publishing without that rule.
        let regex = RegexBuilder::new(&pattern)
            .size_limit(REGEX_SIZE_LIMIT)
            .build()
            .map_err(|_| ApiError::internal("compile secret scan rule"))?;
        rules.push(Rule { id, name, regex });
    }
    Ok(RuleSet {
        version: u32::try_from(version).unwrap_or(1),
        rules,
    })
}

/// Scans every text file of the archive, line by line. Binary files are not scanned.
pub(crate) fn scan_archive(rules: &RuleSet, archive: &[u8]) -> Result<Scan, ApiError> {
    let entries = parse_gzip_ustar(archive)
        .map_err(|_| ApiError::internal("read archive for secret scan"))?;
    let mut total = 0u32;
    let mut findings = Vec::new();
    for entry in entries {
        if classify_bytes(&entry.data) != FileClassification::Text {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&entry.data) else {
            continue;
        };
        for (index, line) in text.lines().enumerate() {
            for rule in &rules.rules {
                if !rule.regex.is_match(line) {
                    continue;
                }
                total = total.saturating_add(1);
                if findings.len() < MAX_LISTED_FINDINGS {
                    findings.push(SkillScanFindingDto {
                        path: entry.path.clone(),
                        line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                        rule_id: rule.id.clone(),
                        rule_name: rule.name.clone(),
                    });
                }
            }
        }
    }
    Ok(Scan { total, findings })
}

impl Scan {
    pub(crate) fn into_rejection(self, rules_version: u32) -> SkillAutoRejectionDto {
        SkillAutoRejectionDto {
            code: SECRET_DETECTED.to_owned(),
            rules_version,
            total_findings: self.total,
            findings: self.findings,
        }
    }
}

/// One-line, plain-text summary for the rejection reason and the notification. It names rules,
/// files and lines, never values.
pub(crate) fn summarize(rejection: &SkillAutoRejectionDto) -> String {
    let named: Vec<String> = rejection
        .findings
        .iter()
        .take(SUMMARY_FINDINGS)
        .map(|f| format!("{} ({}:{})", f.rule_name, f.path, f.line))
        .collect();
    let rest = (rejection.total_findings as usize).saturating_sub(named.len());
    let more = if rest > 0 {
        format!(" 외 {rest}건")
    } else {
        String::new()
    };
    format!(
        "비밀 정보로 보이는 내용이 발견되어 자동 반려되었습니다: {}{more}. 해당 내용을 지우고 새 버전으로 다시 올려 주세요.",
        named.join(", ")
    )
}
