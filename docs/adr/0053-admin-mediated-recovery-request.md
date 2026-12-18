# ADR-0053: A forgotten password or login ID is asked of an administrator from the open page, filed after the answer, and decided only by those who may reset passwords

**Date**: 2026-12-18
**Status**: proposed
**Deciders**: Synapse Lab Console project owner (issue #83, follow-up of [ADR-0044](0044-open-account-pages-and-recovery.md) decision 6)

Fills in the parts of [ADR-0044](0044-open-account-pages-and-recovery.md) decision 6 that it left to the build: who matches, who decides, what the person is told, and how the answer is kept from showing whether an account exists. It does not change that decision's shape (one "received" answer, a request only for a matching approved account, one open request per account, an administrator hands the result over).

## Context

The two recovery pages answer a person who forgot a password or a login ID. [ADR-0049](0049-app-number-matching-second-factor.md) gave them a way through the linked client; mail and text codes come later. Every installation needs the way that depends on nothing else: asking an administrator. The person is **not signed in**, so whatever they type proves nothing about who they are, and the request reaches administrators who can change an account's password. The decisions below keep the open endpoint from answering questions about accounts, and keep the queue from becoming a way into someone else's account.

## Decision

1. **Two open endpoints, always on, with their own limits.** `POST /v1/synapse-lab/recovery/password/admin-request` (`{loginId, name}`) and `/recovery/login-id/admin-request` (`{name, department?}`). They are not behind the method switch of [ADR-0049](0049-app-number-matching-second-factor.md): the fallback must work when the app method is off. They are counted apart from the number-match endpoints (`Entry::PasswordRecoveryAdmin`, `LoginIdRecoveryAdmin`, the same table values as [ADR-0052](0052-open-entrance-limits.md): 5 per hour per address, 3 per day per login ID or name, 200 per day overall), so a person who used up the app route can still reach an administrator, and the check is the first thing the handler does.
2. **A request is filed only for one usable account.** The account is `ACTIVE`, holds no administrator role (an administrator is helped by another system administrator directly, as with the number match) and has no open request. A password request matches on login ID (any case) and the exact name. A login ID request matches on the exact name and, when given, the exact department, and needs **exactly one** match: with two, nobody can tell which person is asking. Nothing typed is stored: the row holds the account, the kind and the times.
3. **One answer, sent before anything is filed.** Every well-formed request gets `202 {"received": true}`, after validation and the limit and before the lookup's result is acted on; the request is then filed in a task of its own. The response time therefore cannot tell whether an account matched or an insert was ignored. If filing fails the only trace is a warning in the server log (the person was told "received"; they may ask again). Tests wait for the filing with `AppState::wait_recovery_requests_filed`.
4. **One open request per account, of either kind**, kept by a unique index on pending rows. A second request, or one of the other kind, is ignored without a trace. A decided request frees the slot.
5. **Only those who may reset a password decide.** `SystemAdmin` and `UserAdmin`. A user deputy ([ADR-0009](0009-deputy-approvers.md)) does not: approving a password request hands out a credential for the account, which is more than the approvals a deputy was given. The queue entry kind is `RECOVERY` and the summary field `pendingRecoveryRequests` is present only for those roles. The usual guards apply: nobody decides their own request, and an account that is a group leader or holds a deputy appointment is decided by a `SystemAdmin` only (`account_is_protected`, the rule of the direct reset).
6. **Approving is the administrator's reset, in the same transaction.** A password request runs the shared reset (temporary password for 24 hours, change forced, lockouts cleared, every app and console session ended) and returns the temporary password **once, to the approver**, with `no-store`; it needs a recent re-authentication. A login ID request returns the ID once, to the approver, and changes nothing. The server never sends either to the person: the approver hands it over after confirming who is asking outside the system, which the detail screen says before the button. Rejecting needs a reason and changes nothing. The account is checked again at approval; one that is no longer active or has since received an administrator role gets `409 recovery_request_closed`.
7. **Recorded without values.** Filing writes `user.recovery_requested` with no actor (nobody signed in) and `{kind, requestId}`. A decision writes `user.recovery_request_approved` or `_rejected` with `{kind, requestId, reason}`; a password approval also writes the ordinary `user.password_reset` (`via: recovery_request`) so that every reset is in one place. No audit row holds a login ID, a name, a department or a password. The account's flow gets `PASSWORD_RECOVERY_*` and `LOGIN_ID_RECOVERY_*` steps; the opening step has no actor.
8. **The person is not told the outcome by the server.** The page says the request was received and that an administrator hands over the result; a rejection is not shown anywhere the requester could read, because they are not signed in. Retention treats these rows like the other requests (rejected and withdrawn ones expire; approved ones stay), and a deleted account withdraws its open request.

## Alternatives Considered

### Alternative 1: Store what was typed so the administrator can compare
- **Pros**: The approver sees the name and department the person gave.
- **Cons**: Open text from a stranger would sit in the database and in the queue; a match was already required, so the typed values add nothing the account does not show.
- **Why not**: Store nothing the person typed.

### Alternative 2: Create a request for every matching account of a login ID request
- **Pros**: People who share a name could still ask.
- **Cons**: One stranger's request would put several colleagues' accounts into the queue, and the page cannot tell which one the person means.
- **Why not**: Exactly one match. Someone who shares a name with a colleague asks the administrator directly, as the page already says.

### Alternative 3: Let deputies decide
- **Pros**: The queue is served when no administrator is there.
- **Cons**: A deputy would obtain a temporary password for any ordinary account.
- **Why not**: Deputies were given approvals, not credentials ([ADR-0009](0009-deputy-approvers.md)).

### Alternative 4: File inside the request and make the other path take the same time
- **Pros**: No background task.
- **Cons**: The two paths differ in a commit to disk; padding that is fragile.
- **Why not**: Answer first, file after.

## Consequences

### Positive
- Every installation has a recovery that needs no mail, no client and no second factor.
- Nothing about the open endpoint distinguishes an existing account from a missing one, in the answer, the timing, the limit or the audit log.
- A deputy cannot be turned into a way into another account.

### Negative
- A request lost between the answer and the filing (a crash in those milliseconds, or a database error) is never seen; the person waits and may ask again.
- A person who shares a name with a colleague cannot use the login ID request.
- The result is handed over by a person, so recovery is as slow as the administrators are.

### Risks
- A stranger can file a request for someone else's account. It changes nothing until an administrator approves after confirming the person, the open-request rule keeps it to one per account, and the limits bound the rest.
- Approvers who skip the outside confirmation hand an account to an impostor; the screen says so, and the reset is audited with the approver's name.
