# ADR-0052: Open entrances are limited per address, login ID and overall, counted in memory

**Date**: 2026-12-18
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #97)

Builds on [ADR-0044](0044-open-account-pages-and-recovery.md) (open pages and recovery) and [ADR-0033](0033-console-current-password-lock.md) (the console's current-password lock). It answers the open questions of issue #97; the ones that deviate from the issue's draft are marked **(changed)**.

## Context

Signup, resubmission and the two sign-ins can be called by anybody. Without limits they let a person fill the approval queue, probe which login IDs exist (signup answers `409`), guess passwords from many accounts at once, or bother the administrators' inbox. Until now there were only the per-account lock of five wrong passwords (app sign-in, resubmission), a cap on waiting signups and `Idempotency-Key`. **No limit looked at the caller's address**, and the console's sign-in had no limit at all although it now tells an unapproved account its state after the password matched ([ADR-0044](0044-open-account-pages-and-recovery.md) decision 5). The recovery request and the mail and SMS code steps ([ADR-0044](0044-open-account-pages-and-recovery.md) decision 7, [ADR-0051](0051-mail-smtp-connection.md)) will add more open doors that can send mail, so the limits come first.

## Decision

1. **The caller's address is the socket's peer address, unless a trusted proxy says otherwise.** `SYNAPSE_LAB_TRUSTED_PROXIES` lists addresses and networks (`10.0.0.0/8, ::1`; default: loopback; empty: none). `X-Forwarded-For` is read **only** when the peer is in that list. The header is read from the right, skipping trusted proxies, and the first address that is not a trusted proxy is the caller's: everything left of it was written by the client. An unreadable chain, or one made only of trusted proxies, keeps the proxy's own address. An IPv6 address counts as its /64 (one subscriber holds that many) and an IPv4 address written in IPv6 form as the IPv4 one. A request with no peer address (in-process tests only) shares one bucket.
2. **A wrong list is made visible.** A forwarding header from a peer that is not trusted is ignored and logged at most every ten minutes; `설정 > 서버 정보` shows the trusted list and, once such a header was seen since the server started, a note that a proxy is probably missing from it. The audit log's `client_ip` column stays empty: recording addresses is personal-data handling that belongs to its own decision (it was an open question of the issue and is not made here).
3. **Limits are code defaults, not settings.** Nobody asked to tune them, and a settings screen would be one more thing to attack and test. They are one table in `entry_limit.rs`:

   | Entrance | Per address | Per login ID | Overall |
   |---|---|---|---|
   | Signup | 5 per 10 min | 5 per hour | 600 per hour |
   | Resubmission | 10 per 10 min | 10 per hour | 600 per hour |
   | App sign-in (failures only) | 50 per 10 min | the existing five-failure lock of 15 minutes | - |
   | Console sign-in (failures only) | 50 per 10 min | none (decision 4) | - |

   The sign-in limit per address is generous because offices share one address behind NAT. The recovery requests (password: per login ID; login ID: per name) got the draft values with issue #83: 5 per hour per address, 3 per day per ID or name and 200 per day overall, counted on every call whether or not the account exists. Their confirm endpoints have no limit of their own: they need the 256-bit secret of a challenge that lives two minutes.
4. **(changed) The console's sign-in gets no per-account lock.** The draft proposed five failures and 15 minutes per login ID. An account lock lets anyone keep an administrator out by typing wrong passwords for that ID, which is the worst target. The console is protected by the per-address limit, Argon2id's cost and the password policy; the existing app sign-in lock stays as it is. A distributed guess against one administrator is slowed only by that cost, which is accepted and recorded as a risk.
5. **What counts, and when it is checked.**
   - Signup and resubmission count **every call** (a rejected, duplicate or replayed one too), and the check comes first: before the idempotency lookup, any account lookup or any password hashing. The answer depends only on the counts, so a login ID that exists and one that does not get the same `429`. A refused call is not counted, so hammering does not extend the wait.
   - Sign-ins count **only failures** (`invalid_credentials`: wrong password, unknown ID, deleted account, expired temporary password). A correct sign-in, a pending, rejected or revoked account and a locked account do not count. An address over its limit is refused with `429` before any password is hashed, even with the right password.
   - A login ID is counted lower-cased and trimmed, and only its SHA-256 is kept in memory.
6. **The answer is the existing `429 too_many_attempts`** with `Retry-After` and `details.retryAfterSeconds`, the time until the oldest counted event leaves its window. The count is a sliding window.
7. **(changed) Counts live in memory**, as the issue recommended, with the application clock (so tests move time). A restart forgets them; that only lets a patient attacker start again and costs no database write per request. At most 20,000 counts are kept: expired ones are dropped hourly and when full, then the least recently touched; a flood of addresses therefore cannot grow memory, and the overall limit still holds. This assumes one server process, which is how the product is installed.
8. **Little is recorded, and no value.** The first time a limit is reached in a window, a warning is logged (the address for a per-address limit, never a login ID). The limit over all callers also writes **one** audit entry `entry.limit_reached` (entrance name, scope `all`, result `DENIED`) per window, outside any admin action because nobody is acting. No request, login ID or address is stored.

## Alternatives Considered

### Alternative 1: A database table of attempts
- **Pros**: Survives a restart; shared if there were several servers.
- **Cons**: A write per request on the doors an attacker hits hardest; a table to prune; locks the single SQLite writer under load.
- **Why not**: The product runs one process, and a restart only resets the counters.

### Alternative 2: A five-failure lock per login ID on the console too
- **Pros**: Stops password guessing against one account completely.
- **Cons**: Lets anybody lock out an administrator at will.
- **Why not**: Decision 4. The same trade-off is why a lock never ends a session ([ADR-0033](0033-console-current-password-lock.md)).

### Alternative 3: Limits editable on a settings screen or by environment
- **Pros**: Tunable per installation.
- **Cons**: More surface, validation, audit and tests for a value nobody asked to change; an easy way to switch protection off.
- **Why not**: Code defaults first; a setting can be added when an installation shows it needs one.

### Alternative 4: A rate-limiting library (`tower_governor` and similar)
- **Pros**: Less code of our own.
- **Cons**: Counts by request, not by outcome (sign-ins count failures only), cannot key on a login ID found in the body, and cannot do the first-trip audit.
- **Why not**: The rules here depend on the request's content and result.

## Consequences

### Positive
- Signup and recovery-style doors can no longer be used to flood the queue, probe IDs in bulk or guess passwords from one address, and the console's sign-in has its first limit.
- The answer never depends on whether a login ID exists.
- A wrong proxy setting shows up in the server information and the log instead of silently giving everyone one address or trusting a forged header.

### Negative
- People behind one NAT share an address: five signups per 10 minutes for a whole office is tight on an onboarding day (an administrator can wait or use another entrance). The limits are one table to change.
- Signup still answers `409` for a taken login ID, so IDs can be probed up to the limits; that was accepted for usability earlier ([`docs/user-approval.md`](../user-approval.md) section 5).

### Risks
- Wrongly listing a proxy that clients can reach directly lets them forge addresses; the default is loopback only and the list is shown in the server information.
- A distributed guess against one console account is limited only by Argon2id and the password policy (decision 4).
- Counts are lost on restart and are not shared between servers.
