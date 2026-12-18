# ADR-0054: Mail goes through a database queue, and an account's email address is proven by a code on the account screen

**Date**: 2026-12-18
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #93, follow-up of [ADR-0051](0051-mail-smtp-connection.md) decision 7 and [ADR-0044](0044-open-account-pages-and-recovery.md) decision 7)

Builds the queue that ADR-0051 decision 7 promised "with the first feature that sends", and fills in the one thing ADR-0044 decision 7 left open: what makes a contact "marked verified". The first feature that sends is the proof of the address itself, because the recovery code step may mail only a verified address. The recovery code step is a separate change that uses this one.

## Context

The server can send one test message and nothing else. The recovery code step ([ADR-0044](0044-open-account-pages-and-recovery.md) decision 7) must send a code to the contact **on file**, only if the contact is verified, and answer an open page in the same time whether or not it sent anything. That needs (a) a way to send that never makes a request wait for the mail server, (b) limits on what the mail server is asked to deliver, which cost money and can be abused to pester a mailbox, and (c) a way for an address to become verified. Email addresses are typed by an applicant (or an administrator) with nothing checking them, so a typo sends a password code to a stranger.

## Decision

1. **One queue, one task.** Every message except the administrator's own test goes through the table `mail_outbox` (migration 0036). A request writes one row inside its own transaction, commits, wakes the task and returns; it never waits for the mail server, so its answer time cannot show whether a message was sent. The task is started with the server (`mail_outbox::spawn`), takes due rows one at a time (a single `UPDATE ... RETURNING`, so two passes cannot take one row), sends each through the saved connection and sleeps until woken or five seconds pass. A pass handles at most 20 rows. A row taken is leased for two minutes; if the process stops in the middle, the row is taken again afterwards (a code may then be mailed twice, which is harmless).
2. **Sealed until finished, facts afterwards.** The address and the code are sealed in the row (`message_sealed`, row id as associated data, label `adehone:v1:mail-outbox:<id>`). When a row is finished, sent or failed, the sealed value is set to `NULL`. What stays is the kind, the account, the times, the number of tries and one fixed failure code (the codes of [ADR-0051](0051-mail-smtp-connection.md) decision 4, plus `expired`, `not_configured`, `account_changed`). No address, no text and no answer of the mail server is stored or logged. A keyed hash of the lower-cased address (`recipient_mac`) stays only to count sends per address. Finished rows are deleted after 30 days.
3. **The code.** Six digits from the system random source, valid for **10 minutes**, **five wrong tries** (the fifth deletes it), **single use**, one per account (asking again replaces it, and not more often than once a minute). It is kept only as a keyed hash tied to the account and the address it was mailed to (`email_verifications`), so it cannot verify another address, even one the account changes to meanwhile.
4. **Retries.** A failure other than a refused recipient is tried again after 30 seconds, then 2 minutes, then 10 minutes, up to four tries. A refused recipient (`rejected`) fails at once. A message whose time is out (`expires_at`, the code's life) is finished as `expired` and never sent late, so a code message gets three tries at most: the wait before the fourth would outlive the code. A message found with no mail connection saved is finished as `not_configured`.
5. **Send limits, apart from the entrance limits.** [ADR-0052](0052-open-entrance-limits.md) counts requests; these count what the mail server is asked to deliver, in the last 24 hours, failed sends included: **5 per account, 5 per address and 500 overall** (`429 too_many_attempts`, `Retry-After` is when the oldest counted send leaves the window). The address count matters because several accounts may share an address ([ADR-0026](0026-signup-email-and-phone.md)) and an account holder can point their own address at someone else's mailbox. The numbers are constants in `mail_outbox.rs`, one place to change.
6. **The verified mark is a keyed hash, not a flag.** `users.email_verified_mac` holds a hash of the account and the lower-cased address that was proven. An address counts as verified only while the hash of the address on file now equals it. Any change of the address, by the holder, by an administrator or by any later screen, drops the mark without that code having to know about it; a change of letter case alone keeps it. When the address is changed or the account is deleted, the waiting code is deleted and a message not yet sent is finished as `account_changed` without being sent.
7. **The account holder proves it on `설정 > 계정`.** `POST /admin/api/auth/account/email-verification` queues a code to the address on file (`202`; `409 email_not_registered`, `email_already_verified`, `mail_unavailable` when no connection has passed its test) and `POST .../confirm` takes the code (`400 verification_code_invalid`, with `details.remainingAttempts` while tries are left; an expired, replaced or used-up code and one meant for another address all answer the same). No password is asked: the code goes only to the address on file, the limits bound the mail, and the mark changes nothing else. `GET /admin/api/auth/account` carries `emailVerification {verified, available, pending?}`; `pending.delivery` is `QUEUED`, `SENT` (the mail server accepted it) or `FAILED`. The page says only what the server says, never "sent" before it does, and keeps the wait of one minute on screen. Audit: `account.email_verification_request`, `account.email_verified`, `account.email_verification_failed`, with no address and no code.
8. **The settings screen shows facts.** `GET /admin/api/settings/mail` carries `outbox {queued, sentLast24Hours, failedLast24Hours, lastFailure?}`: counts and the latest fixed failure code, so an administrator can tell that mail does not leave the server.
9. **What this does not do.** It does not send a recovery code (the next change does, and uses only `verified`), does not show the mark in the administrators' user detail yet, and does not verify phone numbers (the SMS ADR). An address an administrator fills in for someone is unverified until its holder proves it.

## Alternatives Considered

### Alternative 1: Verify at signup, before the application is stored
- **Pros**: Every stored address is proven from the start.
- **Cons**: Signup is an open endpoint; mailing a code to whatever address a stranger types makes the server a mail cannon and a way to probe addresses, and the mail connection is optional, so signup would behave differently by installation.
- **Why not**: Sending to an address typed on an open page is exactly what ADR-0044 forbids. Proof belongs to a signed-in account.

### Alternative 2: The approving administrator ticks "verified"
- **Pros**: Almost no code.
- **Cons**: An administrator cannot know whose mailbox it is; the mark would say nothing the application did not.
- **Why not**: It would not protect the recovery code from a typo or from someone else's address.

### Alternative 3: A `verified` flag column
- **Pros**: Simplest to read.
- **Cons**: Every writer of the address (own edit, administrator edit, signup resubmission, import, a future screen) must clear it; one missed path leaves a stranger's address marked.
- **Why not**: The keyed hash makes the mark correct by construction.

### Alternative 4: Send inside the request
- **Pros**: No queue.
- **Cons**: The answer time shows whether an account has an address; a slow mail server stalls the request; a failure has no retry.
- **Why not**: Already rejected by ADR-0051 alternative 4.

## Consequences

### Positive
- The next change can send a recovery code without a request waiting on the mail server, and only to an address its holder has proven.
- An address can never be marked by a path that forgot to clear it; no address or code lies in the database in the clear.
- Administrators see whether mail leaves the server.

### Negative
- A new table, a started task and two small routes. The task runs in one process; a second server instance on the same database would need a stricter claim.
- A person without a usable mail connection, or without an address, cannot verify and will only have the administrator route.
- The send limits are constants; changing them needs a build.

### Risks
- A code mailed twice after a crash in the middle of a send: harmless, one of them verifies and the other is then used up.
- A mail server that accepts everything and delivers nothing shows as `SENT`. The page says the mail server accepted it and tells the person what to do if it does not arrive.
- Per-address counting keeps a keyed hash of each address for 30 days. It is not reversible without the server's secret, which is wrapped by the master key.
