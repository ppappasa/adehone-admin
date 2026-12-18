# ADR-0051: Mail is one SMTP connection set up in `설정 > 연동`, sealed, tested before use, and optional

**Date**: 2026-12-18
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #93)

Decision 7's queue and worker are built in [ADR-0054](0054-mail-queue-and-email-verification.md), with the proof of an email address as the first feature that sends.

Builds on [ADR-0044](0044-open-account-pages-and-recovery.md) decision 7 and [ADR-0049](0049-app-number-matching-second-factor.md) decision 11, which left the mail and SMS connection to issue #93. This ADR decides the **mail (SMTP)** half and fixes the rules the SMS half will follow. Nothing here sends mail to anyone yet except a test message; recovery codes, notifications and the `email` second-factor row are built on top of it later.

## Context

The server cannot send mail or text. Recovery, second-factor approval and similar features therefore fall back to an administrator ([ADR-0044](0044-open-account-pages-and-recovery.md)). Installations differ: some have a relay inside the company network with no encryption, some a public provider with STARTTLS or TLS and an account, some a mail server whose certificate was issued by the company's own authority. Every feature must keep working when none of this is set up, and a mail server being slow or down must never stop sign-up or sign-in.

## Decision

1. **One connection, set up by the system administrator in `설정 > 연동`.** A new settings menu (`SYSTEM_ADMIN` only) holds the mail (SMTP) connection and a placeholder for SMS. There is at most one mail connection: `GET`, `PUT` and `DELETE /admin/api/settings/mail` and `POST /admin/api/settings/mail/test`.
2. **What the screen lets an administrator choose**: server address, port, encryption (`TLS` from the first byte, `STARTTLS`, or `NONE`), an optional account and password, a sender address and optional sender name, and an optional **private CA** certificate pasted as PEM.
   - `NONE` refuses an account: a password is never sent unencrypted (`400 validation_error`, field `security`). `NONE` is for an internal relay and the screen warns about it.
   - Certificate checking cannot be turned off. A private CA is **added** to the public roots, so a company authority works and nothing is weakened. A PEM containing a private key is refused, so a wrong paste is never stored.
   - Addresses and names are checked as a single plain address and a single line, so a pasted line break cannot add a header.
3. **Optional, with the same behavior when missing.** Nothing requires the connection. A feature that needs mail asks `available`, which is true only when the connection is saved **and its last test send passed**; otherwise it takes the administrator route. Responses of the open pages stay the same whether mail exists or not ([ADR-0044](0044-open-account-pages-and-recovery.md) decision 7).
4. **Tested before it counts.** A save clears `tested_at`. `POST .../test` sends one fixed message to an address typed for that test and, on success, sets `tested_at` for that exact `version`; a newer save keeps its cleared mark. The recipient is never stored, logged or audited. A failed send is reduced to one fixed code (`connect_failed`, `timeout`, `tls_failed`, `auth_failed`, `rejected`, `send_failed`), never the server's own text, so the form cannot be used to read banners or errors of an arbitrary host. Tests are spaced at least 10 seconds apart (`429 too_many_attempts`).
5. **Stored sealed.** The password is encrypted with a fresh key wrapped by the master key, with the row's label as associated data (`adehone:v1:mail-settings:smtp-password`, keeping the old-name prefix of ADR-0046), the same way contact details are ([ADR-0026](0026-signup-email-and-phone.md)). It is never returned (`hasPassword` only), never logged, never audited, and zeroized after use. Everything else is not secret and is stored as columns of one always-present row, so a master-key rotation re-wraps it like any other sealed value and a restore from backup brings it back with the database.
6. **Changes are guarded like other settings.** `SYSTEM_ADMIN` only, a recent password re-authentication, a reason (1 to 500 characters) on save and delete, optimistic `version` (the first save sends `0`; the counter keeps counting across a delete, so a stale form can never overwrite a later one), and an audit record in the same transaction (`settings.mail_create`, `settings.mail_update`, `settings.mail_delete`, `settings.mail_test`). The audit holds the **names** of changed fields, the encryption choice, the reason and the test result, never a host, account, address or password.
7. **Sending never blocks a main flow.** Features that send mail will put a message in a database outbox and return at once; a background worker sends with retries, a per-recipient and an overall daily limit, and records only the fact of each send (kind, time, result), not its content or address. **The outbox and worker are built with the first feature that sends** (the recovery code step), because nothing but the test message sends today and an unused queue is dead code. The test send is the only direct send, and it is an administrator's own request.
8. **SMS follows the same shape, with a generic HTTP gateway.** SMS is built after mail: one connection, set up in the same menu, sealed secrets, tested before it counts, the same guards. Because vendors' APIs differ, it will be a **generic HTTP request** the administrator describes (address, headers, body with `{to}` and `{text}` placeholders) rather than one adapter per vendor. Calling an address chosen by an administrator needs a server-side-request-forgery decision of its own (private ranges, redirects, size and time limits), which is made in that ADR, not here.
9. **An installation-controlled address is reachable by design.** The server connects to whatever host an administrator saved, including one inside the company network; that is the purpose of an internal relay. Only a `SYSTEM_ADMIN` with a recent password check can set it, and the test answer carries no server text. This trusts the system administrator as every other setting does.

## Alternatives Considered

### Alternative 1: Environment variables or a file instead of a screen
- **Pros**: No secret in the database; simple.
- **Cons**: A change needs a restart and shell access; no audit; no test; every installation edits files by hand.
- **Why not**: The issue asks for a screen with reason, re-authentication and audit, and the master key already protects sealed values.

### Alternative 2: Several connections, or a connection per feature
- **Pros**: Different senders for recovery and notices.
- **Cons**: More screens and states; no one asked for it.
- **Why not**: One sender is what every installation described. A second one can be added as a list later without changing the first.

### Alternative 3: Allow turning certificate checking off
- **Pros**: Works with any self-signed server at once.
- **Cons**: Silently exposes the account and every message to anyone on the path; one box that is easy to leave ticked.
- **Why not**: Adding the company's CA solves the same case without weakening anything.

### Alternative 4: Send inside the request that needs the mail
- **Pros**: No outbox.
- **Cons**: A slow mail server changes the answer time of open pages, which would show whether an account exists ([ADR-0044](0044-open-account-pages-and-recovery.md) decision 7); a failure has no retry.
- **Why not**: Sending is asynchronous by decision 7. Only the administrator's own test sends inline.

## Consequences

### Positive
- Mail is optional and testable, and every installation shape (internal relay, provider account, private CA) fits.
- No secret is shown, logged or audited; a stale or concurrent form cannot overwrite a newer one.
- Later features read one `available` answer instead of knowing about SMTP.

### Negative
- A new dependency (`lettre` with `rustls`/`ring`), pinned to versions that build on the project's Rust 1.80 toolchain (`lettre 0.11.19`, `email-encoding 0.4.1`, `email_address 0.2.9`, `psm 0.1.26`, `stacker 0.1.21` in `Cargo.lock`); newer releases need a newer toolchain and are taken when it is raised.
- The outbox, retries and limits are not built yet, so no feature can use mail until the next change.
- An administrator can aim the server at any address; the guard is who may set it, not where it points.

### Risks
- A test send can still be used to send one message per 10 seconds to any address from the server's sender. It needs `SYSTEM_ADMIN`, a recent password check and is audited by result.
- STARTTLS and TLS handshakes are covered by the library, not by this project's tests (the fake server in the contract tests speaks plain SMTP); a manual check against a real server belongs in the release rehearsal.
