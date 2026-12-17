# ADR-0023: Let each account choose its console idle timeout, and sign out unused consoles on their own

**Date**: 2026-12-10
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #41)

Amends [ADR-0003](0003-opaque-sessions-and-ed25519-lease.md) decision 3, which fixed the admin console idle timeout at 30 minutes.

## Context

The admin console signs out a session after 30 minutes without a request. The limit was a constant. Issue #41 asks for a setting with the presets 15 minutes, 30 minutes, 1 hour, 3 hours and 6 hours, and asks whether "no limit" should also be offered.

The owner meant the setting as a preference of each person who signs in to the console, and the reason for it as signing out a console nobody is using. A first draft made it a server setting of the system administrator; the owner corrected that once its effect on other administrators was clear. The owner also plans to let regular users sign in to the console with their own menus later, so the setting belongs to the account, not to an administrator role.

Two gaps showed up while designing it. The console only learned of an expired session when a request failed: the 60-second pending-count poll (which never extends the session, ADR-0007) noticed it up to a minute late, and an Auditor, who does not poll, kept an expired screen until the next click. And only requests counted as use, so an administrator typing a long reason or reading a page could be signed out while working.

## Decision

1. **Each account chooses.** `users.console_idle_minutes` holds the idle timeout of the account's console sessions: exactly 15, 30, 60, 180 or 360, default 30 (migration 0021 gives every existing account 30). The signed-in account changes its own value with `PUT /admin/api/auth/idle-timeout {idleMinutes}`, from `설정 > 로그인 세션`, which every console account sees, deputies included. Each change is audited as `admin.idle_timeout.update` with the old and new value. It is the holder's preference, so it does not bump the account's `version`, which guards administrators' edits. Nobody changes another account's value.
2. **No "no limit".** The longest choice is 6 hours.
3. **A change reaches the account's own sessions only.** The session that makes the change restarts with the new timeout; the account's other sessions (other browsers or computers) are cut to it if they would outlive it, in the same transaction, or take a longer one at their next use. Other accounts are not affected.
4. **Use is any interaction with a shown console tab.** The console treats pointer movement, clicks, keys, wheel, scrolling and touch in a visible tab as use. It extends the session with `POST /admin/api/auth/session/extend` at once on the first use and, for further use within the same minute, once more at the end of that minute, so at most one request a minute and the last use is never lost. Any other request (other than the passive checks) also extends the session, as before.
5. **The console signs itself out.** It reads the time left from `GET /admin/api/auth/session`, which does not count as use, and asks again when that time is up, or after five minutes at the latest, so a session cut in another browser or ended by an administrator does not stay on screen. Only when the server answers `401` does it return to the login screen, which then says only that the session timed out ("세션 만료 시간이 초과되었습니다."), without the account's timeout, which the next person at the screen need not learn. A session another tab or an ordinary request kept alive is not signed out. Returning to a hidden tab also asks, since a sleeping computer delays timers. There is no warning before the sign-out.
6. The cookie still carries no lifetime of its own; the server alone decides expiry.

## Alternatives Considered

### Alternative 1: A server-wide setting of the system administrator
- **Pros**: One rule for the whole console; an operator can enforce a short timeout.
- **Cons**: One person's choice changes every other administrator's sessions, including ones already open. It is not what the owner meant.
- **Why not**: Both designs cap the timeout at 6 hours, so letting each account choose is no looser at worst, and one careless choice affects only its own sessions. If a mandatory maximum is ever needed, a system administrator's cap over the personal choice can be added.

### Alternative 2: Offer "no limit"
- **Pros**: No sign-outs for people who keep the console open all day.
- **Cons**: The console can view plaintext skill content, approve, delete accounts and change roles. A computer left unlocked would stay signed in indefinitely, and the rule that polling never keeps a session alive (ADR-0007) would lose its point. Sessions would also never expire on the server.
- **Why not**: Because the timeout is idle time, even 6 hours never signs out someone who is working; "no limit" only helps an unattended console.

### Alternative 3: Bank-style countdown (requests and an `Extend` button only)
- **Pros**: Strict; common in Korean internet banking, usually with a visible countdown and a warning before sign-out.
- **Cons**: Typing a long reason or reading a decision history does not count as use, so working administrators get signed out; it needs a countdown and a button in the console header.
- **Why not**: The owner defined use as working on the screen. Banking sites protect public terminals and payments, a different threat than an internal console.

### Alternative 4: Keep the preference in the browser
- **Pros**: No schema change.
- **Cons**: The server decides expiry and could not read it; each browser would need its own choice.
- **Why not**: The server enforces the timeout, so it must hold the value.

### Alternative 5: Sign out locally when the browser's own timer runs out
- **Pros**: No status endpoint.
- **Cons**: Another tab, or an ordinary request this tab did not track, may have kept the shared session alive; signing out would end it for every tab. The browser's clock may also differ from the server's.
- **Why not**: The server holds the truth, so the console asks it, and the time left is relative so clock differences do not matter.

## Consequences

### Positive
- Each person picks a timeout that suits how they work, without affecting anybody else.
- An unused console returns to the login screen on time for every role, and says why.
- People are not signed out while typing or reading.
- The value belongs to the account, so it also serves regular users once they can sign in to the console.

### Negative
- No operator-wide rule: a system administrator cannot force a shorter timeout on others.
- While active, the console sends at most one extension request a minute, and an idle console one check every five minutes.

### Risks
- Moving the mouse by accident keeps a session alive. Mitigation: only in a shown tab, and the server still enforces the account's limit.
- A computer asleep past the limit shows the old screen until it wakes. Mitigation: returning to the tab asks the server, and any request then gets `401`.
