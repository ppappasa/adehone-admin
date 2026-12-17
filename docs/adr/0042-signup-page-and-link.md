# ADR-0042: Serve the signup page at `/signup` and give the client its link in `signup-settings`

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #78)

Settles the open items of [ADR-0035](0035-signup-on-a-server-web-form.md) decision 6 for the page that issue #78 builds. The signup fields, rules and approval flow do not change.

Amended by [ADR-0044](0044-open-account-pages-and-recovery.md): decision 1 gives `links` instead of `signupUrl`, and decision 3's toggle becomes two paths (`/signup`, `/signup/resubmit`).

## Context

ADR-0035 moved the signup form from the linked client to a web page of the admin server, reached by a link under the client's sign-in, and left five questions to be settled when the page is built. The page is the one unauthenticated, human-facing surface of the server.

## Decision

1. **Link source: the server gives it.** `GET /v1/synapse-lab/signup-settings` gains `signupUrl` (`string | null`): the installation's public address plus `/signup`. The client needs no setting of its own and shows the link when the value is present. The address cannot be read from a request behind a TLS proxy, so the installation sets it with `SYNAPSE_LAB_PUBLIC_URL` (`https://host[:port]`, nothing else: no user info, path, query or fragment; the server refuses to start with any other value). Without it `signupUrl` is `null` and the client shows no link. The link holds only the address and the path, never a login ID, password or reason (ADR-0035 decision 3).
2. **Path and language: `/signup`, Korean and English.** The page is a second entry of the console's Vite bundle (`console/signup.html`), embedded in the binary like the console and served at `GET /signup` with the console's CSP (`script-src 'self'`, no external fonts or styles), `Cache-Control: no-cache` and `Referrer-Policy: no-referrer`. It sets no cookie and sends none (`credentials: "omit"`). Language is the page's own choice (`ko` / `en` buttons, remembered under `signup:language`), first taken from the browser; the theme follows the console's stored choice.
3. **One page, two forms.** "New signup" (`POST /v1/synapse-lab/signups`, with one `Idempotency-Key` per submission, kept for a retry of the same body and dropped on any edit) and "Resubmit after rejection" (`POST /v1/synapse-lab/signups/resubmit`: login ID, current password, optional new password). A typed password is not carried from one form to the other. The password confirmation is compared on the page and never sent. When signups are paused the new form is replaced by a notice.
4. **Server text is never shown.** A refusal is shown by its `code` and `details.field` in the page's own wording; the server's `message` is dropped, so nothing an applicant typed can come back on the screen. The terms are shown as plain text with the version, and a changed version (`terms_version_mismatch`) reloads them and asks for consent again.
5. **No sign-in-free status check.** The page ends with "you can sign in to Synapse Lab once an administrator approves"; pending and rejected are read from the client's sign-in as before (ADR-0035 decision 4).
6. **Out of this change, tracked separately:** a per-address limit on the endpoints (`docs/user-approval.md` §11), and a private CA's certificate being trusted by the user's browser. Until the limit exists the page relies on what the endpoints already have: the pending-signup cap, idempotency and `signup_disabled`. The installation guide tells operators to make the server certificate trusted by browsers as well as clients.

## Alternatives Considered

### Alternative 1: The link is a client setting
- **Pros**: No contract change.
- **Cons**: Every server address change needs a client configuration change.
- **Why not**: The owner chose the server-given link.

### Alternative 2: Build the link from the `Host` header
- **Pros**: No setting.
- **Cons**: Behind a TLS proxy the scheme and public host are not known, and the value would come from the request itself.
- **Why not**: A wrong or attacker-chosen link is worse than none.

### Alternative 3: Put the page under `/console/signup`
- **Pros**: One path prefix.
- **Cons**: The console's routing, session and "unknown path falls back to the app" rules would need an exception.
- **Why not**: A separate path keeps the open page apart from the signed-in console.

## Consequences

### Positive
- The form, its wording and the terms change without a client release; the client only needs to show `signupUrl`.
- The page cannot show anything the server sent as free text.

### Negative
- Installations must set `SYNAPSE_LAB_PUBLIC_URL` for the client to show a link.
- `signup-settings` gains a field, so older clients that check the exact set of keys must be updated (the contract test did).

### Risks
- The unauthenticated page is open to signup abuse until the per-address limit exists (ADR-0035 risks).
