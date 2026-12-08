# Architecture Decision Records

| ADR | Title | Status | Date |
|-----|-------|--------|------|
| [0001](0001-rust-backend-and-react-console.md) | Use Rust (axum + SQLite WAL) backend and embedded React + Vite admin console | accepted | 2026-12-03 |
| [0002](0002-server-contract-and-orca-bundle-format.md) | Define a server-authoritative OpenAPI contract while reusing Orca bundle format v1 | accepted | 2026-12-01 |
| [0003](0003-opaque-sessions-and-ed25519-lease.md) | Use opaque DB-verified sessions, separate admin cookies, and Ed25519 offline leases | accepted (offline lease superseded by [0013](0013-remove-offline-lease-and-device.md)) | 2026-12-01 |
| [0004](0004-envelope-encryption-and-hpke-delivery.md) | Use AES-256-GCM envelope encryption and X25519 HPKE device key delivery | accepted (key delivery superseded by [0011](0011-plaintext-delivery-and-skill-access-permission.md)) | 2026-12-01 |
| [0005](0005-persistent-server-keys.md) | Keep the master key in a separate key file and store other server secrets wrapped in the database | accepted | 2026-12-01 |
| [0006](0006-single-binary-packaging-and-key-separated-backup.md) | Ship one binary with the console embedded, and back up data without the master key | accepted | 2026-12-02 |
| [0007](0007-skill-share-approval-and-scope.md) | Require administrator approval before a published skill version is shared | accepted | 2026-12-03 |
| [0008](0008-retention-and-decision-history-deletion.md) | Delete rejected and unprocessed requests after a configurable retention period, and let system administrators delete decision history | accepted | 2026-12-03 |
| [0009](0009-deputy-approvers.md) | Let system administrators appoint deputy approvers with approval-only permission | accepted | 2026-12-04 |
| [0010](0010-console-failure-notices-and-busy-buttons.md) | Announce only failures in the console, and show a running request on its button | accepted | 2026-12-04 |
| [0011](0011-plaintext-delivery-and-skill-access-permission.md) | Deliver content to approved users as plaintext over TLS, keep encryption at rest, and let administrators switch off a user's skill access | accepted | 2026-12-07 |
| [0012](0012-device-identity-without-public-key.md) | Identify devices by user, name and OS, and remove `device.publicKey` and the HPKE code | superseded by [0013](0013-remove-offline-lease-and-device.md) | 2026-12-07 |
| [0013](0013-remove-offline-lease-and-device.md) | Remove the offline lease, the device concept and the login `user` object | accepted | 2026-12-07 |
| [0014](0014-skill-access-in-decision-history.md) | Record skill access switches as decision history in their own table | accepted | 2026-12-07 |
| [0015](0015-signup-department-free-text.md) | Fix the signup form in the client, take the department as free text, and remove managed departments and `extra` | accepted | 2026-12-08 |
| [0016](0016-signup-submissions-in-decision-history.md) | Keep every signup submission and show it in the decision history, and move the decision flow to the user and skill detail panels | accepted | 2026-12-08 |
