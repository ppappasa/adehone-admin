# ADR-0043: Make the signup email and phone number optional

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #78)

Amends decision 1 of [ADR-0026](0026-signup-email-and-phone.md) (email and phone required). The purpose of use stays required (10 to 500 characters); the owner first made it optional too and took that back the same day. Everything else in ADR-0026 (sealed storage, masking, audited reveal, no echo in errors) stays.

## Context

While building the signup web page (ADR-0042) the owner asked for the email and the phone number to be optional "for now", so that signup asks for the contact only of those who want to give it. Approvers can still ask applicants for it, and administrators can fill in the contact details on the user's page (ADR-0026 decision 4).

## Decision

1. `email` and `phone` may be left out of `POST /v1/synapse-lab/signups` and `POST /v1/synapse-lab/signups/resubmit`. Absent, `null`, an empty string and whitespace all mean none.
2. A value that **is** given follows the old rules unchanged: `400 validation_error` with `details.field` `email` or `phone` when it is malformed (as in ADR-0026). The purpose is unchanged: required, 10 to 500 characters after trimming; missing is `422 invalid_body`, blank or short `400 validation_error` with `details.field` `purpose`.
3. No email or phone is stored as none: the sealed contact holds only what was given (the structure already allowed either to be absent), and the console shows `-` and a reveal returns nothing for the missing one. No migration is needed.
4. A resubmission replaces them with what it carries, so leaving them out clears them. Each submission keeps its own values (ADR-0016), so the earlier submission still shows what it held.
5. The signup page marks the two "(optional)", sends only what is written, and switches its button on only once the required boxes (login ID, password and its confirmation, name, purpose; on resubmission login ID, current password, name and purpose) are filled and the terms are agreed to. A required box left empty says "required"; the optional ones are checked only when they hold something.
6. Administrators still cannot clear a user's email or phone through `PATCH /admin/api/users/{id}` (ADR-0026 decision 4); that rule is unchanged.

## Alternatives Considered

### Alternative 1: Page only, send placeholders
- **Why not**: The server refused the missing fields, and a placeholder would be stored as if the applicant had given it.

### Alternative 2: Drop the fields from the contract
- **Why not**: Applicants who want to give them still can, and existing clients keep working.

## Consequences

### Positive
- Signup asks for less, and a client that sends all three keeps working.

### Negative
- Approvers may have no way to reach an applicant until an administrator adds the details.
- `email` and `phone` change from `string` to `string | null` in the generated types.

### Risks
- The decision is "for now": if the three become required again, existing accounts and submissions without them stay as they are, as with ADR-0026 decision 5.
