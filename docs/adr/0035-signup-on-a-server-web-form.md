# ADR-0035: The linked client only signs in; signup is a web form on the admin server, reached by a link

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: Synapse Lab Console project owner

Amends [ADR-0015](0015-signup-department-free-text.md) (the form is no longer drawn by the client) and [ADR-0032](0032-own-details-change-console-only.md) (no `PATCH /v1/synapse-lab/me`, once users can sign in to the server's web pages). The signup fields, rules and approval flow do not change.

## Context

[ADR-0015](0015-signup-department-free-text.md) fixed the signup form in the client: the client drew each input from `docs/client-integration-auth.md` §5 and sent `POST /v1/synapse-lab/signups`. Every change to the form, the terms text or a rule then needed a client release, and a new client would carry a second copy of the form, its validation messages and its language. The owner's plan for the linked client is simpler: it offers sign-in only and shows a link to the admin server. Following the link opens a signup form served by the admin server; the person fills it in and submits the request for approval there.

## Decision

1. **The client has no signup screen.** It signs in (`POST /v1/synapse-lab/auth/login`, refresh, status, logout) and shows a link to the admin server's signup page. It draws no signup input, validates no signup value and keeps no signup copy of the terms.
2. **The signup form is a page of the admin server**, served with the console's embedded static assets and open without a session. It uses the same unauthenticated endpoints as before: `GET /v1/synapse-lab/signup-settings` for `signupEnabled` and the current terms, and `POST /v1/synapse-lab/signups` with the same fields, rules and `Idempotency-Key` (`docs/client-integration-auth.md` §5, `docs/user-approval.md` §3). The page is same-origin with the API, so no cross-origin rule is added. The fields, error codes and approval flow stay as they were; only who draws the form changes.
3. **Resubmission after a rejection is on the page too.** A rejected user learns of the rejection and its reason when the client's sign-in answers `403 account_rejected`; the client shows that reason and the same link. The page's resubmission form takes the login ID and current password, as `POST /v1/synapse-lab/signups/resubmit` does, and puts no password or reason in the link.
4. **The client reads the state from sign-in.** `403 account_pending` shows "waiting for approval", `403 account_rejected` shows the reason, and neither is a reason for a signup screen. The server sends no notification of a decision, as before.
5. **No `PATCH /v1/synapse-lab/me`.** With the client reduced to sign-in and links, a user's own details are changed on the server's web pages, not through a client API. That needs users to sign in to those pages, which is the planned console sign-in for ordinary users and is not designed yet. Until it exists, an app user's change of details goes through an administrator, as ADR-0032 already says; this ADR does not add a way. `GET /v1/synapse-lab/me` stays for the client to read.
6. **Open, to be settled when the page is built**:
   - where the link comes from: the client's managed settings, or a value the server returns (for example in `signup-settings`), built from the server origin;
   - the page's path and the form's language (`ko` and `en` like the console);
   - protection of the open page beyond what the endpoints have (pending-signup cap, idempotency, `signup_disabled`): a per-address limit is still missing (`docs/user-approval.md` §11), and the page must set no cookie and keep the console's CSP (`script-src 'self'`, no external fonts or styles);
   - whether a browser on the user's machine trusts the server's certificate when the installation uses a private CA (`docs/client-integration-auth.md` §1 lists it for the client only);
   - how the page tells a person that approval is pending without a sign-in, if at all.

## Alternatives Considered

### Alternative 1: Keep the form in the client (ADR-0015)
- **Pros**: One window, no browser; the client controls the look.
- **Cons**: Each form, terms or rule change waits for a client release; the client duplicates validation and wording the server already has.
- **Why not**: The owner wants the server to own the form.

### Alternative 2: The client embeds the server's page in a web view
- **Pros**: No separate browser window.
- **Cons**: Adds a web view with its own certificate, storage and update handling to a client that otherwise needs none.
- **Why not**: A plain link needs nothing from the client.

### Alternative 3: Add `PATCH /v1/synapse-lab/me` anyway
- **Pros**: Editing inside the client.
- **Cons**: A second place with the password check, the lock (ADR-0033) and the validation, for a client that has no profile screen.
- **Why not**: Not needed once the server's own pages carry account actions.

## Consequences

### Positive
- The signup form, its terms and its messages change without a client release, and exist once.
- The client shrinks to sign-in, session and the skill and artifact features.

### Not yet changed
- *(Built for issue #78; items 1–3 and 5 of decision 6 are settled in [ADR-0042](0042-signup-page-and-link.md) and [ADR-0044](0044-open-account-pages-and-recovery.md), and the per-address limit and the private-CA question are tracked separately.)* The server had no signup page when this was decided; the linked-client simulator's signup tab stays the stand-in for it, and its signup API tests stay valid because the page will call the same endpoints. Building the page is a separate task once the open items in decision 6 are settled.

### Negative
- Signup now needs a browser that trusts the server, and a public, unauthenticated page on the admin server to protect and keep up to date.
- Until ordinary users can sign in to the server's pages, there is no way for them to change their own details but to ask an administrator.

### Risks
- The page is the one unauthenticated, human-facing surface of the server, so it is the likeliest place for signup abuse. The per-address limit that `docs/user-approval.md` §11 notes as missing becomes more worth building.
- A link that carried a login ID, a password or a reason would leak them to history and logs; the decision keeps all of them out of it.
