//! Secret scan of a bundle at finalization (`docs/skill-registry-design.md` 5.12, 5.13, ADR-0021).
//!
//! The scan runs over the decrypted archive in memory. It reports only where a match is (path,
//! line) and which rule found it. **The matched text is never kept**: it is compared with the
//! rule's allow-list in memory and is not stored, logged, returned or put in an error. The regex
//! engine has no look-around or back-references, so a rule cannot take more than linear time, and
//! the whole scan of one bundle is bounded by a time budget.

use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder};
use sqlx::SqlitePool;
use synapse_lab_skill_package::tar_ustar::parse_gzip_ustar;
use synapse_lab_skill_package::{classify_bytes, FileClassification};

use crate::dto::{
    ApiSecretScanAllowKind, ApiSecretScanMatchType, SecretScanAllowEntryDto,
    SecretScanTestMatchDto, SkillAutoRejectionDto, SkillScanFindingDto, SkillScanWarningsDto,
};
use crate::error::ApiError;

/// Findings listed in a response and kept with the version; the rest are only counted.
pub(crate) const MAX_LISTED_FINDINGS: usize = 50;
/// Findings named in the one-line summary.
const SUMMARY_FINDINGS: usize = 3;
/// Compiled size limit for a rule, so a rule table entry cannot use much memory.
const REGEX_SIZE_LIMIT: usize = 1 << 20;
/// Time one bundle's scan may take (5.13).
pub(crate) const SCAN_BUDGET_MS: u64 = 5_000;

/// Most rules, built-in rules included.
pub(crate) const MAX_RULES: u32 = 100;
pub(crate) const MAX_PATTERN_CHARS: usize = 500;
pub(crate) const MAX_NAME_CHARS: usize = 100;
pub(crate) const MAX_DESCRIPTION_CHARS: usize = 500;
pub(crate) const MAX_ALLOW_ENTRIES: usize = 50;
pub(crate) const MAX_ALLOW_CHARS: usize = 500;
/// Largest sample the test endpoint takes.
pub(crate) const MAX_TEST_SAMPLE_BYTES: usize = 64 * 1024;
/// Most matches the test endpoint returns.
pub(crate) const MAX_TEST_MATCHES: usize = 200;

/// The code of an automatic rejection by the secret scan.
pub(crate) const SECRET_DETECTED: &str = "secret_detected";

impl ApiSecretScanMatchType {
    pub(crate) fn as_db(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Regex => "regex",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "regex" => Some(Self::Regex),
            _ => None,
        }
    }
}

/// Why a pattern or allow-list cannot be used. Carries no part of the input.
#[derive(Debug)]
pub(crate) enum PatternError {
    /// Does not compile for the linear-time engine, or is too large compiled.
    Invalid,
    /// Matches empty text, so it would match every line.
    MatchesEmpty,
}

impl From<PatternError> for ApiError {
    fn from(err: PatternError) -> Self {
        let message = match err {
            PatternError::Invalid => {
                "Pattern does not compile (look-around and back-references are not supported)"
            }
            PatternError::MatchesEmpty => {
                "Pattern matches empty text, so it would match every line"
            }
        };
        ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_pattern",
            message,
        )
    }
}

/// Compiles a rule's pattern. `TEXT` is escaped, so its characters have no special meaning.
pub(crate) fn compile_pattern(
    pattern: &str,
    match_type: ApiSecretScanMatchType,
    case_insensitive: bool,
) -> Result<Regex, PatternError> {
    let source = match match_type {
        ApiSecretScanMatchType::Text => regex::escape(pattern),
        ApiSecretScanMatchType::Regex => pattern.to_owned(),
    };
    let regex = RegexBuilder::new(&source)
        .case_insensitive(case_insensitive)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|_| PatternError::Invalid)?;
    if regex.is_match("") {
        return Err(PatternError::MatchesEmpty);
    }
    Ok(regex)
}

/// Turns a path glob into an anchored regular expression: `**` crosses `/`, `*` and `?` do not.
fn glob_regex(glob: &str) -> Result<Regex, PatternError> {
    let mut source = String::from("^");
    let mut chars = glob.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                source.push_str(".*");
            }
            '*' => source.push_str("[^/]*"),
            '?' => source.push_str("[^/]"),
            other => source.push_str(&regex::escape(other.encode_utf8(&mut [0u8; 4]))),
        }
    }
    source.push('$');
    RegexBuilder::new(&source)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|_| PatternError::Invalid)
}

/// A rule's allow-list, ready to compare.
#[derive(Default)]
pub(crate) struct AllowList {
    values: Vec<String>,
    paths: Vec<Regex>,
}

impl AllowList {
    pub(crate) fn compile(entries: &[SecretScanAllowEntryDto]) -> Result<Self, PatternError> {
        let mut list = Self::default();
        for entry in entries {
            match entry.kind {
                ApiSecretScanAllowKind::Value => list.values.push(entry.value.clone()),
                ApiSecretScanAllowKind::Path => list.paths.push(glob_regex(&entry.value)?),
            }
        }
        Ok(list)
    }

    fn covers_path(&self, path: &str) -> bool {
        self.paths.iter().any(|glob| glob.is_match(path))
    }

    fn covers_value(&self, value: &str) -> bool {
        self.values.iter().any(|allowed| allowed == value)
    }
}

struct Rule {
    id: String,
    name: String,
    warn: bool,
    regex: Regex,
    allow: AllowList,
}

impl Rule {
    /// A match on this line that the allow-list does not cover.
    fn finds(&self, line: &str) -> bool {
        if self.allow.values.is_empty() {
            self.regex.is_match(line)
        } else {
            self.regex
                .find_iter(line)
                .any(|m| !self.allow.covers_value(m.as_str()))
        }
    }
}

/// The rules in force and the version of the rule set they came from.
pub(crate) struct RuleSet {
    pub version: u32,
    rules: Vec<Rule>,
}

/// Findings of one kind: the total and the first ones in bundle order.
#[derive(Default)]
pub(crate) struct Findings {
    pub total: u32,
    pub listed: Vec<SkillScanFindingDto>,
}

impl Findings {
    fn add(&mut self, path: &str, line: usize, rule: &Rule) {
        self.total = self.total.saturating_add(1);
        if self.listed.len() < MAX_LISTED_FINDINGS {
            self.listed.push(SkillScanFindingDto {
                path: path.to_owned(),
                line: u32::try_from(line).unwrap_or(u32::MAX),
                rule_id: rule.id.clone(),
                rule_name: rule.name.clone(),
            });
        }
    }
}

/// Result of a scan, split by what the matching rules do.
pub(crate) struct Scan {
    pub reject: Findings,
    pub warn: Findings,
}

/// Why a scan did not finish.
#[derive(Debug)]
pub(crate) enum ScanFailure {
    /// The time budget ran out.
    Timeout,
    /// The archive could not be read again (it was verified before, so this is a fault).
    Archive,
}

/// Reads the rules that are on (`reject` or `warn`) with the current rule set version.
pub(crate) async fn load_rules(db: &SqlitePool) -> Result<RuleSet, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, String, String, i64, String, String)>(
        "SELECT id, name, pattern, match_type, case_insensitive, action, allow_json \
         FROM secret_scan_rules WHERE action IN ('reject', 'warn') ORDER BY id",
    )
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load secret scan rules"))?;
    let version = load_rules_version(db).await?;

    let mut rules = Vec::with_capacity(rows.len());
    for (id, name, pattern, match_type, case_insensitive, action, allow_json) in rows {
        // A rule that does not compile is a configuration fault: refusing the upload is safer
        // than silently publishing without that rule.
        let match_type = ApiSecretScanMatchType::from_db(&match_type)
            .ok_or_else(|| ApiError::internal("read secret scan rule match type"))?;
        let regex = compile_pattern(&pattern, match_type, case_insensitive != 0)
            .map_err(|_| ApiError::internal("compile secret scan rule"))?;
        let entries: Vec<SecretScanAllowEntryDto> = serde_json::from_str(&allow_json)
            .map_err(|_| ApiError::internal("read secret scan allow-list"))?;
        let allow = AllowList::compile(&entries)
            .map_err(|_| ApiError::internal("compile secret scan allow-list"))?;
        rules.push(Rule {
            id,
            name,
            warn: action == "warn",
            regex,
            allow,
        });
    }
    Ok(RuleSet { version, rules })
}

/// The rule set version: it grows with every rule change.
pub(crate) async fn load_rules_version<'e, E>(db: E) -> Result<u32, ApiError>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let version: Option<(i64,)> =
        sqlx::query_as("SELECT version FROM policies WHERE key = 'secret_scan_rules'")
            .fetch_optional(db)
            .await
            .map_err(|_| ApiError::internal("load secret scan rule version"))?;
    Ok(version.and_then(|(v,)| u32::try_from(v).ok()).unwrap_or(1))
}

/// Scans every text file of the archive, line by line. Binary files are not scanned. Gives up
/// with [`ScanFailure::Timeout`] once `budget` has passed.
pub(crate) fn scan_archive(
    rules: &RuleSet,
    archive: &[u8],
    budget: Duration,
) -> Result<Scan, ScanFailure> {
    let started = Instant::now();
    let entries = parse_gzip_ustar(archive).map_err(|_| ScanFailure::Archive)?;
    let mut scan = Scan {
        reject: Findings::default(),
        warn: Findings::default(),
    };
    for entry in entries {
        if classify_bytes(&entry.data) != FileClassification::Text {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&entry.data) else {
            continue;
        };
        let active: Vec<&Rule> = rules
            .rules
            .iter()
            .filter(|rule| !rule.allow.covers_path(&entry.path))
            .collect();
        for (index, line) in text.lines().enumerate() {
            if started.elapsed() >= budget {
                return Err(ScanFailure::Timeout);
            }
            for rule in &active {
                if !rule.finds(line) {
                    continue;
                }
                let findings = if rule.warn {
                    &mut scan.warn
                } else {
                    &mut scan.reject
                };
                findings.add(&entry.path, index + 1, rule);
            }
        }
    }
    Ok(scan)
}

impl Findings {
    pub(crate) fn into_rejection(self, rules_version: u32) -> SkillAutoRejectionDto {
        SkillAutoRejectionDto {
            code: SECRET_DETECTED.to_owned(),
            rules_version,
            total_findings: self.total,
            findings: self.listed,
        }
    }

    pub(crate) fn into_warnings(self, rules_version: u32) -> SkillScanWarningsDto {
        SkillScanWarningsDto {
            rules_version,
            total_findings: self.total,
            findings: self.listed,
        }
    }
}

/// Tries a compiled pattern on sample text. Returns positions in UTF-16 code units, never the
/// matched text, and whether more matches exist than [`MAX_TEST_MATCHES`].
pub(crate) fn test_sample(
    regex: &Regex,
    allow: &AllowList,
    sample: &str,
    path: Option<&str>,
) -> (Vec<SecretScanTestMatchDto>, bool) {
    let path_allowed = path.is_some_and(|p| allow.covers_path(p));
    let mut matches = Vec::new();
    for (index, line) in sample.lines().enumerate() {
        for m in regex.find_iter(line) {
            if matches.len() == MAX_TEST_MATCHES {
                return (matches, true);
            }
            let start = line[..m.start()].encode_utf16().count();
            let len = m.as_str().encode_utf16().count();
            matches.push(SecretScanTestMatchDto {
                line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                start: u32::try_from(start).unwrap_or(u32::MAX),
                end: u32::try_from(start + len).unwrap_or(u32::MAX),
                allowed: path_allowed || allow.covers_value(m.as_str()),
            });
        }
    }
    (matches, false)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(kind: ApiSecretScanAllowKind, value: &str) -> SecretScanAllowEntryDto {
        SecretScanAllowEntryDto {
            kind,
            value: value.to_owned(),
        }
    }

    #[test]
    fn text_patterns_are_literal_and_follow_case_setting() {
        let text = compile_pattern("api.key(", ApiSecretScanMatchType::Text, true).unwrap();
        assert!(text.is_match("X API.KEY( y"));
        assert!(
            !text.is_match("apixkey("),
            "`.` is a dot, not any character"
        );
        let exact = compile_pattern("password=", ApiSecretScanMatchType::Text, false).unwrap();
        assert!(!exact.is_match("PASSWORD="));
    }

    #[test]
    fn unusable_patterns_are_refused() {
        for (pattern, kind) in [
            ("(?=x)", ApiSecretScanMatchType::Regex),
            ("(a)\\1", ApiSecretScanMatchType::Regex),
            ("x*", ApiSecretScanMatchType::Regex),
            ("[", ApiSecretScanMatchType::Regex),
        ] {
            assert!(compile_pattern(pattern, kind, false).is_err(), "{pattern}");
        }
        assert!(compile_pattern("[", ApiSecretScanMatchType::Text, false).is_ok());
    }

    #[test]
    fn path_globs_respect_segments() {
        let list = AllowList::compile(&[
            allow(ApiSecretScanAllowKind::Path, "skills/*/docs/**"),
            allow(ApiSecretScanAllowKind::Path, "**/example?.txt"),
        ])
        .unwrap();
        assert!(list.covers_path("skills/a/docs/x/y.md"));
        assert!(
            !list.covers_path("skills/a/b/docs/y.md"),
            "`*` stays in one segment"
        );
        assert!(list.covers_path("skills/a/example1.txt"));
        assert!(!list.covers_path("skills/a/example12.txt"));
    }

    #[test]
    fn test_sample_reports_utf16_positions_and_allowed_values() {
        let regex = compile_pattern("KEY-[0-9]+", ApiSecretScanMatchType::Regex, false).unwrap();
        let list = AllowList::compile(&[allow(ApiSecretScanAllowKind::Value, "KEY-000")]).unwrap();
        let (matches, truncated) = test_sample(&regex, &list, "한글 KEY-123\nKEY-000", None);
        assert!(!truncated);
        let got: Vec<_> = matches
            .iter()
            .map(|m| (m.line, m.start, m.end, m.allowed))
            .collect();
        assert_eq!(got, [(1, 3, 10, false), (2, 0, 7, true)]);
    }
}
