-- Skill deletion requests (docs/skill-registry-design.md 4.6, 5.8, 8; ADR-0018).
--
-- * skill_deletion_requests: an owner asks, an administrator decides. A skill has at most one
--   PENDING request (partial unique index). `version` is the optimistic lock the administrator
--   sends back. `closed_at` is set when the request leaves PENDING and is what retention counts
--   from for rejected and withdrawn requests (ADR-0008).
-- * skill_review_history gets the DELETE_REQUESTED, DELETE_REQUEST_REJECTED and
--   DELETE_REQUEST_WITHDRAWN actions and a nullable `request_id`, so that retention can remove
--   the history of a rejected or withdrawn request together with it. A CHECK cannot be altered in
--   SQLite, so the table is rebuilt as in 0005 and 0017.

CREATE TABLE skill_deletion_requests (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    requested_by TEXT NOT NULL REFERENCES users(id),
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

CREATE UNIQUE INDEX idx_skill_deletion_requests_one_pending
    ON skill_deletion_requests(skill_id) WHERE status = 'PENDING';
CREATE INDEX idx_skill_deletion_requests_queue
    ON skill_deletion_requests(status, created_at, id);
CREATE INDEX idx_skill_deletion_requests_skill
    ON skill_deletion_requests(skill_id, created_at, id);

CREATE TABLE skill_review_history_new (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    version_id TEXT REFERENCES skill_versions(id),
    action TEXT NOT NULL CHECK (action IN (
        'REQUESTED', 'WITHDRAWN', 'APPROVED', 'REJECTED', 'BLOCKED', 'UNBLOCKED', 'DELETED',
        'OWNER_DELETED', 'AUTO_REJECTED',
        'DELETE_REQUESTED', 'DELETE_REQUEST_REJECTED', 'DELETE_REQUEST_WITHDRAWN')),
    scope TEXT,
    reason TEXT,
    -- NULL for steps the system takes itself (AUTO_REJECTED).
    actor_id TEXT,
    created_at TEXT NOT NULL,
    -- The deletion request a DELETE_* step belongs to.
    request_id TEXT
);

INSERT INTO skill_review_history_new
    (id, skill_id, version_id, action, scope, reason, actor_id, created_at)
SELECT id, skill_id, version_id, action, scope, reason, actor_id, created_at
FROM skill_review_history;

DROP TABLE skill_review_history;
ALTER TABLE skill_review_history_new RENAME TO skill_review_history;

CREATE INDEX idx_skill_review_history_created ON skill_review_history(created_at, id);
CREATE INDEX idx_skill_review_history_skill ON skill_review_history(skill_id);
CREATE INDEX idx_skill_review_history_request ON skill_review_history(request_id)
    WHERE request_id IS NOT NULL;
