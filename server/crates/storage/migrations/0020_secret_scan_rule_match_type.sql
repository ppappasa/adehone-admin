-- How a secret scan rule's pattern is read (docs/skill-registry-design.md 5.13, S7).
--
-- * match_type: 'regex' (a regular expression for the linear-time engine) or 'text' (the text as
--   typed, which the server escapes). Every rule before this migration is a built-in regular
--   expression.
-- * case_insensitive: letters match regardless of case. The built-in patterns were written for
--   their exact case, so they keep 0.
ALTER TABLE secret_scan_rules ADD COLUMN match_type TEXT NOT NULL DEFAULT 'regex'
    CHECK (match_type IN ('text', 'regex'));
ALTER TABLE secret_scan_rules ADD COLUMN case_insensitive INTEGER NOT NULL DEFAULT 0
    CHECK (case_insensitive IN (0, 1));
