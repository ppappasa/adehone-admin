# ADR-0044: Open account pages live at four fixed paths, and recovery is by an administrator unless mail or SMS is set up

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #78)

Amended by [ADR-0049](0049-app-number-matching-second-factor.md): a person whose linked client is signed in and has a registered device can finish recovery at once by matching a number; the administrator request stays at every step (decisions 6 and 7), and `signup-settings` gains `recoveryChannels`.

Decision 6's build details (matching, who decides, the one answer filed afterwards) are in [ADR-0053](0053-admin-mediated-recovery-request.md).

Decision 7's "marked verified" is decided in [ADR-0054](0054-mail-queue-and-email-verification.md): the account holder proves the address on the account screen with a mailed code.

Amends decisions 1 and 3 of [ADR-0042](0042-signup-page-and-link.md) (`signupUrl` becomes `links`; the two forms get their own paths instead of a toggle) and builds on [ADR-0035](0035-signup-on-a-server-web-form.md). The signup fields, rules and approval flow do not change.

## Context

The linked client and the console sign-in screen are to offer three things under the sign-in form: sign up, find a login ID and find a password. The client opens them in the browser; the admin server draws them. Rejected applicants also need a clear way back to the form. This ADR fixes the pages, their paths, how a person moves between them, and the rules that keep these open pages safe, before the pages other than signup are built.

Facts the design rests on:

- The server has no way to send mail or text. Email and phone are optional at signup ([ADR-0043](0043-signup-email-phone-purpose-optional.md)), stored sealed, and never verified. A mail and SMS settings menu is planned separately (issue #93) and installations will differ in what they set up.
- The only password recovery today is an administrator resetting it: a temporary password valid for 24 hours, change forced, sessions ended, handed over by the administrator.
- Sign-in already checks the password before it says `account_pending` or `account_rejected`, so a status is shown only to someone who proved the password.
- The administrator cookie has `Path=/admin/api`, so no open page ever receives or sends it.

## Decision

1. **Four open pages, four fixed paths.** All are served from the console bundle's second entry, need no session, set no cookie and use the console CSP (`script-src 'self'`, `frame-ancestors 'none'`) and `Referrer-Policy: no-referrer` (ADR-0042 decision 2):

   | Path | Page | Built |
   |---|---|---|
   | `/signup` | New signup | yes |
   | `/signup/resubmit` | Resubmission after a rejection | with this change |
   | `/recovery/password` | Help with a forgotten password | guidance now, request form later |
   | `/recovery/login-id` | Help with a forgotten login ID | guidance now, request form later |

   The server answers exactly these paths; any other path below them is `404`. Until the request form of decision 6 exists, the two recovery pages say that an administrator helps and how (decision 6), so the links under the sign-in never lead to an error. The sign-in itself stays in the console (`/console`) and in the client; there is no separate `/login`. Anyone may sign in to the console, whatever menus their permissions leave them; its login screen has "forgot login ID", "forgot password" and "sign up" links to these pages (relative links, so they work without `SYNAPSE_LAB_PUBLIC_URL`) and a "remember ID" box that keeps the login ID, never the password, in the browser's storage when ticked.
2. **One word for a feature, on pages and in the API.** Pages use the same name as the API resources (`/recovery/...` and `/v1/synapse-lab/recovery/...`), not a verb for one and a noun for the other. (`signup` and `signups` already differ only by number.)
3. **The two signup forms are two paths, not a toggle.** `/signup` shows the new form, `/signup/resubmit` the resubmission form. Each page ends with a plain link to the other ("rejected before? resubmit" and "new here? sign up"). The link switches the form without leaving the page, keeps the typed login ID and drops every typed password. A `409 login_id_unavailable` on the new form adds the same link to resubmission, since an ID that was used and rejected looks the same as one that was never free.
4. **`signup-settings` gives `links`, not `signupUrl`.** `GET /v1/synapse-lab/signup-settings` returns `links` (`object | null`): `{ signup, resubmit }` today, each the public address plus the path, and `null` while `SYNAPSE_LAB_PUBLIC_URL` is unset. Recovery links are added to the object when those pages exist. The links are independent of `signupEnabled`, so a closed signup still lets a rejected person open resubmission. Issue #78 was not released, so `signupUrl` is removed rather than kept beside it.
5. **Status is read by signing in, and a rejection leads to resubmission.** A pending, rejected or revoked account is told so by sign-in after the password check (`403 account_pending`, `account_rejected` with the reason, `account_revoked`), by the linked client's sign-in and by the console's alike. The console's login screen shows a notice for a pending account ("awaiting approval"), the reason and a "resubmit" link for a rejected one, and a notice for a revoked one. A rejected person sees the reason and a "resubmit" button that opens `links.resubmit`. No page tells anyone a status without a password, and there is no "check this ID" or duplicate-check button: it would be a way to ask whether a login ID exists, or was rejected, without a password. The person types the login ID and current password again on the resubmission page, because neither may travel in a link.
6. **Recovery is by an administrator by default.** A person asks on `/recovery/password` (login ID and name) or `/recovery/login-id` (name and department) and gets the same "received" answer whether or not anything matched. A request is created only for a matching approved account, one open request per account, and appears in the user approval queue as its own kind. Nothing about the account changes until an administrator approves; approving a password request is the existing administrator reset (temporary password, change forced, sessions ended) with the reason "user request". An ID is never shown on the page; the administrator hands it over. The administrator hands results over outside the server, so the person reads the outcome by signing in, as for signup.
7. **Mail and SMS add steps; they never replace the fallback.** When the settings of issue #93 exist, the same two pages gain a code step: the server sends a one-time code (10 minutes, five wrong tries, single use) to the contact **on file** (never to an address typed on the page) and the person sets a new password with it, which ends all sessions and is audited. Only a contact marked verified qualifies; unverified contacts, accounts without a contact, and failed sends fall to the administrator request, which the page offers at every step. The page learns which steps exist from `signup-settings` (`recoveryChannels`, added then). Every answer to the first step is the same `202`, with the same text and the same time (sending is asynchronous), so neither accounts nor contacts can be probed. Text messages come after mail and carry their own per-number daily limit because they cost money. Finding a login ID by mail needs a searchable but sealed index of the address, which is designed with issue #93.
8. **Rules for every open page and endpoint:**
   - A link holds only the address and the path: no login ID, password, reason, token or `returnTo`/`redirect` value, and the pages accept none.
   - The client opens a server-given link only if it is `https` (or `http` for an installation that chose it) and has the same origin as the server the client is configured for, and opens it in the system browser, not an embedded web view.
   - Open endpoints (signup, resubmit, recovery requests) need limits per address, per target login ID and overall. The per-address limit needs the proxy to be trusted explicitly (a configured list of proxies whose forwarded address is believed). This is built before any recovery endpoint is, and is not part of this change.
   - Server error text is never shown; pages map `code` and `details.field` to their own wording (ADR-0042 decision 4).
   - Every request, approval and refusal is audited without values.

## Alternatives Considered

### Alternative 1: Keep the toggle and `signupUrl`
- **Pros**: Already built; one path.
- **Cons**: The client cannot link straight to resubmission; there is no place for recovery links; "signup" and "resubmit" look equal although most people need one of them.
- **Why not**: The link a rejected person follows should land on the right form.

### Alternative 2: A login-ID lookup or duplicate-check button
- **Pros**: Tells an applicant at once whether an ID is free.
- **Cons**: Lets anyone ask about any ID without a form or a password; showing "rejected" would reveal other people's application state.
- **Why not**: The `409` on submit already tells what is needed, and the resubmission link covers the rejected case.

### Alternative 3: Mail or SMS codes only
- **Pros**: Self-service recovery.
- **Cons**: Needs settings that do not exist yet and contacts that are optional and unverified; installations without mail would have no recovery at all.
- **Why not**: Recovery must work in every installation; mail and SMS are an addition.

### Alternative 4: Recover with the login ID alone, answering "no such account"
- **Pros**: Clear to the person.
- **Cons**: Shows which IDs exist.
- **Why not**: One answer for every input.

## Consequences

### Positive
- A client link for each purpose lands on the right page, and the pages are named once.
- Recovery works without any mail or SMS set up, and gains self-service later without changing the pages' paths or the first answer.
- No open page can tell a stranger whether an account, a rejection or a contact exists.

### Negative
- `signup-settings` changes shape (`signupUrl` removed, `links` added) before any client has used it.
- A rejected person types the login ID and current password a second time.
- Recovery by an administrator costs an administrator's time; the approval queue grows a kind.

### Risks
- Request spam on the open endpoints until the per-address and per-ID limits exist; recovery stays unbuilt until they do.
- A recovery request may be filed for someone else's account. It changes nothing until an administrator approves, one open request per account bounds the noise, and approval is a person's check of identity.
- The "received" answer hides the outcome, so a person may wait for a result that never comes; the page says that an administrator decides and the result is seen by signing in.
