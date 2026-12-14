-- The avatar an account shows on its own account page (issue #62).
--
-- `initial` is the default: the first character of the login ID. Any other value names one of the
-- fixed faces the server lists (`AVATAR_IDS` in the api crate), which the console draws itself;
-- no image is stored. The column is a preference of the account holder like
-- `console_idle_minutes`: changing it neither bumps `version` nor affects any administrator's edit.
ALTER TABLE users ADD COLUMN avatar TEXT NOT NULL DEFAULT 'initial';
