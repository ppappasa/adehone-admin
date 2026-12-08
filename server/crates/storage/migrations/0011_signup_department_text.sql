-- Signup department becomes free text, and the managed department list and the signup `extra`
-- field are removed (docs/adr/0015-signup-department-free-text.md).
--
-- `users.department_id` references `departments`, so the column cannot be dropped in place and
-- `users` is rebuilt. Other tables reference `users`, so this migration runs with foreign keys
-- switched off on the migration connection, and `init_sqlite_pool` runs `PRAGMA foreign_key_check`
-- afterwards (SQLite "Making Other Kinds Of Table Schema Changes"). The old department name is
-- kept as the user's department text.

CREATE TABLE users_new (
    id TEXT PRIMARY KEY NOT NULL,
    login_id TEXT NOT NULL UNIQUE,
    password_hash TEXT,
    name TEXT,
    department TEXT,
    purpose TEXT,
    status TEXT NOT NULL CHECK (status IN ('PENDING', 'ACTIVE', 'REJECTED', 'REVOKED', 'DELETED')),
    version INTEGER NOT NULL DEFAULT 1,
    must_change_password INTEGER NOT NULL DEFAULT 0,
    temp_password_expires_at TEXT,
    failed_count INTEGER NOT NULL DEFAULT 0,
    locked_until TEXT,
    approved_by TEXT,
    approved_at TEXT,
    last_login_at TEXT,
    created_at TEXT NOT NULL,
    deleted_at TEXT,
    rejection_reason TEXT,
    skill_access_revoked_at TEXT,
    skill_access_revoked_reason TEXT
);

INSERT INTO users_new
    (id, login_id, password_hash, name, department, purpose, status, version,
     must_change_password, temp_password_expires_at, failed_count, locked_until, approved_by,
     approved_at, last_login_at, created_at, deleted_at, rejection_reason,
     skill_access_revoked_at, skill_access_revoked_reason)
SELECT u.id, u.login_id, u.password_hash, u.name, d.name, u.purpose, u.status, u.version,
       u.must_change_password, u.temp_password_expires_at, u.failed_count, u.locked_until,
       u.approved_by, u.approved_at, u.last_login_at, u.created_at, u.deleted_at,
       u.rejection_reason, u.skill_access_revoked_at, u.skill_access_revoked_reason
FROM users u
LEFT JOIN departments d ON d.id = u.department_id;

DROP TABLE users;
ALTER TABLE users_new RENAME TO users;
DROP TABLE departments;
