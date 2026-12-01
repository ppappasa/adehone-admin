---
name: adehone-rust-backend
description: Backend architecture and implementation patterns for adehone-admin using Rust, Cargo workspace crates (api, domain, storage, crypto, skill-package), axum + tokio + tower, utoipa OpenAPI generation, and sqlx with SQLite (WAL) designed for future PostgreSQL support. Use when structuring crates, writing axum handlers/extractors, writing sqlx queries/migrations, implementing idempotency/pagination/optimistic locking, or running backend verification.
metadata:
  origin: adehone-admin
---

# adehone-admin Rust Backend Patterns

Complements `rust-patterns` and `rust-testing` with project-specific architecture for `server/` (`docs/architecture.md` §4.4, §5).

## When to Activate

- Creating or modifying crates under `server/crates/`
- Adding or changing HTTP handlers, middleware, extractors, or OpenAPI annotations (`utoipa`)
- Writing database migrations, repositories, transactions, or blob storage code
- Implementing idempotency keys, cursor pagination, optimistic locking, rate limits, or background GC

## 1. Crate Boundaries

Respect strict dependency direction across the workspace:

```text
api ──▶ domain ──▶ crypto
 │        │    └──▶ skill-package
 │        └──▶ storage (trait boundary)
 └──▶ storage (concrete SQLite + local blob wiring at startup)
```

- `skill-package`: Pure Rust verification of Orca bundle format (`schemaVersion 1`). No DB, no HTTP, no disk extraction. Tested directly against `contract/` reference fixtures.
- `crypto`: Pure cryptographic primitives (AES-256-GCM, HPKE, Ed25519, Argon2id, HMAC, `zeroize`). No DB or HTTP.
- `storage`: Repository traits + SQLite (`sqlx`) and local filesystem blob implementations. Keep SQL portable (avoid SQLite-only syntax where ANSI SQL works) so PostgreSQL can be added cleanly later.
- `domain`: Business rules and state machines (`account`, `session`, `lease`, `key`, `skill`, `artifact`, `policy`, `audit`). Only `account` mutates user status.
- `api`: `axum` routers (`/v1/adehone/*`, `/admin/api/*`, `/console`, `/healthz`, `/readyz`), DTOs, `utoipa` OpenAPI schema export, extractors, error mapping.

## 2. `utoipa` + `contract-first` Workflow

To satisfy both `docs/architecture.md` §4.4 (`utoipa`) and `.claude/skills/contract-first`:

1. Define/update API request/response/error DTOs and `utoipa` path annotations **first** (before business logic or console UI changes).
2. Export `contract/openapi.json` via the repo's deterministic generator binary/test (`cargo run -p api --bin export-openapi`).
3. Review the `contract/openapi.json` diff as the authoritative contract change.
4. Regenerate `console/` TypeScript types from `contract/openapi.json`.
5. Implement provider handlers and consumer UI/tests; assert serialized JSON responses satisfy the contract in `tests/contract/`.
6. In CI, regenerate OpenAPI into a temp file and fail on any diff against committed `contract/openapi.json`.

## 3. API & `axum` Conventions

- **Unified error shape**: Every error response across `/v1/adehone/*` and `/admin/api/*` serializes as:
  ```json
  { "code": "machine_code", "message": "Human readable message", "details": {} }
  ```
  (`details` omitted when `None`). Implement `IntoResponse` on a single `ApiError` enum mapped from domain errors via `thiserror`.
- **Typed extractors**:
  - `AppAuth`: extracts Bearer token, verifies hash + `ACTIVE` status + non-revoked device in DB.
  - `AdminAuth`: extracts cookie session, validates idle timeout + `X-CSRF-Token` (on non-GET), carries granted `AdminRole` set and `reauth_at`.
  - Never accept `AppAuth` on `/admin/api/*` or `AdminAuth` on `/v1/adehone/*`.
- **Optimistic locking**: Every mutating admin/user/settings/artifact request takes `version` (or `expectedRevision`). Execute `UPDATE ... WHERE id = ? AND version = ?` and return `409` if `rows_affected() == 0`.
- **Idempotency (`Idempotency-Key`)**:
  - Scope by `(user_id, route, key)` (or `(ip_bucket, route, key)` for unauthenticated `POST /signups`).
  - Hash canonical request payload (`SHA-256`). Replay stored response on matching hash; return `409` if the same key is reused with a different request hash.
- **Cursor pagination**: Use opaque base64url cursors encoding `(created_at, id)` tie-breaker; never use `OFFSET` on large/growing tables (`audit_logs`, `users`, `skills`).
- **Body & concurrency limits**:
  - Set explicit `DefaultBodyLimit` per route (small JSON default e.g. 256 KiB; 11 MiB for artifacts; 40 MiB streaming limit for skill archive uploads).
  - Gate archive validation with a `tokio::sync::Semaphore` so concurrent 40 MiB validations cannot OOM the process.

## 4. SQLite (`sqlx`) & Transaction Patterns

- **Connection setup**:
  - Enable `PRAGMA journal_mode = WAL;`, `PRAGMA foreign_keys = ON;`, `PRAGMA synchronous = NORMAL;`, `PRAGMA busy_timeout = 5000;`.
  - Keep write transactions short; never hold an SQLite transaction across network I/O, Argon2id hashing, or 40 MiB archive decryption/validation.
- **Read-mostly `POST /v1/adehone/session/status`**:
  - Avoid writing `devices.last_seen_at` on every 60-second heartbeat; update only when `now - last_seen_at >= 5 minutes` (or `NULL`).
- **Atomic audit logging**:
  - Pass `&mut Transaction<'_, Sqlite>` (or repository unit-of-work) so domain mutations + `user_status_history` + `audit_logs` commit or roll back together.
- **Background GC**:
  - Run periodic tokio tasks (with graceful shutdown via `CancellationToken`) to purge expired `skill_uploads` (+ temp blobs), expired `idempotency_keys`, expired `password_change_tokens`, revoked token hashes > 30 days, stale rejected/pending signups > retention period, and unreferenced blobs.

## 5. Verification Commands

Run before completing any backend task (adjust package names once workspace is initialized):

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit
```
