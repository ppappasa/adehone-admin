# ADR-0015: Fix the signup form in the client, take the department as free text, and remove managed departments and `extra`

**Date**: 2026-12-08
**Status**: accepted
**Deciders**: Synapse Lab Console project owner

> **Amended by [ADR-0035](0035-signup-on-a-server-web-form.md) (2026-12-15):** the form is no longer drawn by the client. The linked client only signs in and links to a signup page on the admin server. The fields, rules, free-text department and removal of managed departments and `extra` below stand.

Changes the signup contract of `docs/user-approval.md` §3–4 and the open question D20 in `docs/architecture.md`.

## Context

The client built its signup screen from `GET /v1/synapse-lab/signup-form`, which returned a field list, the active departments, the privacy terms and the password policy. In practice:

- The field list was hard-coded in the server, and the client still had to know the rules it did not carry (login ID pattern, purpose length), so a server-driven form added work without flexibility.
- The department had to be picked from a list an administrator kept on the server, and the signup sent its opaque `departmentId`. The list was readable without authentication.
- Users belong to one department but work in several project groups (for example front-end and back-end at once). A single managed department per user could not express that, and grouping users is an administrator's job on the server, not something the applicant chooses.
- `extra` accepted any JSON without checks, was never shown in the console, and a resubmission without it erased the stored value.

## Decision

- The client draws the signup form itself from the contract (`docs/client-integration-auth.md` §5). `GET /v1/synapse-lab/signup-form` is replaced by `GET /v1/synapse-lab/signup-settings`, which returns only the values an administrator changes at run time: `{signupEnabled, termsVersion, termsText}`. The password rules (10 to 128 characters, no login ID) are fixed in the contract and still enforced by the server.
- Signup and resubmission take `department`, the department name as the user writes it: optional, trimmed, a blank value means none, at most 100 characters (`validation_error` with `details.field = "department"`). The server does not check it against any list. It is information for the approver and administrators only.
- `departmentId`, `invalid_department` and `extra` are removed from signup and resubmission. `extra` is also removed from the administrator user detail and update.
- The managed department list is removed: the `departments` table, `/admin/api/departments`, the `departmentId` filter of the user list and the console `부서` screen. `GET /v1/synapse-lab/me`, the administrator user list and detail, and the decision history targets carry `department` (text or `null`). An administrator can change or clear it with `PATCH /admin/api/users/{id}` (`department`, blank clears it, absent keeps it). `bootstrap-admin [department]` stores the text as given.
- Grouping users, including one user in several groups, will be an administrator-managed feature on the server (D20). It replaces the old department list and does not reuse the signup text.
- Migration 0011 rebuilds `users` with `department` (filled from the old department name) and without `department_id` and `extra_json`, and drops `departments`. Because other tables reference `users`, migrations now run on a dedicated connection with foreign keys off, followed by `PRAGMA foreign_key_check`; startup fails if it reports anything.

## Alternatives Considered

### Alternative 1: Keep `signup-form` and drop only `fields`
- **Pros**: Smaller contract change; the department list stays.
- **Cons**: Applicants still need to know server-side department ids, and the list cannot express several groups per user.
- **Why not**: The owner wants the applicant to write the department and the administrator to group users on the server.

### Alternative 2: Take free text and keep a managed department as an optional administrator field
- **Pros**: Department filter and list stay available.
- **Cons**: Two department notions to explain; the single managed department would be replaced by groups anyway.
- **Why not**: The owner chose to remove it now and build groups later.

### Alternative 3: Leave `department_id` in `users` unused instead of rebuilding the table
- **Pros**: No change to how migrations run.
- **Cons**: A dead foreign key to a dropped table stays in the schema forever.
- **Why not**: SQLite's documented way to change a referenced table needs foreign keys off, and checking them afterwards keeps the guarantee.

## Consequences

### Positive
- One fewer unauthenticated endpoint exposing organization data, and a smaller signup contract.
- The client form, labels and validation messages are under the client's control, including other languages.
- Resubmission no longer erases data the applicant did not resend.

### Negative
- The department text is not normalized ("개발팀" and "개발 팀" differ), so it cannot be used for filtering, sharing scope or permissions.
- Administrators lose the department filter on the user list until groups exist.
- Adding a required signup field now needs a client release.

### Risks
- A migration that leaves an orphan row would only be caught at startup. Mitigation: `foreign_key_check` stops startup with the table name instead of serving a damaged database; TEST-MIG-005 covers the rebuild.
