# ADR-0024: Let every console account change its own password, ending its other sessions

**Date**: 2026-12-11
**Status**: accepted (decision 1 and the empty-fields part of decision 4 amended by [ADR-0030](0030-account-page-avatar-activity.md))
**Deciders**: Synapse Lab Console project owner (issue #45)

## Context

Issue #45 asks for a password change menu in the console settings. Before it, a console account could change its password only through the app API (`POST /v1/synapse-lab/auth/password`) or have another administrator reset it. The console has one password per account, shared with the app sign-in.

ADR-0010 says the console announces failures only and shows success by reloading what the server confirmed. A password has no visible value to reload. A first version showed the last change time as that value; the owner removed it from the screen on 2026-12-11 and asked to keep the records.

## Decision

1. **Every console account changes its own password** from `설정 > 비밀번호 변경`, deputies included, with `POST /admin/api/auth/password {currentPassword, newPassword}` (CSRF required). Nobody changes another account's password here; resets stay in the user detail.
2. **Same password, same policy as the app.** 10–128 characters, no login ID, no common password, different from the current one. The confirmation is compared on screen and never sent. The current password is always typed: its field turns off autocomplete, stays read-only until focused and is marked for password managers to skip, so the browser does not fill in the password saved at sign-in and a person at an unattended console cannot change it (owner's request, 2026-12-11). A successful change also clears a forced-change flag, an expired temporary password and the login lock count, as the app's change does.
3. **Other sessions end.** The console session that made the change stays. The account's other console sessions and all its app sessions end in the same transaction, which also writes the `admin.password_change` audit record with the number of each ended. Other accounts are not affected.
4. **No success message and no last change time on screen; the records stay.** The fields empty and every eye button hides its field again after a confirmed change. Each change stays in `audit_logs` (`admin.password_change`, `auth.password_change` from the app), and `users.password_changed_at` (migration 0022) keeps when the account holder last changed the password, through the console or the app; a reset by an administrator does not set it, and deleting the account clears it. `GET /admin/api/auth/password` and the change's response return it, but the console does not show it.
5. **A wrong current password is answered like `reauth`.** It returns `401 invalid_credentials` and is not counted toward the app's login lock, which the console login does not use either. The change applies only over the password that was verified, so of two concurrent changes the second is refused.

## Amendment (2026-12-14, issue #62)

The form moved from its own `설정 > 비밀번호 변경` menu item into a dialog opened from `설정 > 계정`; the menu item is gone. The dialog closes when the server confirmed the change, and its fields are empty the next time it opens. The endpoint, policy, session handling and records are unchanged.

## Amendment (2026-12-15, issue #74)

A wrong current password is still answered with `401 invalid_credentials` and still not counted toward the app's login lock, but five in a row now lock this check, `reauth` and the own details change for 15 minutes ([ADR-0033](0033-console-current-password-lock.md)). Sessions are not ended by the lock.

## Alternatives Considered

### Alternative 1: Show the last change time as `마지막 변경`
- **Pros**: A value the server kept shows the change happened, without success wording.
- **Cons**: One more line on the page that the owner found unnecessary.
- **Why not**: Built first, then removed from the screen by the owner (2026-12-11); the stored time and the audit records stay.

### Alternative 2: Show a success message on this page only
- **Pros**: Plain words; no new column.
- **Cons**: An exception to ADR-0010 that other pages would then ask for.
- **Why not**: Not asked for; the fields emptying is the only change on screen.

### Alternative 3: Keep the other sessions, or end only console sessions
- **Pros**: Changing the password does not interrupt work in other browsers or in the app.
- **Cons**: Someone who learned the old password and signed in keeps the session.
- **Why not**: The owner chose to end every other session, as the app's change does.

### Alternative 4: Count wrong current passwords toward the login lock
- **Pros**: Matches the app's change (TEST-AUTH-015).
- **Cons**: The lock guards the app sign-in only; the console login and `reauth` ignore it, so a mistyped password in the console would lock the account's app sign-in without protecting the console.
- **Why not**: Kept consistent with `reauth`. Superseded in part by [ADR-0033](0033-console-current-password-lock.md): the console now counts these answers itself, in a lock apart from the app's.

## Consequences

### Positive
- Administrators and deputies can change their password without the app or another administrator.
- A changed password signs out everyone holding the old one.
- Every change stays in the audit log and the last change time is kept, though the page shows neither.

### Negative
- Only the emptied fields show that a change went through.
- One new column, and the app's password change now writes it too.
- Changing the password in the console signs the account out of the app.

### Risks
- A stolen console session can try current passwords without a lock, as it already can through `reauth`.
