# ADR-0019: Provide notifications as a per-user inbox that clients poll

**Date**: 2026-12-09
**Status**: accepted. [ADR-0036](0036-separate-retention-periods.md) turns the fixed notification periods into settings.
**Deciders**: Synapse Lab Console project owner and design (`docs/skill-registry-design.md` §5.10, §7)

## Context

Users must learn the outcome of their requests (approval, rejection, deletion), and administrators want to pass instructions to users. The server has no push channel or mail transport. The client already calls `session/status` about every 60 seconds.

## Decision

- The server writes a `notifications` row for the recipient in the **same transaction** as the state change. Title and body are plain text built by the server.
- The client reads `GET /notifications` and marks items with `POST /notifications/read`. `POST /session/status` returns `unreadNotifications` as an additive field, so the client sees a badge without an extra request.
- The record is separate from how it is delivered. Push can be added later without changing what the client reads.
- Recipients follow the visibility rules of [ADR-0017](0017-contribution-policy-and-publisher-based-visibility.md): the owner is told of a contribution only after approval.
- Users who installed a skill get no notification for a block, deletion or new version. The client learns these from the batch status API (`POST /skills/status`) so an event does not write one row per installer.
- Notifications are not affected by the skill access flag. Read notifications are deleted after 30 days and unread ones after 90 days. The kind `admin.message` is reserved for administrator instructions; the console screen that sends them is a later design.

## Alternatives Considered

### Alternative 1: Push now (WebSocket or SSE)
- **Pros**: Immediate delivery.
- **Cons**: Connection management, proxy and timeout handling, and reconnect logic on both sides.
- **Why not**: The infrastructure cost is high for the current need; polling is enough.

### Alternative 2: Email
- **Pros**: Reaches users outside the app.
- **Cons**: Needs a mail transport, and the server does not collect addresses.
- **Why not**: Both are missing today.

### Alternative 3: No inbox; clients read the lists they already have
- **Pros**: No new table.
- **Cons**: No read state, and administrator instructions have nowhere to go.
- **Why not**: It cannot carry messages that are not tied to a list item.

### Alternative 4: Notify every installer of a skill event
- **Pros**: One mechanism.
- **Cons**: A popular skill writes one row per installer per event.
- **Why not**: The batch status call answers the same question without the fan-out.

## Consequences

### Positive
- One record per event, written atomically with the change it describes.
- Adding push later does not change the client contract.

### Negative
- Delay up to the polling interval.
- `session/status` does one more read per call to count unread items.

### Risks
- A notification could reveal something the recipient must not see. Mitigation: recipients and wording are fixed per kind in `docs/skill-registry-design.md` §7 and tested.
