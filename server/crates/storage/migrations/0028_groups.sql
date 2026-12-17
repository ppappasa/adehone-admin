-- Group composition, group-leader approvals, group create/delete requests,
-- and per-group skill review & deployment scoping (docs/group-management-design.md, #96).

CREATE TABLE IF NOT EXISTS groups (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    leader_id TEXT REFERENCES users(id),
    version INTEGER NOT NULL DEFAULT 1,
    created_by TEXT REFERENCES users(id),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_groups_active_name
    ON groups(LOWER(name)) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_groups_leader
    ON groups(leader_id) WHERE leader_id IS NOT NULL AND deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS group_members (
    group_id TEXT NOT NULL REFERENCES groups(id),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    added_by TEXT REFERENCES users(id),
    added_at TEXT NOT NULL,
    PRIMARY KEY (group_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_group_members_user ON group_members(user_id);

CREATE TABLE IF NOT EXISTS group_requests (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('CREATE', 'DELETE')),
    group_id TEXT REFERENCES groups(id),
    requested_name TEXT,
    requested_description TEXT,
    request_leader INTEGER NOT NULL DEFAULT 0 CHECK (request_leader IN (0, 1)),
    reason TEXT NOT NULL,
    requester_id TEXT NOT NULL REFERENCES users(id),
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    closed_at TEXT,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_group_requests_pending_delete
    ON group_requests(group_id) WHERE kind = 'DELETE' AND status = 'PENDING';
CREATE UNIQUE INDEX IF NOT EXISTS idx_group_requests_pending_create_name
    ON group_requests(LOWER(requested_name))
    WHERE kind = 'CREATE' AND status = 'PENDING' AND requested_name IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_group_requests_queue
    ON group_requests(status, created_at, id);
CREATE INDEX IF NOT EXISTS idx_group_requests_requester
    ON group_requests(requester_id, created_at, id);

CREATE TABLE IF NOT EXISTS skill_group_scopes (
    skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES groups(id),
    granted_by TEXT REFERENCES users(id),
    granted_at TEXT NOT NULL,
    PRIMARY KEY (skill_id, group_id)
);

CREATE INDEX IF NOT EXISTS idx_skill_group_scopes_group ON skill_group_scopes(group_id);

CREATE TABLE IF NOT EXISTS skill_version_group_reviews (
    version_id TEXT NOT NULL REFERENCES skill_versions(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES groups(id),
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (version_id, group_id)
);

CREATE INDEX IF NOT EXISTS idx_skill_version_group_reviews_queue
    ON skill_version_group_reviews(status, group_id, created_at, version_id);

ALTER TABLE users ADD COLUMN requested_group_id TEXT REFERENCES groups(id);
CREATE INDEX IF NOT EXISTS idx_users_requested_group
    ON users(requested_group_id) WHERE requested_group_id IS NOT NULL;

ALTER TABLE signup_applications ADD COLUMN requested_group_id TEXT;
ALTER TABLE signup_applications ADD COLUMN requested_group_name TEXT;

ALTER TABLE skill_uploads ADD COLUMN target_scope TEXT NOT NULL DEFAULT 'org'
    CHECK (target_scope IN ('org', 'groups'));
ALTER TABLE skill_uploads ADD COLUMN target_group_ids_json TEXT;

ALTER TABLE skill_versions ADD COLUMN target_scope TEXT NOT NULL DEFAULT 'org'
    CHECK (target_scope IN ('org', 'groups'));

ALTER TABLE skill_review_history ADD COLUMN group_id TEXT;
ALTER TABLE skill_review_history ADD COLUMN group_name TEXT;
CREATE INDEX IF NOT EXISTS idx_skill_review_history_group
    ON skill_review_history(group_id) WHERE group_id IS NOT NULL;
