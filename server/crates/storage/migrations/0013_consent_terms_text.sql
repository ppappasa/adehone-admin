-- Each terms agreement keeps a copy of the terms text the user agreed to, so an administrator can
-- read it after the terms change. The server settings hold only the current text.
--
-- Agreements recorded before this migration have no copy. Those that name the terms version in
-- force now are filled with its current text; the others stay empty and the console says that the
-- text was not kept.

ALTER TABLE user_consents ADD COLUMN terms_text TEXT;

UPDATE user_consents
SET terms_text = (
    SELECT json_extract(value_json, '$.termsText') FROM policies WHERE key = 'server_settings'
)
WHERE terms_version = (
    SELECT json_extract(value_json, '$.termsVersion') FROM policies WHERE key = 'server_settings'
);

-- Without saved settings the server uses its built-in terms (`load_settings`).
UPDATE user_consents
SET terms_text = '사내 개발 도구 사용 및 보안 정책 준수에 동의합니다.'
WHERE terms_text IS NULL
  AND terms_version = '2026-12-v1'
  AND NOT EXISTS (SELECT 1 FROM policies WHERE key = 'server_settings');
