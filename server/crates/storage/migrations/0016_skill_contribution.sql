-- Contributions to other users' skills (docs/skill-registry-design.md 3, 5.4; ADR-0017).
--
-- * skill_versions.base_version_id: the version the publisher based this one on, kept for the
--   approval screen. It is a plain column, not a foreign key: retention may delete the old version
--   later, and the pointer must not block that.
-- * skill_uploads.base_version_id and contribution_policy: what the reservation asked for, applied
--   when the upload is finalized (a new skill's row only exists from then on).

ALTER TABLE skill_versions ADD COLUMN base_version_id TEXT;
ALTER TABLE skill_uploads ADD COLUMN base_version_id TEXT;
ALTER TABLE skill_uploads ADD COLUMN contribution_policy TEXT
    CHECK (contribution_policy IN ('owner_only', 'open'));
