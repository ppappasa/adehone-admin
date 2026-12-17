# ADR-0036: Set approval-record and notification retention periods separately

**Date**: 2026-12-15
**Status**: accepted. Supplements [ADR-0008](0008-retention-and-decision-history-deletion.md) (one period becomes two) and [ADR-0019](0019-notification-inbox-with-polling.md) (the fixed notification periods become settings).
**Deciders**: Synapse Lab Console project owner and design (`docs/user-approval.md` §9, issue #71)

## Context

The data retention screen had one `자동 삭제` switch and one retention period. Its help text also described the notification rule (read 30 days, unread 90 days), so notifications looked like they depended on the switch and the period. They did not: notifications are always deleted, on periods fixed in code (ADR-0019). Signups carry an email address and a phone number (ADR-0026) and are best kept short, while rejected skill history may be worth keeping longer.

## Decision

- The screen has two areas. **Approval records** holds the `자동 삭제` switch and two periods: user approval (signups, account deletion requests) and skill approval (skill versions, skill deletion requests). **User notifications (always applied)** holds two periods, read and unread, and no switch.
- The switch stays single and gates only approval records. Notifications are deleted whatever it says.
- The settings carry `userApprovalRetentionDays`, `skillApprovalRetentionDays`, `readNotificationRetentionDays` and `unreadNotificationRetentionDays`, defaults 90, 90, 30 and 90. Every one is a whole number from 1 to 365; the old limit of 3650 days for approval records is lowered to match.
- Settings are stored as JSON, so there is no database migration. When read, the old single `retentionDays` is copied to both approval periods, the notification periods take the old fixed values, and a copied value above 365 is held to 365. Behaviour after the upgrade is the same as before, except for that cap.
- Shortening any period, or turning the switch on, opens a confirmation that names what the next pass deletes. A shorter approval period asks only while the switch is on; a shorter notification period always asks, because notifications are deleted regardless.
- The audit entries `approval_history.auto_delete` (`retentionDays`) and `notification.auto_delete` (`readDays`, `unreadDays`) record the period that applied.

## Alternatives Considered

### Alternative 1: Split the area only and keep one period
- **Pros**: Smallest change.
- **Cons**: A signup and a rejected skill still share one retention.
- **Why not**: Personal data in signups and skill history have different reasons to be kept.

### Alternative 2: Show the notification periods as fixed values
- **Pros**: No new settings, ADR-0019 untouched.
- **Cons**: Operators cannot tune them.
- **Why not**: The project owner chose to make them configurable.

### Alternative 3: Give notifications their own switch
- **Pros**: Operators could keep them.
- **Cons**: Without deletion they pile up with every user.
- **Why not**: There is no case for keeping them forever.

## Consequences

### Positive
- The screen no longer suggests that notifications follow the switch.
- Operators can keep signup data short and skill history longer.

### Negative
- Four setting fields instead of two; the settings API contract changed (`retentionDays` removed).
- Approval records saved with a period over 365 days are deleted sooner after upgrade.

### Risks
- A very short notification period removes messages before users read them. Mitigation: the minimum is one day, the confirmation names what goes, and every change is audited.
