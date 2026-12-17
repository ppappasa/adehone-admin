# ADR-0010: Announce only failures in the console, and show a running request on its button

**Date**: 2026-12-04
**Status**: accepted
**Deciders**: Synapse Lab Console project owner and design (`docs/design-console.md` §7)

## Context

The console showed success and error banners above the sheet content. They pushed the content down, stayed until another action cleared them, and said little ("설정을 저장했습니다"). A toast version (bottom centre, success leaving after five seconds, sentence wording) was built and reviewed on 2026-12-04, and the owner replaced that requirement before it was committed. A running request was shown by swapping the button label for `처리 중...`, and several one-click buttons could be pressed again before the server answered.

## Decision

The console announces **failures only**, in one banner at the top of the main sheet: a title saying what was not done, then one to three lines giving the reason, what to do, and anything else worth knowing. It stays until its close button is used, and a newer failure replaces it. Success is not announced; the screen reloads what the server confirmed. A temporary password is revealed once in a dialog.

A button whose request is running keeps its label and shows a turning circle in front of it (`BusyButton`, still under reduced motion). Buttons that act on one click lock together while one of them runs.

## Alternatives Considered

### Alternative 1: Toasts for success and failure
- **Pros**: Never moves the content, confirms every action, and can name what changed.
- **Cons**: Adds timing, stacking, and pause rules; floats over parts of the screen.
- **Why not**: The owner reviewed an implementation and asked for failures only, at the top.

### Alternative 2: Keep success and error banners with more specific wording
- **Pros**: Smallest change, and every action is confirmed in words.
- **Cons**: Success keeps moving the content although there is nothing to act on.
- **Why not**: The owner asked for success not to be shown.

### Alternative 3: Clear a failure automatically on the next action or selection
- **Pros**: No stale message stays on screen.
- **Cons**: A reason can disappear before it is read.
- **Why not**: The reader closes the notice after checking it.

### Alternative 4: Replace the button label with `처리 중...`
- **Pros**: Plain words and no motion.
- **Cons**: Hides which action is running, and the label changes briefly on fast answers.
- **Why not**: The owner chose the circle with the unchanged label.

## Consequences

### Positive
- The content moves only when something needs attention.
- A failure says what was not done and what to do, and cannot vanish unread by itself.
- A one-click action cannot be sent twice from the same button.

### Negative
- Success has no words. Every action must refresh what it changed, or it looks as if nothing happened (found with session termination, now reloading the user detail).
- The settings screen has neither a save button nor a success notice; success is the new value kept. (The `저장 중...` hint that used to show while a change was sent was removed on 2026-12-10 by the project owner, together with the "변경하면 바로 적용됩니다." note.)
- Only the newest failure is shown, and the banner still moves the content when it appears.

### Risks
- A new action added without a refresh would seem to do nothing. `docs/design-console.md` §7 states the rule, and `TEST-UI-008` and `TEST-UI-009` cover the existing actions.
- A failed reload after a confirmed change, or a request without an answer, could read as "not done". The notice says the change was applied in the first case and claims no outcome in the second.
- Not every control locks yet: revoke, delete, and role buttons stay usable while a one-click user action runs, and the dialog's top-right close button stays usable while it submits (closing does not cancel the request).
