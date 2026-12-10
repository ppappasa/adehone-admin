-- Console idle timeout chosen by each account (ADR-0023, issue #41).
--
-- * console_idle_minutes: how long the account's console sessions last without use, one of the
--   presets. Every account starts at the default of 30 minutes. It is a preference of the account
--   holder, so changing it does not bump `version`, which guards administrators' edits.
ALTER TABLE users ADD COLUMN console_idle_minutes INTEGER NOT NULL DEFAULT 30
    CHECK (console_idle_minutes IN (15, 30, 60, 180, 360));
