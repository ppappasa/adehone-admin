-- Stage 3 admin governance:
-- - `version` optimistic locks for admin mutations on skills, versions, and share links
-- - `block_reason` shown to administrators while a version stays blocked

ALTER TABLE skills ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE skill_versions ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE skill_versions ADD COLUMN block_reason TEXT;
ALTER TABLE skill_shares ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
