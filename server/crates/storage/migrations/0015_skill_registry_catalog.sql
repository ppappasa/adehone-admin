-- Skill registry catalog (docs/skill-registry-design.md 3, 6, 8; ADR-0017, ADR-0020).
--
-- * skills.contribution_policy: who may publish new versions besides the owner. Every skill starts
--   as 'owner_only'; the 'open' policy is settable from S2.
-- * skill_versions.version_number: sequence among a skill's approved versions (1, 2, 3, ...).
--   Versions approved before this migration are numbered per skill in the order of created_at,
--   then id. Pending, rejected and withdrawn versions have none.
-- * skill_versions.approved_at: when the version was approved. Filled from the review history,
--   or from created_at when the history has no entry.
-- * skill_downloads: per-day download counts by user. It starts empty: earlier downloads in
--   audit_logs are not counted (the owner's own downloads are excluded from statistics, and the
--   audit log does not tell a skill's owner at that time).

ALTER TABLE skills ADD COLUMN contribution_policy TEXT NOT NULL DEFAULT 'owner_only'
    CHECK (contribution_policy IN ('owner_only', 'open'));

ALTER TABLE skill_versions ADD COLUMN version_number INTEGER;
ALTER TABLE skill_versions ADD COLUMN approved_at TEXT;

UPDATE skill_versions
SET version_number = (
    SELECT COUNT(*) FROM skill_versions o
    WHERE o.skill_id = skill_versions.skill_id
      AND o.status IN ('ACTIVE', 'BLOCKED')
      AND (o.created_at < skill_versions.created_at
           OR (o.created_at = skill_versions.created_at AND o.id <= skill_versions.id))
)
WHERE status IN ('ACTIVE', 'BLOCKED');

UPDATE skill_versions
SET approved_at = COALESCE(
    (SELECT MAX(h.created_at) FROM skill_review_history h
     WHERE h.version_id = skill_versions.id AND h.action = 'APPROVED'),
    created_at)
WHERE status IN ('ACTIVE', 'BLOCKED');

CREATE UNIQUE INDEX idx_skill_versions_number
    ON skill_versions(skill_id, version_number) WHERE version_number IS NOT NULL;

CREATE TABLE skill_downloads (
    skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    version_id TEXT NOT NULL REFERENCES skill_versions(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL,
    -- UTC date, YYYY-MM-DD.
    day TEXT NOT NULL,
    count INTEGER NOT NULL CHECK (count > 0),
    PRIMARY KEY (skill_id, version_id, user_id, day)
);

CREATE INDEX idx_skill_downloads_day ON skill_downloads(day);
