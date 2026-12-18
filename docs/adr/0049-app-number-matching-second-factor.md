# ADR-0049: Approve sensitive web actions and account recovery by matching a number in the linked client

**Date**: 2026-12-18
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #94)

Amends [ADR-0013](0013-remove-offline-lease-and-device.md) (a device record returns, for approvals only) and decisions 6 and 7 of [ADR-0044](0044-open-account-pages-and-recovery.md) (recovery gains a self-service step that needs neither an administrator nor mail). The mail and SMS channels of issue #93 are not designed here; this ADR leaves the place for them.

Decision 3 is further amended by [ADR-0050](0050-device-required-for-app-sign-in.md) (accepted): the device is registered by a prompt at sign-in, is required to use the server, and a changed device goes through an administrator's decision. The rest of this ADR stands.

## Context

Some installations cannot send mail or text, yet a person who changes their own details on the web (issue #82), forgets a password or forgets a login ID (issues #83, #78) should be able to finish without an administrator. The server has no second proof of who is asking. The linked client is the one thing a person already holds and is already signed in to, so it can be that proof. External one-time-password apps are not supported: a second kind of factor doubles the flows, settings, loss recovery and support cost.

Facts the design rests on:

- ADR-0013 removed devices, so an app session proves only a password, and a thief with the password has such a session too. A second factor that any session can approve proves nothing.
- ADR-0044 requires every open recovery answer to be the same for every input, so no account, contact or device can be probed.
- The open recovery endpoints are built only after per-address and per-ID limits exist (issue #97). The web sign-in of ordinary users (issue #82) is not designed yet.
- Console accounts that hold an admin role keep the console's own password re-check (ADR-0024, ADR-0033). The server refuses to issue a challenge for such an account (`403 two_factor_not_available`, also for an account that is not `ACTIVE`), and for an account with no registered device (`409 two_factor_device_required`); the web page then falls back to its existing path.

## Decision

1. **What it is for.** A second factor for three purposes: `profile_change` (a signed-in web user changes their own details, issue #82), `password_recovery` and `login_id_recovery` (the open pages of ADR-0044). It is **not** a second step of signing in: sign-in at the client and on the web stays password only. Accounts that hold an admin role are excluded and keep the console re-check; accounts without a registered device, and people without a signed-in client, use the administrator request of ADR-0044. The page always offers that request, at every step.
2. **A number shown on the web, typed into the client.** The server makes a one-time challenge with a random four-digit number (`0000`–`9999`, from the system random source) and shows it only to the web page that asked, together with a **[Confirm]** button. The page does not poll and holds no socket. The client lists the account's waiting challenges, shows what is being asked (see 8), and the person types the number they read on the web. The server checks the number, marks the challenge approved, and only then does the person press **[Confirm]** on the page, which asks the server once; the server runs the original action if the challenge is approved and answers "not yet" if it is not.
3. **One registered device per account, with an ID the client makes.** The client makes a random 256-bit `deviceId` (32 bytes from the system random source, URL-safe base64 without padding, 43 characters) when the person registers, keeps it in the OS secure store, and sends it to the server. The server never makes or returns the ID. It checks the format (43 characters of `A-Za-z0-9_-` that decode to 32 bytes, not one repeated byte), stores only the SHA-256 and a display name, and never logs, audits or returns the value. Approving needs the access token **and** the matching `deviceId`, so a session started on another computer with a stolen password cannot approve its own challenge.
   - **Registration is the person's own act.** It is a button in the client's settings, needs the current password (counted with the app sign-in lock, like `auth/password`) and an account with no device, and is never done at sign-in. The login request and response do not change, and the client sends no environment information (MAC address, OS kind, computer kind): the server could not check it, anyone who knew it could copy it, and ADR-0012 and ADR-0013 removed such data on purpose.
   - **Retrying is safe.** The client keeps the new ID in the secure store as "pending" before it sends the request and marks it registered when it gets `200` or `201`. A lost answer is repaired by sending the same ID again, which answers `200`. That is why the client makes the ID: a server-made ID that was stored but never received could neither be sent again nor released.
   - **A registered device is never overwritten by a password.** A different `deviceId` gets `409 two_factor_device_exists` even with the right password, a release with a different `deviceId` gets `403 two_factor_device_mismatch`, and signing in from another computer changes nothing. A thief with the password therefore cannot take the place of the owner's device. The device changes only when (a) the owner releases it from the client that holds the ID, or (b) an administrator resets it.
   - **A new installation has a new ID.** It cannot register while the old one is registered: release from the old client first, or ask an administrator. The client keeps the ID per server origin and login ID through sign-out, a password change and a password reset, because the device belongs to the person and not to a session. It deletes the ID after a release, and when the account is deleted.
   - **An administrator resets a device after a loss** (`UserAdmin` or `SystemAdmin`, reason, recent re-auth, audit). A reset ends the account's waiting challenges and clears the lock; it does not touch sessions or the password. After it the person registers a new ID from their client.
   - The first registration wins: a thief who registers before the owner has is the risk of this ADR (see Risks); the audit record and the administrator reset are the answer.
   - The device is not tied to sessions, the login body or any lease; ADR-0013's removal of those stands.
4. **Limits.**

   | Rule | Value |
   |---|---|
   | Life of a challenge | 120 seconds to approve; after approval 60 more seconds to press Confirm, never more than 180 seconds from issue |
   | Wrong numbers per challenge | 3, then the challenge is closed |
   | Wrong numbers in a row per account | 5 in a row (re-issuing does not reset them) lock approving for 15 minutes; a success resets to 0 |
   | Re-issuing | at least 30 seconds apart, at most 5 per 10 minutes |

   The lock is on the device row, apart from the app sign-in lock and the console's current-password lock (ADR-0033): a wrong number never touches either. While locked, approving is `429 too_many_attempts` with `retryAfterSeconds`, even for the right number; denying is always allowed; nothing ends a session. The answer that reaches a limit is itself the refusal, and wrong numbers carry `details.failedAttempts` and `maxAttempts` as in ADR-0033. The number is checked after the device, in constant time; a wrong device is refused without counting.
5. **How the client learns of a challenge, without push or polling.** `POST session/status` (about every 60 seconds) also carries `pendingTwoFactor`, the count of waiting challenges. The client also lists them when its window gains focus and from a refresh button in its two-factor screen, never more often than every 3 seconds; the server refuses a list requested within 2 seconds of the last one for the account with `429 too_many_attempts`, from memory, with no database write. There is no FCM/APNs, short polling, SSE or long polling.
6. **A challenge is bound to its action.** A challenge is used once and is closed when it is used, denied, expired or failed. For an action the page carries (`profile_change`), the server stores an HMAC of the purpose and the canonical changed fields, and the page sends the same fields again with the confirm; a different value is `409 two_factor_action_mismatch` and uses nothing up. The server therefore stores no new value for the change. Recovery has no carried action: confirming returns the result.
7. **Recovery.**
   - `POST /v1/synapse-lab/recovery/password` takes login ID and name; `POST /v1/synapse-lab/recovery/login-id` takes name and department. A real challenge is made only for an `ACTIVE` account with no admin role, a registered device and no lock, and, for the login ID, only when exactly one `ACTIVE` account matches. Every other input gets a **decoy** challenge: a stored row with no account, the same answer shape, the same number format and the same life. Open pages never see a "denied" or "failed" state, only "waiting" and then "expired", so a person who denies a request, or an input that matches nothing, look the same. These two endpoints are not opened before issue #97's limits (per address, per submitted ID, overall) exist; the per-input limit applies whether or not the account exists.
   - The confirm of `password_recovery` issues a temporary password through the existing administrator reset (24 hours, change forced, every app session ended, `password_change_required` at the next sign-in, which is the "reset screen" the person is taken to) and shows it once. The confirm of `login_id_recovery` shows the login ID. Both answers are `no-store`, are never logged or audited as values, and are not repeated: a second confirm is "expired".
   - The two pages say that the person must be signed in to the client, that the number shown is typed there, and that a request they did not make is to be refused. `signup-settings` gains `recoveryChannels` (`["app"]` now; ADR-0044 decision 7 adds `email` and `sms` when issue #93 exists). The administrator request stays on both pages.
8. **What the client shows.** For every challenge: the purpose in words, the names of the fields about to change (never their values), the time asked, a number field, **Approve** and **I did not ask for this** (deny). The text for `profile_change` says the number is the one on the web page of the person's own change; for recovery it says to enter the number only if they just asked for it. Nothing shows the number itself.
9. **Short-lived storage.** Challenges are rows of their own (`two_factor_challenges`), not notifications (ADR-0019, ADR-0036). A row stores the HMAC of the number (keyed from the master key, bound to the challenge ID), the hash of a random web secret that authorizes the confirm, the status, the counters and the times. An expired row is never accepted and is swept ten minutes after expiry, lazily when a new one is made and by a later background job. The plain number and web secret exist only in the answer to the page, are zeroized after use, and are never written to a log, an audit record or a database column.
10. **Audit.** In the same transaction as the change, without values: `two_factor.device_registered`, `device_released`, `device_reset` (administrator, with reason), `challenge_issued`, `challenge_approved`, `challenge_denied`, `challenge_failed`, `locked` and `challenge_used`, and `settings.two_factor_update` for the switch, with the purpose, field names (not values), wrong-number counts and the lock time. A recovery that issues a temporary password or shows an ID is audited as `user.password_recovery` or `user.login_id_recovery` with the way (`two_factor`). Decoy challenges, wrong inputs and `429` refusals are not audited row by row.
11. **One settings screen, one switch per method, built to take mail and SMS later.** `설정 > 인증` (`SYSTEM_ADMIN` only, after `접근 정책`) lists the verification **methods**; each row is a name, a short explanation (`InfoTip`), a `ToggleSwitch` and, when it applies, a note on what must be set up first. Only one row exists now, `app` (number matching). The rows for `sms` and `email` are **not built and not shown**; they are added when issue #93's connection screens exist, as new rows of the same list, not as a redesign.
   - **Method keys are fixed now**: `app`, `sms`, `email`. Settings are stored per method in the `policies` entry `two_factor_methods` (a JSON map of method to on/off, with a `version`) and challenges carry their `method` (`app` today). A method is **available** when it can work: `app` always; `sms` and `email` only when their connection (`설정 > 연동`, issue #93) is saved and its test send passed, so their switches stay off and disabled with the reason ("set up the connection first") until then. The connection settings themselves (SMTP host, SMS gateway, secrets) belong to issue #93's menu and never to this screen.
   - **Change rules**: `SYSTEM_ADMIN` only, recent re-auth, `version` locking, audited in the same transaction as `settings.two_factor_update` (method, from and to, the reason). **Turning a method off needs a reason** (1 to 500 characters), as for skill access (ADR-0011); turning it on does not.
   - **Off means**: no new challenge of that method is made; waiting ones end; registered devices and their data stay, so turning it on again needs no new registration; `GET /two-factor/device` says `enabled: false` and `POST /two-factor/device` is `403 two_factor_disabled`; the open recovery pages stop offering the method (`recoveryChannels` is the list of methods that are on **and** available, in the order `app`, `sms`, `email`) and show only the administrator request when the list is empty. The default is on, because nothing happens until a person registers a device.
   - **Not settable**: the numbers of decision 4 (four digits, 120 seconds, 3 tries, 5 in a row, 15 minutes, re-issue limits) are fixed in code. They are security rules, and a weaker value chosen by an administrator would make the protection depend on the installation. Changing them takes an ADR.
   - The screen also shows how many accounts have a registered device, so an administrator sees the effect before turning the method off. The per-account device reset stays in the user's detail (decision 3), not here.

## Alternatives Considered

### Alternative 1: Let any session of the account approve
- **Pros**: No device to register, lose or reset.
- **Cons**: A stolen password gives a session, and the session approves its own challenge.
- **Why not**: It adds a step that proves nothing.

### Alternative 2: A public key per device (sign the challenge)
- **Pros**: The server stores nothing secret; a stolen database does not help.
- **Cons**: The client must keep a private key and sign; ADR-0012 removed device keys because nothing needed them.
- **Why not**: A hashed random 256-bit ID gives the same protection against the case that matters (a session without the installation) with far less client work. Revisit if approvals ever protect more than recovery and own-details changes.

### Alternative 3: External one-time-password apps beside the number match
- **Pros**: Works without our client.
- **Cons**: A second flow (typing a code vs. waiting), second set of settings, loss recovery and support.
- **Why not**: The owner chose a single method built on the client.

### Alternative 4: Push notifications or short polling to reach the client
- **Pros**: The prompt appears at once.
- **Cons**: Needs FCM/APNs or constant load; an on-premises, closed-network install may have neither.
- **Why not**: Focus, a refresh button and the existing 60-second status call are enough for a person who is looking at both screens.

### Alternative 5: Show denial and failure on the open pages
- **Pros**: A person sees at once that the request was refused.
- **Cons**: A requester learns that the account exists, has a device and that its owner just denied; a decoy never produces it.
- **Why not**: ADR-0044 forbids probing. The page only says that it was not approved in time.

### Alternative 6: Put the new value in the app's prompt
- **Pros**: The person can check exactly what would change.
- **Cons**: The value (an email or phone number) would have to be stored for the challenge's life, sealed, to show it.
- **Why not**: Field names suffice for now and no new personal data is stored; revisit with the #82 design.

### Alternative 7: The server makes the device ID and returns it once
- **Pros**: The server guarantees 256 bits of randomness; the client has less to write and no pending state.
- **Cons**: If the answer is lost after the server stored the hash, the device is registered but the client has no ID, so it can neither be sent again nor released, and only an administrator reset repairs it. Replaying the answer would mean keeping the plain ID, against the hash-only rule. The answer then also carries a secret and needs its own no-log rule and test.
- **Why not**: The owner chose a client-made ID (2026-12-18). Safety against the threat in this ADR is the same; the client-made ID wins on retry and loss recovery. The server checks the format instead of making the value.

### Alternative 8: Register at sign-in from environment information and replace the device when the person signs in elsewhere
- **Pros**: No extra step for the person; a changed device is noticed at sign-in.
- **Cons**: A thief signing in with a stolen password becomes the approving device, and the notice reaches the owner only after the change. The information (MAC address, OS, computer kind) is sent by the client, so the server cannot verify it and anyone who knows it can copy it; macOS and mobile systems hide or randomize the MAC address. A person with two computers would swap the device at every sign-in.
- **Why not**: It lets the password alone take over the second factor, which is the case issue #94 rules out ("a new device must not overwrite an existing one with the password alone").

### Alternative 9: No settings screen, or a screen of numbers an administrator can change
- **Pros**: Nothing to build; or every installation tunes the limits.
- **Cons**: Without a switch an administrator cannot stop the feature once people register devices, and mail and SMS would each need a new screen shape. Editable limits let one installation run weaker than the rest.
- **Why not**: A switch per method is the least that gives control and a place for the later methods; the limits are rules, not preferences.

## Consequences

### Positive
- Recovery and own-details changes work with no mail or SMS set up, and without an administrator when the person's client is signed in.
- A stolen password alone cannot approve, and an open page cannot tell a stranger whether an account, device or approval exists.
- The same challenge, limits and audit later serve the mail and SMS channels.

### Negative
- A device record returns after ADR-0013 removed it, with a register, release and reset flow for the client, the server, the console's user detail and the simulator.
- A person who reinstalls the client without releasing the device needs an administrator.
- Four-digit numbers are weak by themselves; the safety is in the three-try close, the five-in-a-row lock and the requirement of a registered device.

### Risks
- **Tricking the owner**: an attacker who knows a login ID and name starts a recovery and asks the owner to "read out the number" or to type it. The client's text says to enter a number only for a request the person just made. The server has no trusted client address yet (issue #97), so the prompt cannot say where the request came from. The three-try close, the lock and the audit limit the damage, and an administrator can reset the device.
- **First registration by a thief**: whoever holds the password before the owner has registered a device can register one. The registration is audited and the administrator reset undoes it; telling the owner (an inbox notification) is left to the implementation issues.
- **Prompt flooding**: re-issuing limits cap it for a real account; for recovery, the per-input limit of issue #97 applies, which is why the endpoints wait for it.
- **Deputy approvers** are ordinary accounts here and can recover this way; taking over one gives approval power. As for every change to an account that holds a deputy role, only `SystemAdmin` may reset such an account's device, not `UserAdmin` ([ADR-0009](0009-deputy-approvers.md)).

## Work that follows

Implementation is split by issue and is not part of this ADR: (a) device registration, challenges, the client API and the simulator (`tools/linked-client-sim`), with contract tests and no web consumer yet; (b) the console's user detail and device reset, and `설정 > 인증` with its API; (c) recovery on the open pages, after issue #97; (d) `profile_change`, with issue #82; (e) the client. Each keeps `tests/contract/` and the simulator enough to verify the server alone.

## Open items for the implementation issues

- **Device transfer**: a new client asks, and the old client approves by matching a number, so a person whose old device still works needs no administrator. Not decided and not in this ADR; until then a changed device means a release from the old client or an administrator reset.
- **Telling the owner**: an inbox notification (ADR-0019) when a device is registered, released or reset, to answer a thief who registers first.
- **Mail and SMS methods**: their rows, availability rule and connection screens are built with issue #93. Which method a person is offered when several are on, and the code format of the mail and SMS methods (a code typed on the web instead of a number typed in the client), are decided then.
- **Four-digit numbers** stay by decision of issue #94; widening to six digits is a one-line change of the number format if the owner wants it later.
- **Client rules** for the pending state, the stored ID and every screen are written in [client-integration-auth.md](../client-integration-auth.md) 7.7, which is the document the client is built from.

**Update (2026-12-18, [ADR-0051](0051-mail-smtp-connection.md))**: the mail connection of issue #93 is built (`설정 > 연동`, `GET /admin/api/settings/mail`). Its `available` flag is what the `email` row will read; the row, the code format and the SMS connection are still to come.
