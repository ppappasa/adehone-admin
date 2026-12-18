-- App number-matching second factor (issue #94, ADR-0049).
--
-- `two_factor_devices` holds the one device an account approves from. The client makes the
-- `deviceId` (32 random bytes); only its SHA-256 is stored here, never the value. The wrong-number
-- count and the lock sit on this row, apart from the app sign-in lock (`users.failed_count`) and
-- the console's current-password lock (`users.reauth_*`): a wrong number never moves either.
-- Times are Unix seconds. Deleting the account deletes the device.
CREATE TABLE IF NOT EXISTS two_factor_devices (
    user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    device_hash TEXT NOT NULL,
    name TEXT NOT NULL,
    failed_count INTEGER NOT NULL DEFAULT 0,
    locked_until INTEGER,
    registered_at INTEGER NOT NULL,
    last_used_at INTEGER
);

-- One short-lived challenge. `user_id` is NULL for a decoy that open recovery pages receive for
-- input that matches no usable account, so every answer looks alike (ADR-0049 decision 7). The
-- number and the web secret are stored only as keyed hashes; the plain values exist in the answer
-- to the page that asked. `summary_fields` lists the names of the fields a change would touch,
-- never their values. Rows are swept ten minutes after `expires_at`; they are not notifications.
CREATE TABLE IF NOT EXISTS two_factor_challenges (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
    method TEXT NOT NULL DEFAULT 'app',
    purpose TEXT NOT NULL,
    summary_fields TEXT,
    code_hmac TEXT NOT NULL,
    secret_hash TEXT NOT NULL,
    action_digest TEXT,
    status TEXT NOT NULL DEFAULT 'PENDING',
    wrong_count INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    approved_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_two_factor_challenges_user
    ON two_factor_challenges(user_id, created_at);
CREATE INDEX IF NOT EXISTS idx_two_factor_challenges_expires
    ON two_factor_challenges(expires_at);
