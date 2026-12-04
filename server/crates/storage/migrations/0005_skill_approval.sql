-- Stage 6 skill share approval (docs/adr/0007-skill-share-approval-and-scope.md).
--
-- SQLite cannot widen a CHECK constraint in place, so `skill_versions` is rebuilt. `skill_shares`
-- pins versions through a foreign key and migrations run inside a transaction (where foreign keys
-- cannot be switched off), so it is rebuilt against the new table before the old one is dropped.
-- Renaming `skill_versions_new` also rewrites the reference held by `skill_shares_new`.
--
-- Existing ACTIVE and BLOCKED versions keep their state and get no backfilled history.

CREATE TABLE skill_versions_new (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    bundle_digest TEXT NOT NULL,
    archive_sha256 TEXT NOT NULL,
    blob_sha256 TEXT NOT NULL,
    compressed_bytes INTEGER NOT NULL,
    manifest_json TEXT NOT NULL,
    wrapped_key_json TEXT NOT NULL,
    release_notes TEXT,
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'ACTIVE', 'REJECTED', 'WITHDRAWN', 'BLOCKED')),
    created_at TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    block_reason TEXT,
    -- Account that asked for the version to be shared; the skill's owner may change later.
    published_by TEXT,
    reject_reason TEXT,
    -- When the version became REJECTED or WITHDRAWN; the retention period starts here.
    closed_at TEXT
);

INSERT INTO skill_versions_new
    (id, skill_id, bundle_digest, archive_sha256, blob_sha256, compressed_bytes, manifest_json,
     wrapped_key_json, release_notes, status, created_at, version, block_reason, published_by)
SELECT v.id, v.skill_id, v.bundle_digest, v.archive_sha256, v.blob_sha256, v.compressed_bytes,
       v.manifest_json, v.wrapped_key_json, v.release_notes, v.status, v.created_at, v.version,
       v.block_reason,
       (SELECT u.user_id FROM skill_uploads u
         WHERE u.version_id = v.id AND u.status = 'FINALIZED' LIMIT 1)
FROM skill_versions v;

CREATE TABLE skill_shares_new (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    pinned_version_id TEXT REFERENCES skill_versions_new(id),
    created_by TEXT NOT NULL REFERENCES users(id),
    expires_at TEXT,
    revoked_at TEXT,
    created_at TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1
);

INSERT INTO skill_shares_new
    (id, skill_id, pinned_version_id, created_by, expires_at, revoked_at, created_at, version)
SELECT id, skill_id, pinned_version_id, created_by, expires_at, revoked_at, created_at, version
FROM skill_shares;

DROP TABLE skill_shares;
DROP TABLE skill_versions;
ALTER TABLE skill_versions_new RENAME TO skill_versions;
ALTER TABLE skill_shares_new RENAME TO skill_shares;

CREATE INDEX idx_skill_versions_skill ON skill_versions(skill_id, created_at);
CREATE UNIQUE INDEX idx_skill_versions_one_pending
    ON skill_versions(skill_id) WHERE status = 'PENDING';

-- Append-only decision history. Rows are removed only by retention and by a system
-- administrator deleting a skill's history (docs/adr/0008-retention-and-decision-history-deletion.md).
-- `version_id` is NULL for steps that concern the whole skill (deletion).
CREATE TABLE skill_review_history (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    version_id TEXT REFERENCES skill_versions(id),
    action TEXT NOT NULL CHECK (action IN (
        'REQUESTED', 'WITHDRAWN', 'APPROVED', 'REJECTED', 'BLOCKED', 'UNBLOCKED', 'DELETED',
        'OWNER_DELETED')),
    scope TEXT,
    reason TEXT,
    actor_id TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX idx_skill_review_history_created ON skill_review_history(created_at, id);
CREATE INDEX idx_skill_review_history_skill ON skill_review_history(skill_id);
