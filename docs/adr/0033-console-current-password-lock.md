# ADR-0033: Lock the console's current-password checks for 15 minutes after five wrong answers in a row

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #74)

Revisits the "to be revisited" note of [ADR-0024](0024-console-own-password-change.md) alternative 4 and amends its decision 5.

## Context

Three console endpoints ask the signed-in account for its current password: `POST /admin/api/auth/reauth`, `POST /admin/api/auth/password` and, since ADR-0030, `PATCH /admin/api/auth/account`. A wrong answer was a plain `401 invalid_credentials` that nothing counted, because the app's login lock (`failed_count`, `locked_until`) guards only the app sign-in and counting console answers there would lock the holder out of the linked client (ADR-0024). Whoever holds a console session and its CSRF token could therefore guess the current password without limit, and a correct guess opens the password change and the contact details. The console login has no lock either. Issue #74 asked how often the password may be guessed wrong.

## Decision

1. **Five wrong current passwords in a row lock the three checks for 15 minutes.** `reauth`, the own password change and the own details change share one count per account, `users.reauth_failed_count`, with the lock in `users.reauth_locked_until` (migration 0027). It is apart from the app's login lock: a wrong answer at the console never touches `failed_count`, so the holder's app sign-in is not locked by it, and the app's lock does not count here.
2. **Locked means `429 too_many_attempts` with `Retry-After`, even for the right password.** The answer that reaches the limit is itself the `429`. The answer carries `details.retryAfterSeconds`, the time left. Only these three checks are refused; the console session, every other request, the console login and other accounts are unaffected.
3. **No session is ended.** The lock does not sign the holder out of the console or the linked client, so a mistyped password never costs the holder their work. A person who only holds a stolen session still cannot get the password from it.
4. **A right answer, a password change, an administrator's password reset or the time running out clears it.** The first wrong answer after a lock has run out counts as one. The count is raised in the database, so parallel guesses are all counted. The password check itself runs outside any transaction.
5. **Each wrong answer is audited** as `admin.password_check` with result `FAILURE` and the number of wrong answers in a row and whether it locked, never the password. The account's own activity list shows it as `비밀번호 확인 실패`.
6. **A refusal counts the tries.** The `401 invalid_credentials` of a wrong answer and the `429 too_many_attempts` carry `details.failedAttempts` (which wrong answer in a row, the limit at the lock) and `details.maxAttempts` (5); the `429` also carries `retryAfterSeconds`. A holder sees `2/5` and knows how many tries are left.
7. **The two forms that take the password show the refusal in the dialog.** The password change and the details change write a wrong or locked current password in red under their fields, above the buttons, with the count (`현재 비밀번호가 올바르지 않습니다. 다시 입력해 주세요. (2/5)`) or, locked, the minutes left and that the sign-in stays. It goes away when the current password is typed again. It is not repeated in the failure notice at the top of the page (ADR-0010); every other refusal, such as a rule the new value breaks, still is. Every other place that re-asks the password shows the generic `too_many_attempts` text, in minutes.

8. **The buttons that would ask for the password are switched off while it is locked.** `GET /admin/api/auth/account` carries `passwordCheckLockedSeconds`, the seconds left, when there is a lock. On `설정 > 계정` the profile-edit and password-change buttons are then `aria-disabled` and dimmed (not `disabled`, so the pointer and the keyboard still reach them), pressing them does nothing, and hovering or focusing one opens a small tip with the reason and the minutes left. A `429` inside a dialog does the same to both buttons and switches that dialog's save button off. The buttons come back on by themselves when the time is up. The other places that re-ask the password (approvals, deletions) are not switched off; they answer with the `429` text when tried.

## Alternatives Considered

### Alternative 1: Count the answers in the app's login lock
- **Pros**: One count and one lock; no migration.
- **Cons**: Five typing mistakes in the console would lock the same account's app sign-in without protecting the console.
- **Why not**: The reason ADR-0024 kept them apart still holds.

### Alternative 2: Lock and end the account's sessions
- **Pros**: A stolen session stops working at once.
- **Cons**: A holder who mistypes five times is signed out of the console and the linked client.
- **Why not**: The owner chose to lock only (2026-12-15). A thief with only a session cannot get past the lock, and the audit records show the guesses.

### Alternative 3: Lock the console login too
- **Pros**: Guarding the password at its source.
- **Cons**: Anyone could lock an administrator out by guessing wrongly, including the last `SystemAdmin`, whom nobody else can unlock.
- **Why not**: Out of scope for this issue and a larger decision; the console login stays without a lock.

### Alternative 4: Count per session
- **Pros**: A second session of the same account is not blocked by the first.
- **Cons**: A new session or a second one resets the guesses.
- **Why not**: The password belongs to the account, so the count does too.

### Alternative 5: Let the buttons open the dialogs and refuse only on saving
- **Pros**: No new field; one place says it.
- **Cons**: The holder fills in a form that cannot be sent.
- **Why not**: The owner asked for the buttons to be off with the reason on hover (2026-12-15).

## Consequences

### Positive
- Guessing the current password at the console is limited to five tries per 15 minutes and every wrong try leaves a trace.
- The shared helper (`password_check::verify_current_password`) makes any later current-password check inherit the limit.

### Negative
- A holder who mistypes five times cannot change their details or password, or confirm a destructive action, for up to 15 minutes. They can still use the rest of the console.
- An account that someone else keeps guessing against is locked for these three actions for as long as the guessing goes on.
- One more migration and two more `users` columns.

### Risks
- The console login still has no lock, so the password itself can be guessed there; a lock on it is a separate decision (alternative 3).
- The `429` shows that a lock exists, which tells someone holding a session that the guesses are being counted. The audit log, not secrecy, is the protection.
