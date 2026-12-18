# Architecture Decision Records

| ADR | Title | Status | Date |
|-----|-------|--------|------|
| [0001](0001-rust-backend-and-react-console.md) | Use Rust (axum + SQLite WAL) backend and embedded React + Vite admin console | accepted | 2026-12-03 |
| [0002](0002-server-contract-and-orca-bundle-format.md) | Define a server-authoritative OpenAPI contract while reusing Orca bundle format v1 | accepted | 2026-12-01 |
| [0003](0003-opaque-sessions-and-ed25519-lease.md) | Use opaque DB-verified sessions, separate admin cookies, and Ed25519 offline leases | accepted (offline lease superseded by [0013](0013-remove-offline-lease-and-device.md), idle timeout amended by [0023](0023-configurable-admin-idle-timeout.md)) | 2026-12-01 |
| [0004](0004-envelope-encryption-and-hpke-delivery.md) | Use AES-256-GCM envelope encryption and X25519 HPKE device key delivery | accepted (key delivery superseded by [0011](0011-plaintext-delivery-and-skill-access-permission.md)) | 2026-12-01 |
| [0005](0005-persistent-server-keys.md) | Keep the master key in a separate key file and store other server secrets wrapped in the database | accepted | 2026-12-01 |
| [0006](0006-single-binary-packaging-and-key-separated-backup.md) | Ship one binary with the console embedded, and back up data without the master key | accepted | 2026-12-02 |
| [0007](0007-skill-share-approval-and-scope.md) | Require administrator approval before a published skill version is shared | accepted (new-version and deletion rules amended by [0017](0017-contribution-policy-and-publisher-based-visibility.md), [0018](0018-skill-deletion-by-request-and-approval.md)) | 2026-12-03 |
| [0008](0008-retention-and-decision-history-deletion.md) | Delete rejected and unprocessed requests after a configurable retention period, and let system administrators delete decision history | accepted (exception by [0021](0021-secret-scan-and-automatic-rejection.md); supplemented by [0036](0036-separate-retention-periods.md)) | 2026-12-03 |
| [0009](0009-deputy-approvers.md) | Let system administrators appoint deputy approvers with approval-only permission | accepted (deletion requests excluded by [0018](0018-skill-deletion-by-request-and-approval.md), [0027](0027-user-account-deletion-request.md)) | 2026-12-04 |
| [0010](0010-console-failure-notices-and-busy-buttons.md) | Announce only failures in the console, and show a running request on its button | accepted | 2026-12-04 |
| [0011](0011-plaintext-delivery-and-skill-access-permission.md) | Deliver content to approved users as plaintext over TLS, keep encryption at rest, and let administrators switch off a user's skill access | accepted (decision 4 corrected, amended by 0022) | 2026-12-07 |
| [0012](0012-device-identity-without-public-key.md) | Identify devices by user, name and OS, and remove `device.publicKey` and the HPKE code | superseded by [0013](0013-remove-offline-lease-and-device.md) | 2026-12-07 |
| [0013](0013-remove-offline-lease-and-device.md) | Remove the offline lease, the device concept and the login `user` object | accepted (amended by [0049](0049-app-number-matching-second-factor.md), [0050](0050-device-required-for-app-sign-in.md)) | 2026-12-07 |
| [0014](0014-skill-access-in-decision-history.md) | Record skill access switches as decision history in their own table | accepted | 2026-12-07 |
| [0015](0015-signup-department-free-text.md) | Fix the signup form in the client, take the department as free text, and remove managed departments and `extra` | accepted | 2026-12-08 |
| [0016](0016-signup-submissions-in-decision-history.md) | Keep every signup submission and show it in the decision history, and move the decision flow to the user and skill detail panels | accepted | 2026-12-08 |
| [0017](0017-contribution-policy-and-publisher-based-visibility.md) | Let owners open a skill to contributed versions, and judge unapproved versions by their publisher | accepted | 2026-12-09 |
| [0018](0018-skill-deletion-by-request-and-approval.md) | Make skill deletion a request that an administrator approves | accepted (amended by 0022) | 2026-12-09 |
| [0019](0019-notification-inbox-with-polling.md) | Provide notifications as a per-user inbox that clients poll | accepted (supplemented by [0036](0036-separate-retention-periods.md)) | 2026-12-09 |
| [0020](0020-download-statistics-by-unique-user.md) | Count downloads per unique user and rank skills by recent installers | accepted | 2026-12-09 |
| [0021](0021-secret-scan-and-automatic-rejection.md) | Scan published bundles for secrets and reject them automatically | accepted | 2026-12-09 |
| [0022](0022-remove-skill-share-links.md) | Remove skill share links | accepted | 2026-12-10 |
| [0023](0023-configurable-admin-idle-timeout.md) | Let each account choose its console idle timeout, and sign out unused consoles on their own | accepted | 2026-12-10 |
| [0024](0024-console-own-password-change.md) | Let every console account change its own password, ending its other sessions | accepted | 2026-12-11 |
| [0025](0025-skill-bulk-approval.md) | Allow bulk approval of skill share requests, as for signups | accepted | 2026-12-11 |
| [0026](0026-signup-email-and-phone.md) | Require an email address and a phone number at signup, keep them encrypted with each submission, and show them only through an audited reveal | accepted | 2026-12-11 |
| [0027](0027-user-account-deletion-request.md) | Let account holders request deletion of their own account, decided by a system administrator | accepted | 2026-12-11 |
| [0028](0028-bulk-approval-of-deletion-requests.md) | Allow bulk approval of deletion requests after one password re-entry | accepted | 2026-12-11 |
| [0029](0029-terms-versions.md) | Manage privacy terms as versions, number them when they are published, and freeze them once published | accepted | 2026-12-14 |
| [0030](0030-account-page-avatar-activity.md) | Give every console account an account page with a fixed-list avatar and its own activity stream | accepted | 2026-12-14 |
| [0031](0031-console-rail-fold-and-float.md) | Fold the console rail to a strip that floats open on hover | accepted | 2026-12-14 |
| [0032](0032-own-details-change-console-only.md) | Let console accounts change their own details now, and leave the same change in the linked client for later | accepted | 2026-12-15 |
| [0033](0033-console-current-password-lock.md) | Lock the console's current-password checks for 15 minutes after five wrong answers in a row | accepted | 2026-12-15 |
| [0034](0034-profile-changes-in-the-users-flow.md) | Show changes to an account's own details in the user's flow, as field names read from the audit log | accepted | 2026-12-15 |
| [0035](0035-signup-on-a-server-web-form.md) | The linked client only signs in; signup is a web form on the admin server, reached by a link | accepted | 2026-12-15 |
| [0036](0036-separate-retention-periods.md) | Set approval-record and notification retention periods separately | accepted | 2026-12-15 |
| [0037](0037-neutral-light-theme-and-button-tiers.md) | Make the light theme neutral grey with an ink-black key colour, and give buttons three tiers | accepted | 2026-12-15 |
| [0038](0038-pills-for-kind-and-state.md) | Draw the kind of a request and the state of a row as colour-coded pills | accepted | 2026-12-15 |
| [0039](0039-lists-hold-only-managed-users-and-skills.md) | The user and skill lists hold only what has been approved at least once | accepted | 2026-12-15 |
| [0040](0040-more-avatars-and-initial-colours.md) | Add twelve faces and give the initial avatar one of 30 colours by login ID | accepted (amended by [0041](0041-categorized-avatars.md)) | 2026-12-16 |
| [0041](0041-categorized-avatars.md) | Categorized avatars across People, Animals, Geometric, and Retro | accepted | 2026-12-16 |
| [0042](0042-signup-page-and-link.md) | Serve the signup page at `/signup` and give the client its link in `signup-settings` | accepted | 2026-12-16 |
| [0043](0043-signup-email-phone-purpose-optional.md) | Make the signup email and phone number optional | accepted | 2026-12-16 |
| [0044](0044-open-account-pages-and-recovery.md) | Open account pages live at four fixed paths, and recovery is by an administrator unless mail or SMS is set up | accepted (amended by [0049](0049-app-number-matching-second-factor.md)) | 2026-12-16 |
| [0045](0045-group-management-and-scoped-approvals.md) | Group management, single group leader, and per-group independent skill approval | accepted | 2026-12-17 |
| [0046](0046-product-rename-to-synapse-lab.md) | Rename the product to Synapse Lab and keep the old prefix only in stored-data labels | accepted | 2026-12-17 |
| [0047](0047-active-inactive-discarded-states.md) | Show users, skills and groups as active, inactive or discarded, and deactivate unused accounts | accepted | 2026-12-17 |
| [0048](0048-default-terms.md) | Ship default terms as version `2026-12-17-v1`, replacing only the untouched built-in terms | accepted | 2026-12-17 |
| [0049](0049-app-number-matching-second-factor.md) | Approve sensitive web actions and account recovery by matching a number in the linked client | accepted (amended by [0050](0050-device-required-for-app-sign-in.md)) | 2026-12-18 |
| [0050](0050-device-required-for-app-sign-in.md) | The linked client must have a registered device to sign in, and a replaced device is reset by an administrator's decision | accepted | 2026-12-18 |
| [0051](0051-mail-smtp-connection.md) | Mail is one SMTP connection set up in `설정 > 연동`, sealed, tested before use, and optional | accepted | 2026-12-18 |
| [0052](0052-open-entrance-limits.md) | Limit open entrances per address, login ID and overall, counted in memory | accepted | 2026-12-18 |
| [0053](0053-admin-mediated-recovery-request.md) | A forgotten password or login ID is asked of an administrator from the open page, filed after the answer, and decided only by those who may reset passwords | accepted | 2026-12-18 |
| [0054](0054-mail-queue-and-email-verification.md) | Mail goes through a database queue, and an account's email address is proven by a code on the account screen | accepted | 2026-12-18 |
