-- Privacy terms by version (issue #65, ADR-0029).
--
-- Until now the terms were one `termsVersion` and `termsText` in the `server_settings` policy.
-- Each version is now a row. `seq` is the publication order: it is given when a version is
-- published (highest + 1) and stays NULL before. A version is unpublished (`published_at` NULL),
-- in force (`published_at` set, `retired_at` NULL) or retired (both set). Published terms are never
-- edited, so the text a user agreed to stays what they agreed to; `revision` grows with each change
-- and guards edits, publishing and deletion against concurrent changes.

CREATE TABLE IF NOT EXISTS terms_versions (
    id TEXT PRIMARY KEY NOT NULL,
    version TEXT NOT NULL,
    text TEXT NOT NULL,
    seq INTEGER,
    revision INTEGER NOT NULL DEFAULT 1,
    created_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    published_at TEXT,
    retired_at TEXT
);

-- Names are compared ignoring case.
CREATE UNIQUE INDEX IF NOT EXISTS idx_terms_versions_version
    ON terms_versions (version COLLATE NOCASE);

CREATE UNIQUE INDEX IF NOT EXISTS idx_terms_versions_seq
    ON terms_versions (seq) WHERE seq IS NOT NULL;

-- At most one version is in force.
CREATE UNIQUE INDEX IF NOT EXISTS idx_terms_versions_in_force
    ON terms_versions ((1)) WHERE published_at IS NOT NULL AND retired_at IS NULL;

-- The terms of the saved settings become version 1, in force. Without saved settings the server
-- used its built-in terms (`load_settings` before this migration).
INSERT INTO terms_versions
    (id, version, text, seq, revision, created_by, created_at, updated_at, published_at, retired_at)
SELECT
    'terms_' || lower(hex(randomblob(16))),
    COALESCE(
        (SELECT json_extract(value_json, '$.termsVersion') FROM policies WHERE key = 'server_settings'),
        '2026-12-v1'
    ),
    COALESCE(
        (SELECT json_extract(value_json, '$.termsText') FROM policies WHERE key = 'server_settings'),
        '사내 개발 도구 사용 및 보안 정책 준수에 동의합니다.'
    ),
    1,
    1,
    NULL,
    COALESCE((SELECT updated_at FROM policies WHERE key = 'server_settings'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    COALESCE((SELECT updated_at FROM policies WHERE key = 'server_settings'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    COALESCE((SELECT updated_at FROM policies WHERE key = 'server_settings'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    NULL
WHERE NOT EXISTS (SELECT 1 FROM terms_versions);
