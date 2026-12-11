-- Email and phone number the applicant gives at signup and resubmission (issue #42, ADR-0026).
--
-- * contact_sealed: the email and phone together, encrypted at rest. A JSON envelope
--   `{wrappedKey, ciphertextB64}`: a fresh AES-256-GCM key per value, wrapped by the master key,
--   with the row's identity as associated data so a value cannot be moved to another row. The
--   plaintext never reaches the database, its backups or the logs.
--
-- Both are required for new signups and resubmissions. Accounts that signed up before this
-- migration and accounts made with `bootstrap-admin` have none (NULL); an administrator can fill
-- them in. Deleting the account clears them with the other personal data, and
-- `signup_applications` keeps them with each submission like the name, department and purpose
-- (ADR-0016). Submissions recorded before this migration have none.
ALTER TABLE users ADD COLUMN contact_sealed TEXT;
ALTER TABLE signup_applications ADD COLUMN contact_sealed TEXT;
