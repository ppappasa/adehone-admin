-- Secret scan at finalization and automatic rejection (docs/skill-registry-design.md 5.12, 8;
-- ADR-0021).
--
-- * skill_versions.reject_source: who rejected a version ('admin' or 'system'). Versions rejected
--   before this migration were all decided by an administrator.
-- * skill_versions.scan_findings_json: for a system rejection, the rule set version and the
--   findings (path, line, rule ID and name). It never holds the matched value.
-- * skill_review_history gets the 'AUTO_REJECTED' action, which has no actor. A CHECK cannot be
--   altered in SQLite, so the table is rebuilt as in 0005.
-- * secret_scan_rules: the rule table the scan reads. Only the built-in rules exist for now; the
--   administrator feature (S7) adds API and screens on top. `policies.secret_scan_rules.version`
--   is the rule set version and grows with every rule change.

ALTER TABLE skill_versions ADD COLUMN reject_source TEXT
    CHECK (reject_source IN ('admin', 'system'));
ALTER TABLE skill_versions ADD COLUMN scan_findings_json TEXT;
UPDATE skill_versions SET reject_source = 'admin' WHERE status = 'REJECTED';

CREATE TABLE skill_review_history_new (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    version_id TEXT REFERENCES skill_versions(id),
    action TEXT NOT NULL CHECK (action IN (
        'REQUESTED', 'WITHDRAWN', 'APPROVED', 'REJECTED', 'BLOCKED', 'UNBLOCKED', 'DELETED',
        'OWNER_DELETED', 'AUTO_REJECTED')),
    scope TEXT,
    reason TEXT,
    -- NULL for steps the system takes itself (AUTO_REJECTED).
    actor_id TEXT,
    created_at TEXT NOT NULL
);

INSERT INTO skill_review_history_new
    (id, skill_id, version_id, action, scope, reason, actor_id, created_at)
SELECT id, skill_id, version_id, action, scope, reason, actor_id, created_at
FROM skill_review_history;

DROP TABLE skill_review_history;
ALTER TABLE skill_review_history_new RENAME TO skill_review_history;

CREATE INDEX idx_skill_review_history_created ON skill_review_history(created_at, id);
CREATE INDEX idx_skill_review_history_skill ON skill_review_history(skill_id);

CREATE TABLE secret_scan_rules (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('builtin', 'custom')),
    -- Regular expression for the linear-time engine (no look-around, no back-references).
    pattern TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL DEFAULT 'reject' CHECK (action IN ('reject', 'warn', 'off')),
    allow_json TEXT NOT NULL DEFAULT '[]',
    created_by TEXT,
    updated_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1
);

INSERT INTO secret_scan_rules (id, name, kind, pattern, description, created_at, updated_at)
VALUES
    ('private_key_block', '개인 키 블록', 'builtin',
     '-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----',
     'PEM 형식 개인 키의 시작 줄',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ('aws_access_key_id', 'AWS 액세스 키 ID', 'builtin',
     '\b(?:AKIA|ASIA)[0-9A-Z]{16}\b',
     'AKIA 또는 ASIA로 시작하는 20자 키 ID',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ('github_token', 'GitHub 토큰', 'builtin',
     '\b(?:gh[pous]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,})',
     'ghp_·gho_·ghu_·ghs_·github_pat_ 토큰',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ('slack_token', 'Slack 토큰', 'builtin',
     '\bxox[abprs]-[A-Za-z0-9-]{10,}',
     'xoxa-·xoxb-·xoxp-·xoxr-·xoxs- 토큰',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ('google_api_key', 'Google API 키', 'builtin',
     '\bAIza[0-9A-Za-z_-]{35}',
     'AIza로 시작하는 39자 키',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ('anthropic_api_key', 'Anthropic API 키', 'builtin',
     '\bsk-ant-[A-Za-z0-9_-]{20,}',
     'sk-ant-로 시작하는 키',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    ('model_api_key', '모델 API 키 (sk-)', 'builtin',
     '\bsk-(?:proj-)?[A-Za-z0-9]{32,}',
     'sk-로 시작하는 영숫자 32자 이상 키',
     strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));

INSERT INTO policies (key, value_json, version, updated_at)
VALUES ('secret_scan_rules', '{}', 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));
