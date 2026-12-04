-- Deputy approvers (docs/adr/0009-deputy-approvers.md). Kept apart from `admin_roles`: a deputy
-- is admitted only by endpoints that explicitly decide pending requests of its kind.

CREATE TABLE approval_delegates (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    kind TEXT NOT NULL CHECK (kind IN ('user', 'skill')),
    -- NULL lasts until released. The appointment stops counting once this time passes.
    expires_at TEXT,
    granted_by TEXT NOT NULL,
    granted_at TEXT NOT NULL,
    UNIQUE (user_id, kind)
);
