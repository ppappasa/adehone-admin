---
name: be-security-custom
description: Security, authentication, session, RBAC, cryptography (Argon2id, AES-256-GCM, HPKE X25519, Ed25519, zeroize), and skill-package archive parsing invariants for Synapse Lab Console. Use when designing, implementing, or reviewing auth, sessions, admin permissions, crypto, file uploads, audit logs, CSP, or security boundaries.
metadata:
  origin: synapse-lab-console
---

# Synapse Lab Console Security Invariants

Rust was chosen for `synapse-lab-console`, which means auth, session, CSRF, RBAC, crypto, and archive validation are hand-built rather than inherited from a framework (`docs/architecture.md` §4.2). Every implementation and review touching a security boundary must verify these invariants.

## When to Activate

- Implementing or reviewing `/v1/synapse-lab/auth/*`, `/v1/synapse-lab/signups*`, `/v1/synapse-lab/session/status`, or `/admin/api/auth/*`
- Touching `crypto/`, `skill-package/`, RBAC middleware, audit logging, or CSP/cookie headers
- Adding any endpoint that reads plaintext skills/artifacts, mutates user status, or issues keys/tokens
- Performing pre-stage security review

## 1. Authentication & Credential Hygiene

- **Password hashing**: Argon2id with per-user salt; store parameters alongside the hash (`PHC` string).
- **No user enumeration on login/resubmit**:
  - Return `401 invalid_credentials` whenever password verification fails, the account does not exist, or the account is `DELETED`.
  - Run a dummy Argon2id verification when the `loginId` does not exist so response timing matches existing accounts.
  - Return `403 account_pending | account_rejected | account_revoked | password_change_required` **only after** the password matches.
- **Lockout & rate limiting**:
  - Apply IP + `loginId` rate limits and 5-failure / 15-minute lockout on both `/v1/synapse-lab/auth/login` and `/v1/synapse-lab/signups/resubmit`.
  - Lockout blocks new logins only; never invalidate existing active sessions on failed login attempts (prevents DoS against legitimate users).
  - Never trust `X-Forwarded-For` unless the peer socket IP is inside an explicitly configured trusted proxy list.
- **Temp passwords & forced change**:
  - Enforce 24h expiration (`temp_password_expires_at`) on admin-reset temporary passwords.
  - `password_change_required` issues a short-lived one-time `changeToken`; it can call `POST /v1/synapse-lab/auth/password` and nothing else.
- **Zero secret logging**: Never write passwords, temp passwords, access/refresh tokens, CSRF tokens, change tokens, content keys, or private keys to logs, error messages, or `audit_logs`.
- **Personal contact data (ADR-0026)**: Email and phone live only in `contact_sealed` (`api/src/contact.rs`: per-value AES-256-GCM key wrapped by the master key, row-bound AAD). Never write them to logs, error messages or `audit_logs`; admin responses carry `emailMasked`/`phoneMasked`, and full values come only from the `.../contact` reveal endpoints, which audit `user.contact_view` in the same transaction. Handler bodies use `ApiJson` (no input echo); API responses are `Cache-Control: no-store`.

## 2. Sessions & Tokens

- **App sessions (`/v1/synapse-lab/*`)**:
  - Opaque random tokens; store only cryptographic hashes (`SHA-256`) in DB.
  - Access token TTL: 10 minutes. Validate token hash **and** current user `status == ACTIVE` against DB on every request (never rely solely on stateless JWT claims).
  - Refresh token rotation: issue a new refresh token on each refresh. Keep the immediately previous refresh token valid for a **60-second grace window** returning the same successor token. Any reuse after the grace window revokes the entire `family_id`.
  - Retain revoked token hashes for 30 days so `POST /v1/synapse-lab/session/status` can return `403 account_revoked` accurately.
- **Admin console sessions (`/admin/api/*`)**:
  - Strictly separated from app tokens. App Bearer tokens must **always** be rejected on `/admin/api/*`.
  - Cookie flags: `HttpOnly; Secure; SameSite=Strict`. Idle timeout: 30 minutes.
  - Every mutating `/admin/api/*` request requires a valid `X-CSRF-Token` matching `csrf_hash`.
  - Destructive/privileged actions (`DELETE /users/{id}`, `PUT /users/{id}/roles`) require recent password re-authentication (`reauth_at` within 5 minutes via `POST /admin/api/auth/reauth`).
- **No offline lease or device identity** (ADR-0013): the login response is `{session}` only, and a server outage never logs a client out.

## 3. Authorization & State Machine Invariants

- **Single authority**: Only the `account` domain module mutates user status. Sharing modules read auth middleware context only.
- **Allowed state transitions only**:
  - `PENDING -> ACTIVE | REJECTED | DELETED`
  - `REJECTED -> PENDING | DELETED`
  - `ACTIVE -> REVOKED | DELETED`
  - `REVOKED -> ACTIVE | DELETED`
  - Any other transition returns `409`. All mutations require matching `version` (optimistic lock; mismatch -> `409`).
- **Privilege escalation & safety guards**:
  - `UserAdmin` cannot modify accounts holding any admin role.
  - No admin can approve, reject, revoke, delete, or change roles on their own account. This covers user accounts only: a skill publisher holding approval permission may approve their own version (ADR-0007).
  - `SystemAdmin` holds every other admin role's permissions; `Auditor` is read-only.
  - Skill approval (stage 6, `docs/content-sharing.md` §3): unapproved versions are invisible to other users and no content or key is issued for them; the state change, `skill_review_history`, and audit log commit together; the pending-count endpoint must not slide the admin idle timeout.
  - Retention and history deletion (stage 6, ADR-0008): manual deletion is `SystemAdmin` only with reason and recent reauth, refused while a request is pending; automatic deletion touches only rejected/unprocessed signups and rejected/withdrawn skill versions; every deletion writes an audit entry without PII in the same transaction, and `audit_logs` is never deleted.
  - The **last `SystemAdmin`** cannot be revoked, deleted, or stripped of `SystemAdmin`.
  - Initial `SystemAdmin` is created exclusively via server CLI bootstrap; never ship default credentials.
- **Transactional audit**: Every admin action, state change, revocation, and plaintext inspection writes to `audit_logs` (and `user_status_history` where applicable) in the **same DB transaction** as the state mutation.

## 4. Cryptography (`crates/crypto`)

- **Content encryption**: Fresh 256-bit key per skill version or artifact `revision`. AES-256-GCM with 96-bit CSPRNG nonce. Bind AAD to `adehone:v1:skill:{skillId}:{versionId}` or `adehone:v1:artifact:{artifactId}:{revision}`.
- **Key wrapping**: Encrypt content keys under server master key (KEK) with AES-256-GCM + target AAD and persist `{kid, nonce, ciphertext}` so master key rotation works.
- **Delivery**: Plaintext over TLS to `ACTIVE` users with skill access when the version is not blocked (ADR-0011). Every delivery is audited.
- **Zeroization**: Wrap secret keys and plaintext byte buffers with `zeroize::Zeroizing` / `#[derive(ZeroizeOnDrop)]`.
- **No plaintext on disk**: Server never writes decrypted archives or plaintext skill/artifact temp files to disk.

## 5. Skill Archive Parsing Security (`crates/skill-package`)

- **Bounded streaming**: Reject compressed upload > 40 MiB and abort gzip decompression immediately if expanded tar stream exceeds 40 MiB (zip bomb defense).
- **Bounded concurrency**: Guard in-memory archive validation with a semaphore to prevent OOM under concurrent uploads.
- **Strict ustar & entry rules**:
  - Regular files only (reject symlinks, hardlinks, FIFOs, device nodes, directory entries).
  - Verify header checksums and reject trailing data after end-of-archive zero blocks.
  - Exact entry order: `plugin.json` -> `dev.orca.skill-sharing/manifest.json` -> `skills/{skill-name}/...` matching manifest order.
- **Path & name hardening**:
  - UTF-8 NFC only; reject absolute paths, `..`, backslashes, NUL bytes, Windows forbidden characters, Windows reserved names, OS metadata files (`.DS_Store`, `Thumbs.db`, `._*`), and case-insensitive path collisions.
  - Sort files by **UTF-16 code units** (matching JavaScript/Orca), not Rust UTF-8 byte order.
- **Full recomputation**: Never trust client-supplied hashes. Recompute `classification`, `sha256`, `identitySha256` (LF normalization + UTF-8 BOM stripping for non-executable text), skill `digest`, and `bundleDigest`, and verify `packageId`, `versionId`, and `bundleName` match the server-reserved upload.

## 6. Review Checklist

Before merging any security-sensitive change, verify:
- [ ] All negative cases tested (unapproved, revoked, deleted, wrong role, self-action, last SystemAdmin, expired/reused refresh token, missing CSRF, app token on `/admin/api`).
- [ ] Error responses follow `{code, message, details?}` and leak no internal stack traces or secrets.
- [ ] Audit log entry is committed atomically in the same transaction.
- [ ] `cargo audit` passes with no unreviewed advisories.
