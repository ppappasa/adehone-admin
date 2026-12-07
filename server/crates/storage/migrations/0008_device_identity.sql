-- Devices are identified by (user, name, os), not by a client-held key (docs/adr/0012-device-identity-without-public-key.md).
-- public_key_b64 stays so existing rows keep their data; new devices store an empty string.

DROP INDEX IF EXISTS idx_devices_user_pubkey;
CREATE INDEX IF NOT EXISTS idx_devices_user_name_os ON devices(user_id, name, os);
