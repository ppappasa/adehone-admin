# ADR-0030: Give every console account an account page with a fixed-list avatar and its own activity stream

**Date**: 2026-12-14
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #62)

## Context

Issue #62 asks for `설정 > 계정`: the signed-in account's profile (avatar, name, email, phone, password change), its granted permissions and groups, and a list of what it has done, newest first, ten at a time. Before it, a console account could not see its own email or phone number (the console shows them masked, and only through an audited reveal for other accounts), had no avatar, and could not read its own audit entries: `GET /admin/api/audit-logs` is limited to `SystemAdmin` and `Auditor`. Groups do not exist yet (architecture D20).

## Decision

1. **One account page for every console account**, deputies included, at the top of the settings menu. The entry page stays `콘솔 표시`.
2. **Own details in full, editable with the current password.** `GET /admin/api/auth/account` returns the account holder's name, department, email and phone in full without an audit entry, as the app's `/me` does (ADR-0026). The account holder changes them, and the department, in a dialog with `PATCH /admin/api/auth/account`, which needs the current password (checked like `reauth`, not counted toward the login lock) and the signup rules for each value; email and phone are sealed again as a pair, `users.version` is bumped so a concurrent administrator edit is refused, and `admin.account.update` records which fields changed, never their values (owner's request, 2026-12-14, issue #74). Groups are returned as an empty list until D20.
3. **Avatar: a fixed list of IDs, drawn by the console.** `initial` (the login ID's first character) or `face-01` to `face-11`. The server stores only the ID (`users.avatar`, migration 0026), validates it against the list and audits each change (`admin.avatar.update`) in the same transaction. No image is uploaded, stored or loaded, so there is nothing to scan, resize or serve and the CSP stays as it is. Like `console_idle_minutes`, it is the account holder's preference and does not bump `users.version`.
4. **Activity: the account's own audit entries through a new endpoint.** `GET /admin/api/auth/activity?cursor=` reads `audit_logs` where the actor is the caller, ten per page with the `(created_at, id)` cursor. It is open to every console account because it can only return the caller's own rows, and it returns no `metadata` as such, which can name other accounts. Each entry carries `details` from an allowlist per action: the names (not values) of changed profile fields, the before and after of the account's own avatar and idle timeout, the number of sessions a password change ended, and the reason the account typed (cut at 500 characters). The console shows them under the entry from the start, with no fold or unfold. The target is shown by its current login ID or skill name when it still exists. `GET /admin/api/audit-logs` is unchanged and still limited to `SystemAdmin` and `Auditor`.
5. **Password change moves into a dialog** opened from the account page; the settings menu item is removed (amends ADR-0024).

## Alternatives Considered

### Alternative 1: Let every role call `/audit-logs?actor=<me>`
- **Pros**: No new endpoint.
- **Cons**: Opening the whole audit log to every role is the opposite of its permission; the page size is 50 and it returns metadata.
- **Why not**: A separate, self-only endpoint keeps the audit log's boundary.

### Alternative 2: Uploaded avatar images
- **Pros**: Personal.
- **Cons**: Image storage, size and type limits, scanning and serving, and a way to show another person's image to the wrong audience.
- **Why not**: Not asked for, and a fixed list needs none of it.

### Alternative 3: Show email and phone masked, with a reveal
- **Pros**: Guards against a look over the shoulder.
- **Cons**: The account holder sees what they typed themselves.
- **Why not**: The owner chose to show them in full (2026-12-14), as the app's `/me` already does.

### Alternative 4: Edit the details without asking for the password
- **Pros**: Fewer steps.
- **Cons**: Anyone at an unattended console could replace the contact details used for the account.
- **Why not**: The owner asked for the current password on every edit.

## Consequences

### Positive
- Every account can see its own details, permissions and history without an administrator.
- No new data beyond one short column; no change to who may read the audit log.

### Negative
- The console must word each audit action (`account.actions` in `i18n.ts`); an action without words shows as `기타 작업`.
- One more fixed list the server and the console must keep the same (`AVATAR_IDS` and `face-01`–`face-11`).

### Risks
- A new audit action added without a console label is shown generically until a label is added.
