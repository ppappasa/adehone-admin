-- Active / inactive / discarded states for users, skills and groups (issue #88, ADR-0047).
--
-- Stored account values do not change: REVOKED is shown as inactive and DELETED as discarded.
-- `revoked_reason` says who made an account inactive: an administrator, or the server after the
-- inactivity period. Only the latter may ask to be activated again.
--
-- `last_active_at` is what the inactivity period is counted from: the latest app sign-in, console
-- sign-in or token refresh, and the moment an account was approved or activated again. Token
-- refreshes were not recorded before this file, so accounts that are ACTIVE now start counting at
-- the upgrade rather than at their last sign-in.
ALTER TABLE users ADD COLUMN revoked_reason TEXT
    CHECK (revoked_reason IN ('ADMIN', 'INACTIVITY'));
UPDATE users SET revoked_reason = 'ADMIN' WHERE status = 'REVOKED';
ALTER TABLE users ADD COLUMN last_active_at TEXT;
UPDATE users SET last_active_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE status = 'ACTIVE';

-- An account the server made inactive asks to be activated again. An account has at most one
-- PENDING request. `version` is the optimistic lock the decider sends back.
CREATE TABLE user_reactivation_requests (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    closed_at TEXT,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX idx_user_reactivation_requests_one_pending
    ON user_reactivation_requests(user_id) WHERE status = 'PENDING';
CREATE INDEX idx_user_reactivation_requests_queue
    ON user_reactivation_requests(status, created_at, id);
CREATE INDEX idx_user_reactivation_requests_user
    ON user_reactivation_requests(user_id, created_at, id);

-- A disabled group keeps its members and leader but has no effect until it is enabled again.
ALTER TABLE groups ADD COLUMN disabled_at TEXT;

-- `skills.status` is free text: 'ACTIVE', 'DISABLED' or 'DELETED'. The history gains the two
-- switches. A CHECK cannot be altered in SQLite, so the table is rebuilt as in 0005 and 0018.
CREATE TABLE skill_review_history_new (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    version_id TEXT REFERENCES skill_versions(id),
    action TEXT NOT NULL CHECK (action IN (
        'REQUESTED', 'WITHDRAWN', 'APPROVED', 'REJECTED', 'BLOCKED', 'UNBLOCKED', 'DELETED',
        'OWNER_DELETED', 'AUTO_REJECTED',
        'DELETE_REQUESTED', 'DELETE_REQUEST_REJECTED', 'DELETE_REQUEST_WITHDRAWN',
        'DISABLED', 'ENABLED')),
    scope TEXT,
    reason TEXT,
    -- NULL for steps the system takes itself (AUTO_REJECTED).
    actor_id TEXT,
    created_at TEXT NOT NULL,
    -- The deletion request a DELETE_* step belongs to.
    request_id TEXT,
    group_id TEXT,
    group_name TEXT
);

INSERT INTO skill_review_history_new
    (id, skill_id, version_id, action, scope, reason, actor_id, created_at, request_id,
     group_id, group_name)
SELECT id, skill_id, version_id, action, scope, reason, actor_id, created_at, request_id,
       group_id, group_name
FROM skill_review_history
ORDER BY rowid;

DROP TABLE skill_review_history;
ALTER TABLE skill_review_history_new RENAME TO skill_review_history;

CREATE INDEX idx_skill_review_history_created ON skill_review_history(created_at, id);
CREATE INDEX idx_skill_review_history_skill ON skill_review_history(skill_id);
CREATE INDEX idx_skill_review_history_request ON skill_review_history(request_id)
    WHERE request_id IS NOT NULL;
CREATE INDEX idx_skill_review_history_group ON skill_review_history(group_id)
    WHERE group_id IS NOT NULL;
