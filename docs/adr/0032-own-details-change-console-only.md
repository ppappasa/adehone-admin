# ADR-0032: Let console accounts change their own details now, and leave the same change in the linked client for later

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #74)

Settles the questions issue #74 left open after [ADR-0030](0030-account-page-avatar-activity.md) decision 2, which already gave console accounts `PATCH /admin/api/auth/account`.

## Context

Issue #74 asked how an account holder changes their own name, email, phone number and department: directly or through an approval, with or without the password, how the change is recorded, and whether the console and the linked client share one API. ADR-0030 answered the first four for console accounts: the holder changes the details directly with the current password, the values follow the signup rules, duplicates stay allowed, and the audit record `admin.account.update` names the changed fields and never their values. What stayed open is the linked client: `GET /v1/synapse-lab/me` is read-only, so an app user who needs a change asks an administrator, who edits it with `PATCH /admin/api/users/{id}`. The linked client does not exist yet, and nothing in `docs/client-integration-auth.md` asks for a profile screen.

## Decision

1. **Console accounts only, for now.** `PATCH /admin/api/auth/account` is the only way for an account holder to change their own details. `/v1/synapse-lab/me` stays read-only, and an app user keeps asking an administrator. No `PATCH /v1/synapse-lab/me` is added until the linked client has a screen that needs it.
2. **When it is added, it follows the console's rules.** The current password is checked first, the values follow the signup rules, email and phone are sealed again as a pair, `users.version` is bumped, the audit record carries field names only, and a wrong password counts toward the same attempt limit as the console's. Only the authentication differs (Bearer token instead of cookie and CSRF), and the check and update share one implementation. Adding it is a contract change under `be-api-ecc`, not a new decision.
3. **What the change does to sessions is fixed now.** Changing the name, email, phone or department keeps every console and app session. Changing the password ends the account's other console sessions and all its app sessions (ADR-0024), so a linked client signs in again after it. The server answers `401 session_revoked` without a reason, and the client takes the path in `docs/client-integration-auth.md` §8 to its sign-in screen.
4. **A changed name shows everywhere as the current name.** The decision history, user lists and approval screens read `users.name` when they are shown, so they follow a change. Audit entries name the actor by ID and are unaffected, and the copies of signup submissions (ADR-0016) keep the values as they were submitted.

## Amendment (2026-12-15)

[ADR-0035](0035-signup-on-a-server-web-form.md) reduces the linked client to sign-in and links to the server's web pages. Decision 2 is therefore not a plan any more: no `PATCH /v1/synapse-lab/me` is to be added. A user's own details are to be changed on the server's web pages once ordinary users can sign in to them (planned, not designed). Until then an app user asks an administrator, as in decision 1. Decisions 3 and 4 stand.

## Alternatives Considered

### Alternative 1: Add `PATCH /v1/synapse-lab/me` together with the console endpoint
- **Pros**: One change for both callers, nothing to add when the client gets a profile screen.
- **Cons**: An endpoint with no client to use it; its request shape, error codes and screen copy could be fixed before the client needs them and then be wrong. It also adds a second caller to the attempt limit before that limit exists.
- **Why not**: The owner prefers to finish the console side first and add the app endpoint when the client's screen is planned (2026-12-15).

### Alternative 2: Change requests that an administrator approves
- **Pros**: An administrator sees every change before it applies.
- **Cons**: A queue for details the holder already vouches for with their password; a person who changed phone number waits for someone else.
- **Why not**: The owner chose direct change with the current password (ADR-0030), and the audit record shows that a change happened.

### Alternative 3: End the other sessions when email or phone changes
- **Pros**: A stolen session could not keep working after the contact details it was used to change.
- **Cons**: A change of contact details signs the holder out of the linked client for no routine reason.
- **Why not**: The change needs the current password, which a holder of only a stolen session does not have, and the attempt limit makes guessing it slow. Ending sessions stays reserved for the password.

## Consequences

### Positive
- Console accounts can keep their own details current without an administrator, and the linked client's scope stays as the owner planned it.
- The rule for the app endpoint is written down, so adding it later is mechanical.

### Negative
- Until the linked client has a profile screen, an app user's name, contact or department change goes through an administrator.
- The decision history and the signup submission copy can show different names for the same person; the history shows the current one.

### Risks
- A client developer may expect a `PATCH /v1/synapse-lab/me`. The linked-client document states that it does not exist (§7.4).
- Details changed by the holder are not decision steps; they are in the audit log, the holder's own activity list and the `profileChanges` list of the user's flow. They are shown in the user's flow by field name, apart from the decisions ([ADR-0034](0034-profile-changes-in-the-users-flow.md)). The limit on wrong current passwords (five in a row, then a 15-minute lock on the three password-checking console endpoints) is [ADR-0033](0033-console-current-password-lock.md).
