# ADR-0026: Require an email address and a phone number at signup, keep them encrypted with each submission, and show them only through an audited reveal

**Date**: 2026-12-11
**Status**: accepted
**Deciders**: Synapse Lab Console project owner

Decision 1 is amended by [ADR-0043](0043-signup-email-phone-purpose-optional.md): email and phone are optional at signup now. Extends the signup contract fixed by [ADR-0015](0015-signup-department-free-text.md) and the submission copies of [ADR-0016](0016-signup-submissions-in-decision-history.md). Issue #42.

## Context

The signup form carries a name, an optional department and a purpose. Approvers and administrators have no way to reach an applicant or an approved user, for example to ask about an unclear purpose before deciding, or to hand over a temporary password. ADR-0015 fixed the form in the client, so a new field needs a contract change and a client release; the linked client does not exist yet, so the change costs nothing now.

Contact details are personal data that a customer's security review checks: how they are stored, who sees them, whether each view is traceable, and whether they leak into caches, logs or error text. Two further choices need care. An email that must be unique adds a second way to learn whether someone has an account, next to `409 login_id_unavailable`. And the decision history shows each submission to auditors and user-approval deputies (ADR-0016), while `docs/user-approval.md` §9 said the history shows no contact details.

## Decision

1. `POST /v1/synapse-lab/signups` and `POST /v1/synapse-lab/signups/resubmit` require `email` and `phone`. A missing field is `422` like the other required fields; a blank or malformed one is `400 validation_error` with `details.field` `email` or `phone`. Both are stored as written after trimming:
   - `email`: at most 254 characters, no whitespace or control characters, exactly one `@`, a local part of 1 to 64 characters, and a domain of at least two dot-separated labels, each 1 to 63 letters, digits or hyphens, not starting or ending with a hyphen. Letters may be non-ASCII.
   - `phone`: digits, hyphens, spaces and parentheses with an optional leading `+`, 7 to 15 digits (the E.164 maximum), at most 30 characters. International and local styles are both accepted and kept as typed.
2. The email is **not** unique. Several accounts may give the same address, and no response reveals whether an address is in use.
3. Each submission keeps the email and phone it carried in `signup_applications`, like the name, department and purpose. Everyone who reads the decision history, auditors and user-approval deputies included, can see them with the submission (decision 8). The current values of the account stay out of the history target, as before.
4. The account holds the latest values. `GET /v1/synapse-lab/me` returns them in full to the account holder. `PATCH /admin/api/users/{id}` can change them under the same rules but cannot clear them; leaving a field out keeps it, and a change to one keeps the other. The console does not offer editing yet, like the department.
5. Accounts that signed up before migration 0023, accounts made by `bootstrap-admin`, and submissions recorded before it have no email or phone (`null`, shown as `-`). Nothing is backfilled.
6. Deleting an account clears both with the other personal data; its submissions are already removed (ADR-0016).
7. **Encrypted at rest.** `users.contact_sealed` and `signup_applications.contact_sealed` hold the email and phone together as `{wrappedKey, ciphertextB64}`: a fresh AES-256-GCM key per value, wrapped by the master key like skill content keys, with the row's identity (`adehone:v1:contact:user:{id}`, `adehone:v1:contact:signup-application:{historyId}`) as associated data, so a value copied to another row does not open. The plaintext never reaches the database, its backups or the logs, and is held in zeroized buffers while a response is built. Name, department and purpose stay plaintext: the user list searches names, and they were already shared with approvers.
8. **Masked by default, revealed with an audit entry.** The administrator user detail (`emailMasked`, `phoneMasked`) and each submission copy in the decision history carry masked values only: the first character of the local part and the domain (`j***@corp.example.com`), and the last four digits of the phone with separators kept (`***-****-5678`). The full values come only from `POST /admin/api/users/{id}/contact` (whoever may read that user detail: system and user administrators, and user-approval deputies for pending signups) and `POST /admin/api/approvals/history/user/{userId}/applications/{requestId}/contact` (whoever may read user decision history: system and user administrators, auditors and user-approval deputies). Each call writes `user.contact_view` with the viewer, the account and `{source: "account"}` or `{source: "application", requestId}`, never the values, in the same transaction; both need the CSRF token. The console shows `연락처 보기` beside the masked rows, notes that viewing is recorded, keeps the full values only in that screen's state until `가리기` or another selection, and never in browser storage.
9. **No caching.** Every `/admin/api/*` and `/v1/synapse-lab/*` response carries `Cache-Control: no-store`, so no browser or proxy keeps a copy of personal data or tokens. Console assets keep their own caching.
10. **No echo in errors.** A JSON body the server cannot read is answered with the unified body instead of plain text that may quote the input: `400 malformed_json`, `422 invalid_body` (missing field or wrong type), `415 unsupported_media_type`. No message repeats any part of the request. This settles `docs/client-integration-auth.md` §10 item 5.
11. **Simulator logs.** The linked-client simulator masks `email` and `phone` in its request log and run records with the same rules, as it already hid passwords and tokens.

## Alternatives Considered

### Alternative 1: Accept Korean mobile numbers only and store them as digits
- **Pros**: One normalized form, easy to compare and to dial.
- **Cons**: Refuses landlines, extensions written as text, and staff abroad.
- **Why not**: The owner chose to accept international numbers as written.

### Alternative 2: Make the email unique per account
- **Pros**: One account per person is easier to reason about.
- **Cons**: A second answer that tells an outsider whether an address has an account; shared team mailboxes would be refused.
- **Why not**: The owner chose to allow duplicates.

### Alternative 3: Keep contact details out of the submission copies
- **Pros**: Auditors and deputies never see contact details, as the history rule said.
- **Cons**: The record of what an applicant sent would be incomplete, and a deputy deciding a signup could not see how to reach the applicant from the history.
- **Why not**: The owner chose to keep them with each submission.

### Alternative 4: Hide the values in the console only
- **Pros**: No extra endpoint; one click less for approvers.
- **Cons**: The full values would still travel in every detail response and could be read with any HTTP client or from the browser cache, and nothing would record who looked.
- **Why not**: A security review needs the server to withhold them and to trace each view.

### Alternative 5: One installation-wide data key for contact details
- **Pros**: One key unwrap at start-up instead of one per value.
- **Cons**: A new secret to create, back up and load for every existing installation; `load` would have to create a secret, which ADR-0005 forbids.
- **Why not**: The per-value envelope reuses the existing master key handling, backup and restore unchanged, and the cost of one unwrap per detail view is negligible.

## Consequences

### Positive
- Approvers and administrators can reach applicants and users.
- The decision history shows exactly what each submission said.
- A stolen database file or backup without the key file reveals no contact details, and every view of a full value is traceable to an administrator.
- Body errors and caching no longer leak request content or personal data, for every endpoint.

### Negative
- More personal data is stored and shown to more roles; the privacy terms text should mention it (customer legal review, `docs/user-approval.md` §5).
- Addresses and numbers are not verified, so a typo is only noticed when someone tries to use them.
- Approvers need one more click to see the full values, and each click is an audit entry.
- Contact details cannot be searched or filtered on the server.
- Clients that parsed the old plain-text `400`/`422`/`415` bodies must read `{code, message}`; no linked client has shipped.

### Risks
- An old client without the fields cannot sign up (`422`). Mitigation: no linked client has shipped; the simulator and contract tests carry the fields.
- Losing the master key file loses the contact details with the skill content. Mitigation: the existing key-separated backup procedure (ADR-0006) covers both.
- A future master key rotation must rewrap these values too. Mitigation: they use the same `WrappedKey` format and `kid` as skill content keys.
