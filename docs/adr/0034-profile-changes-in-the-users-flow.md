# ADR-0034: Show changes to an account's own details in the user's flow, as field names read from the audit log

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #74)

Follows [ADR-0030](0030-account-page-avatar-activity.md) decision 2 and [ADR-0032](0032-own-details-change-console-only.md).

## Context

An account holder changes their own name, email, phone number and department at the console (ADR-0030), and an administrator can change them through `PATCH /admin/api/users/{id}`. Both write an audit entry (`admin.account.update`, `user.update`) that names the changed fields and never their values. The user's flow in the detail panel is built from `user_status_history`, `user_skill_access_history` and `user_deletion_requests`, so a change did not appear there, only in the audit log and the holder's own activity list. An administrator looking at the user could see that a value differed from the signup submission, but not when, by whom or which. This matters most for the contact details: administrators use them to reach the user and to hand over a temporary password (ADR-0026), so a changed number or address is something they should be able to notice.

## Decision

1. **The detail response carries `profileChanges`.** `GET /admin/api/approvals/history/user/{id}` returns, besides `entries`, a list of `{id, createdAt, fields[], actorId?, actorLoginId?, actorName?}`, oldest first. `fields` are `name`, `email`, `phone`, `department`: the names only, never a value. It is read from `audit_logs` (target type `user`, action `admin.account.update` or `user.update`, result `SUCCESS`) and omitted when empty. The skill flow has none.
2. **They are not decisions.** `entries` stays what it was and no new approval action exists, so the history list, its filters and counts, the pairing of a submission with its decision and the amount of history an administrator deletes do not change. The console draws them among the steps by time with the plain label `정보 변경` (`Details changed`), the changed field names and who changed them, in the neutral color.
3. **The folded flow keeps showing the latest decision.** A change never takes its place; the toggle counts every step, changes included. With no decision left, the latest change shows.
4. **Who may read it is who may read the flow.** The list names no value, so it adds nothing beyond that the details changed.
5. **It stays when the history is deleted by hand.** `audit_logs` is never deleted (ADR-0008), so a `SystemAdmin` deleting a user's decision history leaves these entries, as it leaves the audit log.
6. **An administrator's edit is as accurate as what the API was given.** `user.update` records which fields the request carried, not whether the value differed; the console has no screen for it yet. The holder's own change records only fields that actually changed.

## Alternatives Considered

### Alternative 1: Add a `PROFILE_UPDATED` decision action to `entries`
- **Pros**: No new field; the list and the filters could include it.
- **Cons**: It would become the latest step and replace the approval on a folded flow, count as history to delete although it lives in `audit_logs`, and need a filter label and style for something that is not a decision.
- **Why not**: A separate list keeps the decision flow exactly as it was.

### Alternative 2: A new history table for the changes
- **Pros**: Deleting history could remove them with the rest.
- **Cons**: The same fact stored twice, and the retention rules would have to agree on two copies.
- **Why not**: The audit log already holds it and is never deleted.

### Alternative 3: Show only changes to the email and the phone number
- **Pros**: Smaller; it is the contact change that is a warning sign.
- **Cons**: Two kinds of change shown, two hidden; the rule to explain is longer than the list.
- **Why not**: Showing every field by name costs nothing more and treats them alike.

## Consequences

### Positive
- An administrator sees in the user's own panel when the contact details or the name changed, who changed them and which, without opening the audit log.
- No change to decision history, its filters, its deletion or its counts.

### Negative
- A flow can hold steps from two stores. Deleting the decision history leaves the changes in it.
- The flow's actor shows the account's current name, as for every step, so an own name change shows under the new name.

### Risks
- A new `audit_logs` action for changing details must be added to `load_profile_changes` or it is missing from the flow.
