-- Wrong current passwords at the console's own password checks (issue #74).
--
-- Changing one's own details, changing one's own password and `reauth` all ask for the current
-- password of the signed-in account. They share one count of wrong answers, kept apart from
-- `failed_count` and `locked_until`, which belong to the app's login lock: counting console
-- answers there would lock the holder out of the linked client (ADR-0024). The fifth wrong
-- answer in a row sets `reauth_locked_until` (Unix seconds as text, like `locked_until`) and the
-- three checks answer `429 too_many_attempts` until then. A correct answer, a password change
-- and an administrator's password reset clear both columns. Sessions are not ended by the lock.
ALTER TABLE users ADD COLUMN reauth_failed_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN reauth_locked_until TEXT;
