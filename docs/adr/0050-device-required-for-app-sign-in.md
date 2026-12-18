# ADR-0050: The linked client must have a registered device to sign in, and a replaced device is reset by an administrator's decision

**Date**: 2026-12-18
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (follow-up to issue #94)

Amends [ADR-0049](0049-app-number-matching-second-factor.md) decision 3 (registration moves from a settings button to the sign-in itself, and a registered device is required unless an administrator switches the requirement off) and [ADR-0013](0013-remove-offline-lease-and-device.md) (the login and refresh requests carry the device's ID again). The number-matching rules of ADR-0049 (decisions 2, 4–10) and the method switch of its decision 11 stand; this ADR adds a second switch beside it (decision 9).

## Context

ADR-0049 made the device an optional extra: a person who never registers one still uses every server function, and the device protects only the number-match approvals. That leaves a gap the owner pointed out. A server-linked client exists only to reach this server (users, skills, sharing); where the server is not offered the client has nothing to do, so no installation needs to work without it. The password alone therefore still opens the skills, sharing and everything else from any computer, and "a valid device" means nothing outside approvals. Mail, SMS and new-device notifications (issue #93 and later) also need to know which device a sign-in came from.

The product has no deployed users or released client yet, so a rule that applies to every sign-in costs no migration.

## Decision

1. **A device is required to use the server, while the requirement is on (decision 9; it is on by default).** From the app's side: `POST /v1/synapse-lab/auth/login` and `POST /v1/synapse-lab/auth/refresh` succeed only for an account that has a registered device and only from the client that holds its `deviceId`. This applies to every account that signs in with the client, including accounts that hold an admin role; the number-match approvals of ADR-0049 still exclude admin-role accounts. The console sign-in (`/admin/api/auth/login`) is not affected: it is a web page, not the client, and an administrator may never run the client.
2. **The ID is the one of ADR-0049**, made by the client, 43 characters, kept in the OS secure store per server origin and login ID, stored by the server only as a SHA-256, never logged, audited or returned. The format check and the retry rule (the same ID again is `200`) are unchanged. No environment information (MAC address, OS kind, computer kind) is sent or collected.
3. **Sign-in sends the ID, and the answer tells the client what is missing.** The login body is `{loginId, password, deviceId}`; the refresh body gains `deviceId`. A missing or malformed `deviceId` is `400 validation_error`. The checks run in this order, so nothing about the account is shown before the password is right:
   1. wrong password, unknown or deleted account: `401 invalid_credentials`, as today, with the same timing;
   2. account status (`account_pending`, `account_rejected`, `account_revoked`, dormant) as today;
   3. `password_change_required` as today, with its one-time `changeToken`. Changing the password with that token while the requirement is on answers `204 No Content` and issues no session: the client signs in again, and the device check happens then. An administrator's temporary password therefore never registers a device by itself (changing it from a signed-in session still returns a session, as that session already passed the device check);
   4. no device registered: `403 device_registration_required`;
   5. a device registered but not this one: `403 device_mismatch`;
   6. otherwise the session is issued.

   Both `403` answers carry a one-time `registrationToken` that lives for 10 minutes, authorizes only the two calls of decisions 4 and 5, and is stored as a hash like the `changeToken`. They also carry, for `device_mismatch`, `details.deviceName` and `details.registeredAt` (so the person sees which PC holds the account) and `details.resetRequest` (the state of a pending or just-decided request of decision 5, or absent). Refresh answers `403 device_mismatch` **without** rotating the token or revoking the family: a refresh token copied to another computer stops working there and the owner's own client is not signed out by it. The access token (10 minutes) is not bound to the device and is not checked per request; no request carries the ID in a header.
4. **Registration is a prompt at the first sign-in.** For `device_registration_required` the client shows a required "register this PC" dialog with a suggested name, and calls `POST /v1/synapse-lab/auth/device` with `{registrationToken, deviceId, deviceName}`. The answer is `201` with the same body as a successful login (a session), and registering the same ID again is `200` (a lost answer is repaired by sending it again). The password is not asked again: it was just checked, and `registrationToken` proves it. The registration is audited (`two_factor.device_registered`, with `via: sign_in`). `POST /two-factor/device` (registration from the client's settings, with the password) of ADR-0049 **stays** for the time the requirement is off (decision 9), when a device is a choice and a person registers it on purpose; its rules are unchanged. `GET /two-factor/device` gains `required` (is the requirement on) and the release stays.
5. **Replacing a device: the person asks, an administrator decides.** For `device_mismatch` the client offers "I cannot use the registered PC" and calls `POST /v1/synapse-lab/auth/device/reset-request` with `{registrationToken, reason}` (1 to 500 characters, one pending request per account; a second one is `409 device_reset_request_pending`). The client can ask the state again by signing in, which returns it in `details.resetRequest` (`PENDING`, or `REJECTED` with the reason). In the console:
   - The request is a new kind, `기기 초기화`, of **사용자 결재**: it shows the person's name, login ID, department, the registered device's name and date, the time asked and the reason. It is decided by `SystemAdmin`, `UserAdmin` and the user-kind **deputy approvers** (ADR-0009), like a signup. Unlike deletion requests, the owner chose to let deputies answer so a person is not left waiting while the administrators are away; the identity check below is what protects it.
   - **Approve** needs recent re-auth and an optional comment; **reject** needs a reason. Approving does what the administrator's direct reset already does (ADR-0049 decision 3): the device is removed, waiting challenges end and the lock clears; and, because a signed-in client would otherwise keep its session, every app session of the account ends. The audit is `two_factor.device_reset` with `via: request` and the request's ID, in the same transaction. The person then signs in again and meets the registration dialog of decision 4.
   - The direct reset button in the user's detail stays for the administrator who has already verified the person (a phone call, in person).
   - The administrator is expected to confirm the person's identity outside this system before approving; the screen says so.
6. **Release stays, and now means "sign in again elsewhere".** `POST /two-factor/device/release` with the registered ID removes the device and ends every app session of the account. It is the self-service route for a person whose old PC still works: release there, sign in on the new PC, register. It is shown in the client's settings with that explanation.
7. **Number matching is unchanged but simpler.** While the requirement is on, every account that has signed in has a device, so `409 two_factor_device_required` can only be seen by an approved account that has never signed in. The `설정 > 인증` method switch of ADR-0049 controls the number match only; it never turns the device requirement off.
8. **Direct device replacement by the old client (a number matched between the new and the old PC) is not part of this ADR.** The token and the request table of decision 5 do not stand in its way.
9. **The requirement has a switch, `기기 등록 필수`, on by default.** It sits in `설정 > 인증`, in a `기기` section above the methods, beside the method switches and in the same stored setting (one version, one audit event `settings.two_factor_update`). The reasons are practical: the server may be deployed before a client that sends `deviceId` exists, and everyone is locked out if the client misbehaves, so the owner of the server must be able to lift the requirement without a code change.
   - Only `SystemAdmin` changes it, with recent re-auth. **Switching off needs a reason** (1 to 500 characters); switching on needs none. The screen shows how many accounts have a device and how many do not, and warns before switching on that the unregistered ones meet the registration dialog at their next sign-in or refresh (an open session at its next refresh).
   - **While off:** `auth/login` and `auth/refresh` neither require nor check `deviceId` (one that is sent is ignored, not even format-checked); registered devices stay and number matching works for the accounts that have one; registration is a choice, made from the client's settings with `POST /two-factor/device`; the release works as before. Reset requests of decision 5 can still be made and decided (an administrator may be preparing for switching on); `device_registration_required` and `device_mismatch` are not returned.
   - **Switching on does not end open sessions.** They end at their next refresh with `device_registration_required` or `device_mismatch` (without a token: the client signs in with the password to get one). Switching off or on never touches stored devices.
   - The console shows `기기 등록 필수: 꺼짐` as a standing note on the `인증` screen (and in the server information) while it is off, so it is not left off by accident.
10. **The registered device is told of a request and can withdraw it (decided 2026-12-18).** When a reset request is accepted, the same transaction writes one inbox notification (`device.reset_requested`, reference `{type: "device_reset", requestId}`) for the account. Inbox reading needs a session, and sessions exist only on the registered device, so it reaches that device and no other; once the device is reset there is no one to tell, and nothing is sent for registration, approval, rejection or completion (the person sees those at sign-in, and the history and the audit keep them). The text names only the time: never the reason or the computer that asked. `GET /two-factor/device` gains `resetRequest {id, requestedAt}` while one waits, and `POST /two-factor/device/reset-request/withdraw` with the registered `deviceId` ends it as `WITHDRAWN` (`204`; a wrong ID is `403 two_factor_device_mismatch`; none waiting is `409 device_reset_request_closed`; audit `two_factor.device_reset_withdrawn`). The password alone cannot withdraw, so a thief cannot cancel the owner's own request. The person who asked may ask again; no waiting period is added, because an attacker who holds the password could also ask again after a rejection. The notification does not need the number-match switch (it is a device matter, not a number match).
11. **Nobody decides their own request, and an administrator account's request is decided by a `SystemAdmin` only.** This is the rule for every user-account change (CLAUDE.md invariants), applied to resets: the requester's own approve and reject are `403 self_action_forbidden`; a `UserAdmin` or a deputy deciding the request of an account that holds an admin role is `403 privilege_escalation_forbidden` (as with password reset). The admin list marks such requests (`requesterIsAdmin`); the detail disables both buttons and says who decides. The planned routes for an administrator who changes PC: release on the old PC (no decision needed); if the PC is lost, another `SystemAdmin` decides. **Two or more system administrators are therefore expected in operation**; the console sign-in does not depend on the device, so a sole administrator who loses the PC keeps working in the console but cannot use the client until a second system administrator exists. A server-host command for that case (`reset-device`, like `bootstrap-admin`) is not part of this ADR; add one by a new ADR if the situation appears in operation.
12. **The client keeps `deviceId` only in a secure store that seals it.** With Electron that is `safeStorage` (macOS Keychain, Windows DPAPI): the client stores `deviceId` only when the sealing kind is `os-keychain`, never in the plain fallback that other secrets may use, because a copied plain file would impersonate the device. Where sealing is unavailable the client does not sign in with the linked server and tells the person why (a locked or blocked keychain gives the same answer). Keeping it in memory only is wrong: every start would make a new ID and a reset request.

## Alternatives Considered

### Alternative 1: Keep the device optional (ADR-0049 as accepted)
- **Pros**: No change to sign-in; no way to be locked out by losing the PC.
- **Cons**: The device guards only approvals. The password alone still opens skills and sharing from any computer, and nothing can tell a known PC from a new one.
- **Why not**: The owner wants a registered device to be a condition of using the server.

### Alternative 2: Send the ID in a header on every request and check it each time
- **Pros**: Every call is checked; a stolen access token from another PC stops working at once.
- **Cons**: The secret is exposed on every request (logs, proxies, traces) and compared on each call; the access token is short-lived already (10 minutes) and refresh now checks the device.
- **Why not**: The gain is at most a few minutes of a stolen access token; the cost is the secret's exposure.

### Alternative 3: Bind the session to the device in the database and check it on every request
- **Pros**: The server knows which device each session came from; revocation by device is easy.
- **Cons**: A per-request lookup and a migration for every protected route, with the same exposure limit as alternative 2 unless the ID is also sent.
- **Why not**: Checking at sign-in and refresh gives the same protection against a password or refresh token used elsewhere. Revisit if notifications need the device of a session.

### Alternative 4: A key pair per device and signed requests
- **Pros**: A stolen token or database is useless without the private key.
- **Cons**: A heavy client; ADR-0012 removed device keys because nothing needed them.
- **Why not**: Out of proportion to the threat; the random ID of ADR-0049 covers the stolen-password case.

### Alternative 5: Replace by number between the new and the old PC first
- **Pros**: The best experience when the old PC is at hand; no administrator.
- **Cons**: It does not help after a loss, a failure or a reinstall that lost the ID, so the administrator route is needed anyway.
- **Why not**: Done first, it would still need alternative-less loss handling. The administrator route covers every case and is smaller; the number route comes later (decision 8). Release (decision 6) already covers the person with a working old PC, with one extra step.

### Alternative 6: No request queue; the person phones the administrator who presses the existing reset
- **Pros**: Nothing to build.
- **Cons**: No record of why, no screen for the administrator to check the applicant, no reply to the person, and the owner of the old device is never told.
- **Why not**: The reason and the audit are the point of the request.

### Alternative 7: No switch; the requirement is always on
- **Pros**: One state to test and explain; nobody can leave the server weaker by mistake.
- **Cons**: A server deployed before its client, or a client that fails to send the ID, locks every account out, and lifting it needs a new build.
- **Why not**: The first version of this ADR chose it; the owner preferred a switch guarded by role, re-auth, a reason and an audit record.

## Consequences

### Positive
- A password alone no longer opens the server from an unknown computer, and a refresh token copied elsewhere is useless.
- The device is a fixed part of the account, so notifications, new-device warnings and #93's channels can rely on it.
- Loss and replacement have one clear path with a record, and deputies can answer it when the administrators are away.

### Negative
- A person without their registered PC cannot use the server until an administrator answers. Waiting time is a cost of this decision until #93's mail or SMS can confirm the person without an administrator.
- One device per account: a person who works on two computers has to release and register each time they switch, or ask for a reset.
- The login and refresh requests, their tests and the simulator change. The registration endpoint of ADR-0049 stays for the time the requirement is off, so the client has two ways to register (sign-in dialog, settings) behind one handler of the device row.

### Risks
- **First registration by someone holding the password** is still possible before the owner's first sign-in, and now happens at every new account's first sign-in. The password is the one the person chose at signup, a temporary password never registers (decision 3.3), and the registration is audited and can be undone by a reset. An inbox notification on registration is not sent: it would reach only the device that just registered; the audit and the user's history show it.
- **An administrator or deputy approves a stranger's request.** The screen shows the registered device and the reason and tells the decider to verify the person elsewhere; the audit names the decider. Deputies are included by the owner's choice, so a deputy account taken over can hand over another account; the identity check outside the system is the control, and the limits of ADR-0009 (a deputy decides only requests of its kind, never its own) apply.
- **Lock-out of everyone if the administrators are unavailable** is the same risk as for password resets; ADR-0009's reasoning for a long absence applies, and the direct reset by any `UserAdmin` or `SystemAdmin` remains.
- **The switch left off.** With the requirement off the password alone opens the server again. Switching off is `SystemAdmin` only, with re-auth and a reason, audited, and the screen keeps saying it is off.
- **A stolen access token** works for up to 10 minutes on any computer (decision 3). Bounding it further is alternative 2 or 3.

## Work that follows

1. Server: login and refresh with `deviceId`, the two `403` answers, `registrationToken`, `POST /auth/device`, the reset request table and its calls, session end on release and reset; the switch of decision 9 (`POST /two-factor/device` stays for the time it is off).
2. Contract (`utoipa`, `contract/openapi.json`), contract tests, and the simulator: every scenario signs in with a `deviceId`; new scenarios for registration, mismatch, refresh from another computer, request, approval, release.
3. Console: the `기기 초기화` kind in 사용자 결재 (list, detail, approve with re-auth, reject with reason), and its summary count.
4. Documents: [client-integration-auth.md](../client-integration-auth.md) (login, refresh, 7.7, acceptance), [user-approval.md](../user-approval.md), [design-console.md](../design-console.md), `TESTS.md` (`TEST-2FA-001`, `TEST-2FA-010`, new IDs), and the notes in ADR-0013 and ADR-0049.
5. Decisions 10 to 12: the notification and withdraw route (`TEST-2FA-018`), the self and privilege rules with the console guard (`TEST-2FA-019`, `TEST-2FA-017`), and the secure-store rule in client-integration-auth.md 7.7.
6. The client's rules for the required dialog, the secure store, the pending ID and the screens of decisions 4 to 7 go into client-integration-auth.md 7.7.
