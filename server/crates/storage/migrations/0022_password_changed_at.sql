-- When the account holder last changed their own password (issue #45).
--
-- * password_changed_at: `YYYY-MM-DDTHH:MM:SSZ` of the latest change through
--   `POST /admin/api/auth/password` or `POST /v1/adehone/auth/password`. NULL until the first one.
--   An administrator's password reset sets a temporary password and leaves it alone, and deleting
--   the account clears it with the other credentials. The console shows it under 설정 > 비밀번호 변경.
ALTER TABLE users ADD COLUMN password_changed_at TEXT;
