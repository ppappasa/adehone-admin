-- Stage 1 refinements:
-- - `rejection_reason` on `users` for `403 account_rejected` details.reason
-- - `grace_response_enc` on `app_sessions` for 60s refresh-retry idempotency without storing plaintext tokens

ALTER TABLE users ADD COLUMN rejection_reason TEXT;
ALTER TABLE app_sessions ADD COLUMN grace_response_enc TEXT;
