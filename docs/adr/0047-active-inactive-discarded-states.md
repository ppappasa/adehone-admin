# ADR-0047: Show users, skills and groups as active, inactive or discarded, and deactivate unused accounts

**Date**: 2026-12-17
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #88)

## Context

Managed users and skills carried several words for their state (approved, approval revoked, deleted), and an account that nobody used stayed usable until an administrator noticed. The owner asked for three states only — active, inactive (reversible) and discarded (removed, kept in lists for the record) — the same for groups, and for accounts to become inactive on their own after a period without use.

## Decision

### States

1. Administrators see **활성화**, **비활성화** and **폐기** for users, skills and groups. Stored account values do not change: `ACTIVE`, `REVOKED` and `DELETED` are only shown under the new names. `PENDING` and `REJECTED` remain signup states. Version blocking, the temporary sign-in lock and the skill access switch stay separate attributes.
2. `users.revoked_reason` records who made an account inactive: `ADMIN` or `INACTIVITY`. Discarding happens only as before, by an approved deletion request or an administrator's forced delete.

### Automatic deactivation

3. An `ACTIVE` account becomes inactive when the latest of app sign-in, console sign-in, app token refresh, approval and reactivation is older than the period. An hourly job does it, and sign-in and token refresh check before they record new activity.
4. The period is 15, 30, 60 or 90 days, default 30. Only `SystemAdmin` changes it, with a reason and recent reauth, and it applies to existing accounts.
5. The last `SystemAdmin` and leaders of any group that is not removed are exempt.
6. It ends sessions and deputy appointments like a revocation, writes the history step and audits `user.auto_deactivate` in the same transaction. There is no advance notice.

### Activation requests

7. Sign-in of an account made inactive this way answers `403 account_dormant` after the password matched. The holder sends a request with a reason, proving the account with login ID and password; wrong passwords count toward the sign-in lock.
8. `SystemAdmin`, `UserAdmin`, a user deputy or the leader of an active group the account belongs to approves or rejects it. Approval restarts the period. A rejection needs a reason, shown at the next sign-in. Accounts with an admin role are decided by `SystemAdmin` only.
9. An account an administrator made inactive has no request; an administrator activates it again.

### Skills

10. An inactive skill is hidden from the catalog and takes no new install, new version or approval. Its owner and whoever already downloaded it can keep using and downloading it; the status query answers `skillState: DISABLED`.

### Groups

11. An inactive group keeps its members and leader but has no effect: its group skills are not offered through it, its leader has no role (administrators decide its pending requests) and signup does not offer it. `SystemAdmin` or `UserAdmin` switches it, with a reason.

## Alternatives Considered

### Alternative 1: Rename the stored status values
- **Pros**: code and screens use the same words.
- **Cons**: every query, the API contract and a data migration change for wording only.
- **Why not**: the three states map one to one onto the values already stored.

### Alternative 2: Remove installed copies when a skill becomes inactive
- **Pros**: a skill under review stops being used at once.
- **Cons**: the server cannot delete files on a user's machine; only a client that asks for status could.
- **Why not**: the owner chose to block new installs only. Blocking a version remains the way to stop use.

### Alternative 3: Let anyone reactivate by signing in
- **Pros**: no work for administrators.
- **Cons**: deactivation would protect nothing against a stolen password of a forgotten account.
- **Why not**: the owner asked for an approval.

### Alternative 4: Count from the last sign-in only
- **Pros**: one column already exists.
- **Cons**: a linked client that stays signed in refreshes its token for weeks without signing in.
- **Why not**: an account in daily use would be deactivated.

## Consequences

### Positive
- One set of state words, and accounts nobody uses stop being usable without anyone watching.
- Inactive accounts, skills and groups can be restored without losing data.

### Negative
- Token refreshes were not recorded before, so at upgrade (`0029_status_lifecycle.sql`) every `ACTIVE` account starts counting from the upgrade.
- A person returning from a long leave waits for an approval.

### Risks
- A server with one rarely used administrator besides the last one loses that administrator's account; the last `SystemAdmin` can activate it.
- The linked client does not exist yet. It must treat `account_dormant` as a sign-in refusal and send the user to the console sign-in page, where the request form is.
