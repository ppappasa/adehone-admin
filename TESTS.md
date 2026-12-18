# TESTS.md — Test Assets and Required Test Points

> This registry answers: What tests exist? Which rules require protection? Where is the evidence?
> Aggregate assets by module or workflow rather than mirroring every test function. Test code is executable truth; this document stores only indexes, assessments, and evidence.
> Status: **Stage 5 in progress, Stage 6 implemented** (approval inbox, skill share approval, decision history with deletion, retention). Stage 0–4 + embedded console, `backup` / `verify-backup` / `restore` CLI, installer and container files. Installer, systemd unit and container image are written but have not been run on a Linux host yet; see §5 and §6.

## 1. Test Entry Points

| Execution group | Command | When to run | External dependencies |
|---|---|---|---|
| Default server tests | `cargo test --workspace` | Before each commit / CI | None (in-memory/tempdir SQLite) |
| Static & lint checks | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings` | Before each commit / CI | None |
| Contract validation | `cargo run -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json` | Contract changes / CI | None |
| Consumer contract tests (console) | `npm --prefix console run generate:api-types && npm --prefix console run typecheck && npm --prefix console test` | Console or contract changes / CI | None |
| Provider contract tests | `cargo test -p synapse-lab-contract-tests` | Server or contract changes / CI | None (local `127.0.0.1:0` server + SQLite tempdir) |
| Console production build & CSP check | `npm --prefix console run build && npm --prefix console run check:csp` | Critical path or pre-release | None |
| Shipped-binary E2E | `SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo test -p synapse-lab-api --test e2e` (build the console first; without `SYNAPSE_LAB_REQUIRE_CONSOLE` the console assertions are replaced by a 404 check) | Packaging or CLI changes / pre-release | Built `console/dist` |
| Package build | `packaging/build-package.sh` | Release | Node, Rust, network for `npm ci` |
| Linked-client simulator (black-box over real HTTP) | `node tools/linked-client-sim/bin/sim.mjs scenarios && npm --prefix tools/linked-client-sim test` | Auth/session or skill API changes, before handing the contract to the client team | Node 22+, `sqlite3` CLI, built `target/debug/synapse-lab-console` |

## 2. Test Asset Map

Controlled levels: `unit`, `integration`, `contract`, `E2E`, `smoke`.
Controlled purposes: `rule protection`, `critical path`, `regression protection`, `specialized protection`.

| Module or workflow | Level | Purpose | Execution group | External dependencies | Test location | Assessment |
|---|---|---|---|---|---|---|
| Stage 0: `skill-package` Orca bundle verifier | unit, contract | rule protection, specialized protection | Default server tests | `contract/fixtures/skill-package/` | `server/crates/skill-package/tests/verifier_tests.rs` | required |
| Stage 0: OpenAPI spec & test client harness | contract | critical path | Contract validation, Provider contract tests | None | `tests/contract/tests/contract_suite.rs` | required |
| Console account page: own details, avatar, own activity, lock after five wrong current passwords (`/admin/api/auth/account`, `/avatar`, `/activity`, `/password`, `/reauth`) | contract | rule protection, specialized protection | Provider contract tests | None | `tests/contract/tests/admin_account.rs` | required |
| Console account page UI and avatar drawing | unit | rule protection, specialized protection | Consumer contract tests | None | `console/src/Account.test.tsx`, `console/src/ActivityGroups.test.tsx`, `console/src/RailFooter.test.tsx` | required |
| Console light theme tone (neutral greys, ink-black key colour), shared button classes and pills (issue #81, ADR-0037, ADR-0038) | unit | rule protection | Consumer contract tests | None (reads `tokens.css` off disk) | `console/src/ButtonTone.test.tsx` | required |
| Open-page links: `links` from `SYNAPSE_LAB_PUBLIC_URL`, bare origins only (issue #78, ADR-0042, ADR-0044) | unit, integration, contract | rule protection, specialized protection | Provider contract tests, Default server tests | SQLite tempdir | `server/crates/api/src/state.rs`, `tests/contract/tests/signup_department.rs` | required |
| Console sign-in tells an unapproved account its state only after the password matched; the login screen's notices, resubmit link and account links; recovery guidance pages (ADR-0044) | integration, contract, unit, e2e | rule protection, specialized protection | Provider contract tests, Consumer contract tests, Default server tests | SQLite tempdir, jsdom, shipped binary | `tests/contract/tests/signup_contact.rs`, `console/src/App.test.tsx`, `console/src/Signup.test.tsx`, `server/crates/api/tests/e2e.rs` | required |
| Signup web page at `/signup`: both forms, terms as plain text, field refusals in the page's words, idempotency key, language, embedding and headers (issue #78, ADR-0035, ADR-0042) | unit, e2e | rule protection, critical path, specialized protection | Consumer contract tests, Default server tests | jsdom, shipped binary | `console/src/Signup.test.tsx`, `server/crates/api/tests/e2e.rs` | required |
| Stage 0: `storage` SQLite WAL & `LocalFsBlobStore` | integration | rule protection | Default server tests | SQLite + tempdir | `server/crates/storage/src/lib.rs` | required |
| Stage 0–1: `domain` state machine & RBAC guards | unit | rule protection | Default server tests | None | `server/crates/domain/src/lib.rs` | required |
| Stage 1: Auth, session rotation, admin cookie/CSRF HTTP API | integration, contract | rule protection, critical path | Provider contract tests | SQLite tempdir | `tests/contract/tests/stage1_user_approval.rs`, `tests/contract/tests/auth_hardening.rs` | required |
| Stage 0–1: Admin console (login, approvals, users, settings, audit, XSS/CSRF/CSP) | unit, smoke | critical path, specialized protection | Consumer contract tests, Console production build & CSP check | None | `console/src/App.test.tsx`, `console/scripts/check-csp.mjs` | required |
| Stage 2: `crypto` AES-GCM, KEK wrap, Ed25519, Argon2id | unit | rule protection, specialized protection | Default server tests | None | `server/crates/crypto/src/lib.rs` | required |
| Stage 2: Skill upload, encrypted storage, plaintext delivery | integration, contract | critical path, rule protection | Provider contract tests | SQLite + blob tempdir | `tests/contract/tests/stage2_skill_sharing.rs` | required |
| Skill access permission, download audit, upgrade of existing users, switches in decision history (ADR-0011, ADR-0014) | integration, contract | rule protection, critical path, regression protection | Provider contract tests, Default server tests | SQLite + blob tempdir | `tests/contract/tests/skill_access.rs`, `server/crates/storage/tests/upgrade_skill_access.rs`, `server/crates/storage/tests/upgrade_skill_access_history.rs` | required |
| Signup settings, free-text department, removal of managed departments and `extra`, `users` rebuild with foreign keys checked (ADR-0015) | integration, contract | rule protection, regression protection | Provider contract tests, Default server tests | SQLite tempdir | `tests/contract/tests/signup_department.rs`, `server/crates/storage/tests/upgrade_signup_department_text.rs` | required |
| Signup email and phone (optional since ADR-0043, checked when given), encrypted at rest, masked with an audited reveal, kept with each submission, wiped on deletion; no-store API responses and non-echoing body errors (ADR-0026) | unit, integration, contract | rule protection, specialized protection, regression protection | Default server tests, Provider contract tests, Consumer contract tests | SQLite tempdir, jsdom | `server/crates/domain/src/lib.rs`, `tests/contract/tests/signup_contact.rs`, `tests/contract/tests/api_hardening.rs`, `server/crates/storage/tests/upgrade_signup_contact.rs`, `console/src/SkillAccess.test.tsx` | required |
| Privacy terms by version (ADR-0029): lifecycle, publication number given on publishing, edit and delete rules, concurrent changes, signup follows the terms in force, audit; upgrade of saved settings | integration, contract | rule protection, critical path, specialized protection, regression protection | Provider contract tests, Default server tests | SQLite tempdir | `tests/contract/tests/terms_versions.rs`, `server/crates/storage/tests/upgrade_terms_versions.rs` | required |
| Console terms management (issue #65) | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/Terms.test.tsx` | required |
| Console skill access switch and list badge | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/SkillAccess.test.tsx` | required |
| Stage 3: Admin console skill inspection, version blocking | integration, contract | rule protection, critical path, specialized protection | Provider contract tests | SQLite + blob tempdir | `tests/contract/tests/stage3_skill_governance.rs` | required |
| Skill deletion by request and approval (ADR-0018): owner request and withdrawal, administrator decision, owner direct deletion removed | integration, contract | rule protection, critical path, specialized protection | Provider contract tests, Default server tests | SQLite + blob tempdir | `tests/contract/tests/skill_deletion.rs`, `server/crates/storage/tests/upgrade_skill_deletion_requests.rs` | required |
| Skill decision notifications and retention of notifications and closed deletion requests (design 7, 8; ADR-0008, ADR-0019) | contract | rule protection, specialized protection | Provider contract tests | SQLite + blob tempdir, manual clock | `tests/contract/tests/skill_notifications.rs` | required |
| Share link removal (ADR-0022): routes and `shares` field gone, `skill_shares` dropped on upgrade | integration, contract | regression protection | Provider contract tests, Default server tests | SQLite tempdir | `tests/contract/tests/skill_catalog.rs`, `server/crates/storage/tests/upgrade_remove_skill_shares.rs` | required |
| Filter rules (secret scan rule management), `WARN` warnings, allow-lists, rule test and scan time budget (design 5.13, ADR-0021) | contract, integration, unit | rule protection, specialized protection | Provider contract tests, Default server tests, Consumer contract tests | SQLite tempdir, jsdom | `tests/contract/tests/secret_scan_rules.rs`, `server/crates/storage/tests/upgrade_secret_scan_rule_match_type.rs`, `console/src/FilterRules.test.tsx` | required |
| Console deletion requests in the skill approval screen | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/SkillDeletion.test.tsx` | required |
| Account deletion requests (ADR-0027): holder request, read and withdrawal, system-administrator-only queue and decision, transfer or disposal on approval, history steps, retention, signup kind filter | integration, contract | rule protection, critical path, specialized protection | Provider contract tests | SQLite + blob tempdir, manual clock | `tests/contract/tests/user_deletion.rs` | required |
| Merged approval queues (issue #61): the skill and user queues' "all" view lists deletion requests with share requests and sign-ups, newest first, only to those who decide them, and pages across both kinds; deletion requests are approved in bulk after one re-authentication (ADR-0028) | integration, contract, unit | rule protection, specialized protection | Provider contract tests, Default server tests | SQLite + blob tempdir, manual clock | `tests/contract/tests/approval_queue.rs`, `server/crates/api/src/pagination.rs` (`merge_tests`) | required |
| Console account deletion requests and request kinds in the user approval screen | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/UserDeletion.test.tsx` | required |
| Console "all" view of both approval screens with deletion requests among the other requests, and their bulk approval behind a password dialog (issue #61, ADR-0028) | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/UserDeletion.test.tsx`, `console/src/SkillDeletion.test.tsx` | required |
| Stage 3: Console skill screens | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/SkillGovernance.test.tsx` | required |
| Server keys: persistence across restart, fail-closed loading, CLI `init` | unit, integration, E2E | critical path, specialized protection, regression protection | Default server tests, Provider contract tests | SQLite + key file tempdir | `server/crates/api/src/keystore_tests.rs`, `tests/contract/tests/key_persistence.rs`, `server/crates/api/tests/cli.rs` | required |
| Stage 4: Artifact CRUD, revision binding, encrypted delivery | integration, contract | critical path, rule protection | Provider contract tests | SQLite + blob tempdir | `tests/contract/tests/stage4_artifacts.rs`, `server/crates/domain/src/lib.rs` | required |
| Stage 5: Shipped binary — install sequence, embedded console, live backup, restore onto fresh location | E2E, smoke | critical path, specialized protection | Shipped-binary E2E | `console/dist` | `server/crates/api/tests/e2e.rs` | required |
| Stage 5: Backup/restore rehearsal with separated master key; corrupt-backup rejection | integration, contract | critical path, rule protection, specialized protection | Provider contract tests | SQLite + blob tempdir | `tests/contract/tests/stage5_backup_restore.rs` | required |
| Keyset pagination of `created_at` ordered lists (admin users, audit logs, app skill catalog) | integration | regression protection | Provider contract tests | SQLite tempdir | `tests/contract/tests/list_pagination.rs` | required |
| Stage 6: Approval inbox pending counts and user decision history API | integration, contract | rule protection, critical path, specialized protection | Provider contract tests | SQLite tempdir | `tests/contract/tests/stage6_approval_inbox.rs` | required |
| Stage 6: Console inbox navigation, pending badge, decision history screen | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/ApprovalInbox.test.tsx` | required |
| Stage 6: Retention settings, automatic signup cleanup, manual history deletion | integration, contract, E2E | rule protection, specialized protection | Provider contract tests, Default server tests | SQLite tempdir | `tests/contract/tests/stage6_retention.rs`, `server/crates/api/tests/e2e.rs` | required |
| Console idle timeout chosen by each account, session check and extension, idle sign-out (ADR-0023) | contract, integration, unit | rule protection, specialized protection, regression protection | Provider contract tests, Default server tests, Consumer contract tests | SQLite tempdir, manual clock, jsdom with fake timers | `tests/contract/tests/admin_session_timeout.rs`, `server/crates/storage/tests/upgrade_console_idle_minutes.rs`, `console/src/SessionTimeout.test.tsx` | required |
| Stage 6: Console retention settings and history deletion | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/Retention.test.tsx` | required |
| Stage 6: Skill share approval, skill history, skill retention and deletion | integration, contract | rule protection, critical path, specialized protection | Provider contract tests | SQLite + blob tempdir | `tests/contract/tests/stage6_skill_approval.rs` | required |
| Stage 6: Upgrade of an installation that already holds skills | integration | critical path, regression protection | Default server tests | SQLite tempdir | `server/crates/storage/tests/upgrade_skill_approval.rs` | required |
| Stage 6: Console skill approval queue and skill history | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/SkillReview.test.tsx` | required |
| Deputy approvers: appointment, permissions, expiry, account protection (ADR-0009) | integration, contract | rule protection, specialized protection | Provider contract tests | SQLite + blob tempdir | `tests/contract/tests/delegate_approval.rs` | required |
| Deputy approvers: console settings and deputy menus | unit | rule protection, specialized protection | Consumer contract tests | None (jsdom) | `console/src/Deputy.test.tsx` | required |
| Linked-client simulator: client rules of `docs/client-integration-auth.md` (refresh single-flight, 401/403 procedure) and the skill flows of `docs/skill-registry-design.md` §10, §12.3 against a temp server over HTTP | E2E, unit | critical path, regression protection, specialized protection | Linked-client simulator | Node 22+, `sqlite3`, built `synapse-lab-console` binary | `tools/linked-client-sim/src/scenarios.mjs`, `tools/linked-client-sim/src/skill-scenarios.mjs`, `tools/linked-client-sim/test/*.test.mjs` | required |
| Mail (SMTP) connection: who changes it, validation, sealed password, test send, delete, console screen (ADR-0051) | contract, unit | rule protection, specialized protection | Provider contract tests, Default server tests, Consumer contract tests | SQLite tempdir, local fake SMTP server, jsdom | `tests/contract/tests/mail_settings.rs`, `server/crates/api/src/mail.rs`, `console/src/IntegrationSettings.test.tsx` | required |
| Open entrances limited per address, login ID and overall: signup, resubmission, app and console sign-in; address from trusted proxies only; in-memory counts; audit once; server information (issue #97, ADR-0052) | unit, contract, e2e | rule protection, specialized protection | Default server tests, Provider contract tests, Consumer contract tests, Linked-client simulator | SQLite tempdir, manual clock, jsdom, built binary | `server/crates/api/src/client_ip.rs`, `server/crates/api/src/entry_limit.rs`, `tests/contract/tests/entry_limits.rs`, `console/src/ServerInfo.test.tsx`, `tools/linked-client-sim/src/scenarios.mjs` (`S20`) | required |
| Forgotten password and login ID by app number matching: same-shape real and decoy answers, waiting then expired, one-time result, limits, console recovery pages (issue #83, ADR-0049) | contract, e2e, unit | rule protection, specialized protection, critical path | Provider contract tests, Consumer contract tests, Linked-client simulator | SQLite tempdir, manual clock, jsdom, built binary | `tests/contract/tests/two_factor_recovery.rs`, `console/src/Signup.test.tsx`, `tools/linked-client-sim/src/scenarios.mjs` (`S21`) | required |
| Outgoing mail queue and task: send, retries, expiry, limits, facts only, settings summary; proof of an account's email address by a mailed code (issue #93, ADR-0054) | contract, unit | rule protection, specialized protection | Provider contract tests, Default server tests, Consumer contract tests | SQLite tempdir, local fake SMTP server, jsdom | `tests/contract/tests/mail_outbox.rs`, `tests/contract/tests/email_verification.rs`, `tests/contract/src/fake_smtp.rs`, `server/crates/api/src/mail_outbox.rs`, `console/src/EmailVerification.test.tsx`, `console/src/IntegrationSettings.test.tsx` | required |
| Forgotten password and login ID asked of an administrator from the open pages: one answer, one request per usable account, approval resets or shows the ID once to the approver, deputies refused, own limits, console queue and open page (issue #83, ADR-0053) | contract, e2e, unit | rule protection, critical path, specialized protection | Provider contract tests, Consumer contract tests, Linked-client simulator | SQLite tempdir, jsdom, built binary | `tests/contract/tests/recovery_request.rs`, `console/src/RecoveryRequest.test.tsx`, `console/src/Signup.test.tsx`, `tools/linked-client-sim/src/scenarios.mjs` (`S22`) | required |
| Stage 5: `install.sh`, systemd unit, `Dockerfile` | smoke | critical path | none automated | Linux host with systemd; Docker | `TODO: clean-host rehearsal` | missing |

## 3. Cross-Boundary Contract Evidence

| Interface or message boundary | Single contract source | Contract validation | Consumer evidence | Provider evidence | Integration evidence | Assessment |
|---|---|---|---|---|---|---|
| Linked-edition HTTP API (`/v1/synapse-lab/*`) | `contract/openapi.json` | `cargo run -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json` (exit 0) | `tests/contract/` test client (`cargo test -p synapse-lab-contract-tests`, exit 0, 2026-12-08) | `tests/contract/tests/stage1_user_approval.rs` + `stage2_skill_sharing.rs` + `stage3_skill_governance.rs` + `stage4_artifacts.rs` + `skill_access.rs` + `signup_department.rs` + `signup_contact.rs` + `contract_suite.rs` (exit 0) | Stage 1–4 full flows covered | in progress |
| Admin console HTTP API (`/admin/api/*`) | `contract/openapi.json` | `cargo run -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json` (exit 0) | `npm --prefix console run generate:api-types && typecheck && test` (exit 0, 118 passed, 2026-12-08) | `stage1_user_approval.rs` + `stage3_skill_governance.rs` + `skill_access.rs` + `stage6_approval_inbox.rs` + `stage6_retention.rs` + `stage6_skill_approval.rs` + `delegate_approval.rs` + `list_pagination.rs` (exit 0) | Stage 1, Stage 3 skill/link, Stage 6 summary/queue/decision/history, and deputy endpoints covered | covered |
| Orca skill bundle v1 archive contract | `contract/fixtures/skill-package/expected.json` (`contract/generate-fixtures.mjs`) | `node contract/generate-fixtures.mjs` (exit 0, 13 fixtures) | Node.js fixture generator + Rust test client builder | `cargo test -p synapse-lab-skill-package` (exit 0, 33 passed) | `stage2_skill_sharing.rs` live upload-finalize E2E (exit 0) | covered |

## 4. Required Test Points

State values: `missing`, `in progress`, `unverified`, `covered`, `not applicable`.

### TEST-PKG-001 — Orca Bundle Reference Fixture Parity

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/architecture.md` §4.5, §9 Stage 0
- Representative input: 13 valid and invalid `.tar.gz` fixtures in `contract/fixtures/skill-package/` (UTF-16 vs UTF-8 path ordering, CRLF+BOM `identitySha256`, executable raw hash, binary NUL classification, strict manifest schema, symlink, checksum, trailing data, OS metadata, traversal, Windows reserved names, case collision)
- Observable expectation: Rust verifier accepts valid bundle with identical `digest`/`bundleDigest`/`archiveSha256` and rejects every invalid fixture with the exact structured error variant; reservation mismatch is rejected
- Level: unit, contract
- Execution group: Default server tests
- Boundary: Pure in-memory Rust verifier against committed reference fixtures; no disk extraction
- Test file: `server/crates/skill-package/tests/verifier_tests.rs`
- Test node: `verifies_all_orca_reference_fixtures`, `verifies_reservation_match_and_rejects_mismatch`, `utf16_ordering_matches_javascript`
- Command: `cargo test -p synapse-lab-skill-package`
- Evidence: Exit 0 — 33 passed, 0 failed (2026-12-01)

### TEST-PKG-002 — Archive Resource & Zip-Bomb Limits

- State: covered
- Purpose: specialized protection
- Source: `docs/architecture.md` §4.5, `docs/content-sharing.md` §3
- Representative input: `invalid-zip-bomb.tar.gz` (41 KiB gzip expanding >40 MiB) verified both in-crate and through live HTTP `PUT /content` + semaphore-guarded `POST /finalize`; paths deeper than 16 segments (`proptest`), overlong IDs (`proptest`); route body limit capped at 40 MiB
- Observable expectation: Decompression aborts immediately at 40 MiB boundary with `ExpandedTooLarge` / `400 invalid_skill_package`; path depth >16 rejected
- Level: unit, integration
- Execution group: Default server tests, Provider contract tests
- Boundary: Real gzip/tar parser and semaphore-guarded HTTP upload/finalize handler
- Test file: `server/crates/skill-package/tests/verifier_tests.rs`, `tests/contract/tests/stage2_skill_sharing.rs`
- Test node: `verifies_all_orca_reference_fixtures`, `rejects_paths_deeper_than_16`, `test_skill_001_encrypted_publish_no_plaintext_and_idempotency`
- Command: `cargo test --workspace`
- Evidence: Exit 0 — bounded decompression, semaphore-guarded finalize, and path depth verified (2026-12-01)

### TEST-API-001 — Unified OpenAPI Contract & Error Shape

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/architecture.md` §4.4, `docs/user-approval.md` §6, `docs/content-sharing.md` §3
- Single contract source: `contract/openapi.json`
- Observable expectation: Committed OpenAPI spec matches `utoipa` output with zero diff; console TS types compile cleanly; `/healthz`, `/readyz`, 404, and 501 responses serialize `{code, message}` with CSP & `nosniff` headers and no legacy `/v1/skill-packages/*` routes
- Consumer command and evidence: `npm --prefix console run generate:api-types && npm --prefix console run typecheck && npm --prefix console test` — exit 0 (2 passed)
- Provider command and evidence: `cargo test -p synapse-lab-contract-tests && cargo run -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json` — exit 0 (3 passed)
- Integration command and evidence: Live `127.0.0.1:0` HTTP server verified via `synapse-lab-contract-tests` (`TestServer`/`TestClient`)
- Unverified boundaries: Future linked desktop edition client (not yet implemented)

### TEST-API-002 — API Responses Are Never Cached

- State: covered
- Purpose: specialized protection
- Source: [ADR-0026](docs/adr/0026-signup-email-and-phone.md) decision 9, `docs/client-integration-auth.md` §2, `docs/user-approval.md` §11
- Representative input: Admin sign-in, user detail, contact reveal, user list, signup settings, an unauthenticated `/me`, a failed app login and an unknown admin path; the console page
- Observable expectation: Every API response, errors included, carries `Cache-Control: no-store`; the console page does not
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real router over HTTP
- Test file: `tests/contract/tests/api_hardening.rs`
- Test node: `test_api_002_api_responses_are_never_cached`
- Command: `cargo test -p synapse-lab-contract-tests --test api_hardening`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-API-003 — Unreadable Bodies Get Unified Errors That Never Echo Input

- State: covered
- Purpose: specialized protection, regression protection
- Source: [ADR-0026](docs/adr/0026-signup-email-and-phone.md) decision 10, `docs/client-integration-auth.md` §2 and §10 item 5
- Representative input: Signups with broken JSON holding a phone number, a phone sent as a number, missing fields, and a `text/plain` body; broken JSON on the admin sign-in
- Observable expectation: `400 malformed_json`, `422 invalid_body`, `415 unsupported_media_type` as `{code, message}`; no response contains the phone number, login ID, email or field name that was sent
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real router over HTTP; every handler body uses the same `ApiJson` extractor
- Test file: `tests/contract/tests/api_hardening.rs`
- Test node: `test_api_003_body_errors_are_unified_and_never_echo_input`
- Command: `cargo test -p synapse-lab-contract-tests --test api_hardening`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-AUTH-001 — Unapproved Accounts Never Receive Tokens

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/user-approval.md` §12 #1, §6
- Representative input: Login attempts for `PENDING`, `REJECTED`, `REVOKED`, `DELETED`, and non-existent accounts with both correct and wrong passwords; signup `Idempotency-Key` replay/409 conflict; reject->resubmit->approve->login
- Observable expectation: Wrong password / `DELETED` / non-existent always return `401 invalid_credentials`; correct password on `PENDING`/`REJECTED`/`REVOKED` returns `403 account_*` with no session issued; approved user receives a session
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real auth handler, Argon2id verifier, SQLite DB
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_001_unapproved_accounts_never_receive_tokens`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-002 — Immediate API Revocation & Token Family Protection

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/user-approval.md` §12 #2, §6
- Representative input: `ACTIVE` user with valid access/refresh tokens is revoked by admin; next skill API call uses same access token; separately, refresh token is reused within 60s grace window vs after 60s
- Observable expectation: Next skill API call immediately fails (`401`) after revocation; `session/status` returns `403 account_revoked` (within 30-day retention); refresh within 60s returns same successor token; reuse after 60s revokes entire `family_id`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real auth/session/skill middleware and SQLite DB with `ManualClock`
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_002_immediate_revocation_and_refresh_family_protection`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-014 — Concurrent Refreshes Return Only Stored Tokens

- State: covered
- Purpose: regression protection, critical path
- Source: `docs/client-integration-auth.md` §7.2, §10 item 1 (simulator K1)
- Representative input: Five rounds of eight concurrent refreshes with one refresh token
- Observable expectation: Every `200` carries the same stored successor pair and its access token works; a request that cannot be answered gets `401 session_revoked`; the race revokes nothing and the latest refresh token still rotates
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process, with concurrent requests on the shared SQLite pool. Before the fix, `200` responses carried different pairs, some never stored
- Test file: `tests/contract/tests/auth_hardening.rs`
- Test node: `test_auth_014_concurrent_refresh_returns_only_stored_tokens`
- Command: `cargo test -p synapse-lab-contract-tests --test auth_hardening`
- Evidence: Exit 0 — passed; failed before the fix (2026-12-10)

### TEST-AUTH-015 — Password Change Counts Toward the Login Lock

- State: covered
- Purpose: regression protection, specialized protection
- Source: `docs/client-integration-auth.md` §6.2, §10 item 2 (simulator K2); `docs/user-approval.md` §6
- Representative input: Wrong current passwords through a live session and through a one-time change token after a reset; a success after two failures; the right password while locked; login while locked; 15 minutes later; eight parallel wrong logins
- Observable expectation: Failures count with login's; the fifth locks for 15 minutes and both routes answer `429 too_many_attempts` with `Retry-After`, even to the right password; the session keeps working; a success clears the count; parallel failures are all counted
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process, manual clock. Before the fix the count stayed at zero
- Test file: `tests/contract/tests/auth_hardening.rs`
- Test node: `test_auth_015_password_change_counts_toward_the_login_lock`
- Command: `cargo test -p synapse-lab-contract-tests --test auth_hardening`
- Evidence: Exit 0 — passed; failed before the fix (2026-12-10)

### TEST-AUTH-003 — Profile Update Preserves Session and Skill Ownership

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §12 #5
- Representative input: Admin updates an `ACTIVE` user's `name` and `department` text
- Observable expectation: Existing session remains valid, `user.id` is unchanged, owned skills remain owned by the user, and `audit_logs` records the change in the same transaction
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real admin user-update and skill ownership queries on SQLite
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_003_and_004_profile_update_and_user_deletion`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-004 — Deleted User Login ID Reservation & Asset Disposition

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §12 #6, §4
- Representative input: Admin deletes user with chosen skill/artifact disposition (`transfer`), then a new signup attempts to register the same `loginId`
- Observable expectation: PII and credentials are wiped, sessions revoked, assets transferred as chosen, `reserved_login_ids` HMAC prevents re-signup (`409 login_id_unavailable`), and historical `audit_logs` keep `user_id`
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real deletion transaction and signup endpoint on SQLite
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_003_and_004_profile_update_and_user_deletion`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-005 — Optimistic Locking on Concurrent Admin Decisions

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §12 #7, §3
- Representative input: Two concurrent admin requests (`approve` / `reject`) targeting the same `PENDING` user with the same `version`
- Observable expectation: Exactly one request succeeds and writes `audit_logs` + `user_status_history`; the second fails with `409`
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real concurrent HTTP requests (`tokio::join!`) against SQLite WAL
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_005_006_007_concurrency_rbac_and_isolation`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01). The loser sometimes got a server error instead of `409` (3 of 60 runs on `develop` at `f540035`) because the transition transaction read before writing; after taking the write lock first, 100 of 100 runs passed (2026-12-04)

### TEST-AUTH-006 — Self-Action, Privilege Escalation & Last SystemAdmin Guards

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §12 #8, §9
- Representative input: Admin attempts to revoke own account; `UserAdmin` attempts to modify `SystemAdmin`; destructive/role change after 5-min reauth expiry; unit matrix for sole `SystemAdmin` removal
- Observable expectation: All forbidden actions are rejected (`403`/`409`) with zero state mutation; fresh `reauth` unlocks privileged action
- Level: unit, integration
- Execution group: Provider contract tests, Default server tests
- Boundary: Real RBAC and account domain logic on SQLite
- Test file: `tests/contract/tests/stage1_user_approval.rs`, `server/crates/domain/src/lib.rs`
- Test node: `test_auth_005_006_007_concurrency_rbac_and_isolation`, `admin_safety_guards_prevent_self_escalation_and_last_sysadmin_removal`
- Command: `cargo test --workspace`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-012 — Admin Cookie Outlives 30 Minutes of Use

- State: covered
- Purpose: regression protection, rule protection
- Source: `docs/user-approval.md` §9 (console session), bug found 2026-12-08: the cookie's `Max-Age=1800` was set at sign-in and never renewed, so the browser dropped it 30 minutes after sign-in while the server still slid the session
- Representative input: Sign-in; one request every 20 minutes for an hour; then 30 minutes and one second idle; sign-out
- Observable expectation: The sign-in cookie keeps `HttpOnly; Secure; SameSite=Strict; Path=/admin/api` and has neither `Max-Age` nor `Expires`; the session stays valid for the hour of use; idle beyond the default 30 minutes returns `401` (other limits: TEST-AUTH-016); sign-out answers with `Max-Age=0` and the session no longer works
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock`; the test client sends the cookie regardless of its lifetime, so the browser's own expiry is pinned through the absence of `Max-Age`/`Expires`
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_012_admin_cookie_outlives_thirty_minutes_of_use`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-08); fails on the code before the fix (cookie carried `Max-Age=1800`)

### TEST-AUTH-016 — Each Account Chooses Its Console Idle Timeout

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #41, [ADR-0023](docs/adr/0023-configurable-admin-idle-timeout.md) decisions 1–2, `docs/user-approval.md` §9
- Representative input: A SystemAdmin and an Auditor signed in; `idleMinutes` of 0, 45, 720, 1440, -1, `null` and missing; the change without the CSRF token; each preset; the Auditor changing its own; a new session left idle just under and just over 6 hours
- Observable expectation: Every account starts at 30 and the server settings carry no idle field; only 15, 30, 60, 180 and 360 are accepted (`400 validation_error` or `422`), so there is no "no limit"; without the CSRF token `403 csrf_invalid`; each change answers the session restarted at the new limit, is audited as `admin.idle_timeout.update` with `{from, to}` and leaves the account's `version` alone; an account without the SystemAdmin role sets its own and the other account keeps its value; a new session lasts the account's idle time and use slides it
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock`
- Test file: `tests/contract/tests/admin_session_timeout.rs`
- Test node: `test_auth_016_each_account_chooses_its_idle_timeout`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_session_timeout`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-AUTH-017 — Idle Timeout Changes Reach the Account's Own Sessions Only

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0023](docs/adr/0023-configurable-admin-idle-timeout.md) decision 3
- Representative input: One account signed in twice under 6 hours and another account signed in; the first account cuts its limit to 15 minutes; later two fresh sessions of the first account, one raising the limit to 1 hour and the other used afterwards
- Observable expectation: Shortening cuts the account's other session to 15 minutes from the change and both end 15 minutes and one second later, while the other account's session keeps its own time; lengthening restarts the session that changed it at the new hour and leaves the other session's time until its next use, which slides it to the new hour
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock`
- Test file: `tests/contract/tests/admin_session_timeout.rs`
- Test node: `test_auth_017_idle_timeout_change_reaches_own_sessions_only`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_session_timeout`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-AUTH-018 — Session Check Never Extends, Extension Does

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0023](docs/adr/0023-configurable-admin-idle-timeout.md) decisions 4–5, `docs/user-approval.md` §9 (admin API)
- Representative input: `GET /admin/api/auth/session` after 20 and 25 idle minutes; `POST /admin/api/auth/session/extend` with and without `X-CSRF-Token`; the check, the extension and the idle timeout change at and after the limit; no cookie
- Observable expectation: The check reports `idleMinutes` and a `remainingSeconds` that keeps falling; the extension restarts it at the full limit and without the CSRF token gets `403 csrf_invalid`; once the session ended, or without a cookie, all answer `401 unauthorized`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock`
- Test file: `tests/contract/tests/admin_session_timeout.rs`
- Test node: `test_auth_018_session_check_and_extension`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_session_timeout`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-AUTH-019 — Console Account Changes Its Own Password

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #45, [ADR-0024](docs/adr/0024-console-own-password-change.md) decisions 1, 2, 4, 5, `docs/user-approval.md` §9 (admin API)
- Representative input: A SystemAdmin signed in; `POST /admin/api/auth/password` without the CSRF token, without a console session and with an app token; four wrong current passwords (below the limit of five in a row, TEST-AUTH-029); the same password, one too short, one containing the login ID, a common one, 129 characters, a missing `newPassword`; then a valid change 90 seconds later; old and new passwords on the console and app sign-ins
- Observable expectation: `403 csrf_invalid`, `401 unauthorized` and `401` for the app token; wrong current passwords get `401 invalid_credentials` and leave `failed_count` at 0; policy refusals get `400 validation_error` (or `422`); after all refusals `version`, `password_changed_at`, the audit log and the session are untouched and `GET` answers `changedAt: null`; the change answers `changedAt` at the server time, bumps `version` once, writes one `admin.password_change` with `{endedConsoleSessions, endedAppSessions}` and no password in any audit record; the old password then fails on both sign-ins and the new one works on both
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock`
- Test file: `tests/contract/tests/admin_password_change.rs`
- Test node: `test_auth_019_console_account_changes_its_own_password`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_password_change`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-AUTH-020 — Console Password Change Ends the Account's Other Sessions

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0024](docs/adr/0024-console-own-password-change.md) decisions 3–4
- Representative input: One account signed in to two consoles and two app sessions, another account signed in to the console and the app; the first account changes its password in one console; the other account then changes its password in the app; then a SystemAdmin resets the other account's password
- Observable expectation: The console that changed it keeps working, state changes included; the account's other console session gets `401 unauthorized` and both app sessions `401`, revoked as `password_changed`; the other account's sessions keep working; the app change shows as that account's `changedAt` from `GET /admin/api/auth/password`; the reset leaves `password_changed_at` as it was
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock`
- Test file: `tests/contract/tests/admin_password_change.rs`
- Test node: `test_auth_020_console_password_change_ends_the_accounts_other_sessions`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_password_change`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-AUTH-007 — App Token vs Admin Cookie/CSRF Isolation

- State: covered
- Purpose: specialized protection
- Source: `docs/user-approval.md` §12 #9, §9
- Representative input: Valid `SystemAdmin` user's app Bearer token sent to `/admin/api/*`; valid admin cookie sent to mutating `/admin/api/*` without `X-CSRF-Token`; admin idle timeout after 30 minutes
- Observable expectation: App Bearer token is rejected (`401`) on `/admin/api/*`; missing CSRF token is rejected (`403 csrf_invalid`); admin cookie sets `HttpOnly; Secure; SameSite=Strict`; idle >30m expires session
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real `axum` routers, cookie/CSRF extractors, and `ManualClock`
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_005_006_007_concurrency_rbac_and_isolation`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-008 — Forced Password Change & Temp Password Expiration

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §6, §9
- Representative input: 5 failed logins trigger lockout without breaking active session; admin resets user password; audit logs checked for secret absence; user logs in with expired temp password (>24h) vs valid temp password; uses `changeToken` on `/v1/synapse-lab/me` vs `POST /v1/synapse-lab/auth/password`
- Observable expectation: Expired temp password fails (`401`); valid temp password returns `403 password_change_required` with `details.changeToken`; `changeToken` rejected on other routes and accepted once on `auth/password` returning `{session}`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real auth/password handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/stage1_user_approval.rs`
- Test node: `test_auth_008_forced_password_change_temp_expiry_and_lockout`
- Command: `cargo test -p synapse-lab-contract-tests --test stage1_user_approval`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-AUTH-009 — Login and Status Responses Are Minimal

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/adr/0013-remove-offline-lease-and-device.md`, `docs/user-approval.md` §6
- Representative input: A login that still sends an old `device` object; `session/status` with and without a body; `GET /me`
- Observable expectation: The login response holds only `session`; the status response holds only `status`, `nextCheckSeconds` and `unreadNotifications`; `/me` still reports `skillAccess`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real auth handlers on SQLite
- Test file: `tests/contract/tests/login_response.rs`
- Test node: `test_auth_009_login_and_status_responses_are_minimal`
- Command: `cargo test -p synapse-lab-contract-tests --test login_response`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-AUTH-010 — Signup Settings Carry Only Run-Time Values

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/adr/0015-signup-department-free-text.md`, `docs/client-integration-auth.md` §5.1
- Representative input: `GET /v1/synapse-lab/signup-settings` without authentication; the removed `GET /v1/synapse-lab/signup-form` and `GET /admin/api/departments`
- Observable expectation: The response holds exactly `signupEnabled`, `links` (`null` without a configured public address), `termsVersion` and `termsText`, matching the administrator settings; the removed routes answer `404`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real signup and settings handlers on SQLite
- Test file: `tests/contract/tests/signup_department.rs`
- Test node: `test_auth_010_signup_settings_carry_only_runtime_values`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_department`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-AUTH-011 — Department Is Optional Free Text

- State: covered
- Purpose: rule protection
- Source: `docs/adr/0015-signup-department-free-text.md`, `docs/client-integration-auth.md` §5.2–5.3, `docs/user-approval.md` §5
- Representative input: Signups with a padded department, without the field, with `null`, with blanks, with 100 and 101 Hangul characters; a resubmission with a new department; administrator updates that change, omit and clear the department, and one over 100 characters
- Observable expectation: Text is stored trimmed; missing, `null` and blank mean none; 101 characters answer `400 validation_error` with `details.field = "department"`; the resubmission replaces it; an omitted field keeps it and an empty one clears it
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real signup, resubmit and admin user handlers on SQLite
- Test file: `tests/contract/tests/signup_department.rs`
- Test node: `test_auth_011_department_is_optional_free_text`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_department`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-AUTH-013 — User Detail Shows the Latest Terms Agreement and Its Text

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 (`GET /users/{id}`), `docs/design-console.md` §8 (user approvals)
- Representative input: Two signups under the current terms; the bootstrap administrator; new terms (version and two-line text) set in the settings, a rejection and a resubmission of the first signup under them
- Observable expectation: The user detail carries `termsVersion`, `termsText` and `termsAgreedAt` of the signup; the bootstrap administrator has none; after the resubmission they name the new terms and text and a time no earlier than the first; the applicant who did not resubmit keeps the old version and text
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real signup, resubmit, settings and admin user handlers on SQLite
- Test file: `tests/contract/tests/signup_department.rs`
- Test node: `test_auth_013_user_detail_carries_latest_terms_agreement`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_department`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-AUTH-024 — Account Page Shows the Account's Own Details in Full

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #62, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md) decision 2, [ADR-0026](docs/adr/0026-signup-email-and-phone.md)
- Representative input: An auditor whose email and phone an administrator filled in and a `bootstrap-admin` administrator without them, each calling `GET /admin/api/auth/account`; a call without a session and one with a bearer token
- Observable expectation: The auditor gets its name, login ID, email and phone exactly as stored, `avatar: "initial"` and an empty `groups`; the other account gets no email or phone; each sees only its own id; the response carries `Cache-Control: no-store`; no session and a bearer token get `401 unauthorized`; reading one's own details writes no audit entry and the plaintext appears in no audit metadata
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_024_account_page_shows_the_accounts_own_details`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-14)

### TEST-AUTH-025 — Account Picks an Avatar From the Fixed List

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #62, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md) decision 3, ADR-0023 (preference of the account holder)
- Representative input: `PUT /admin/api/auth/avatar` with unlisted IDs (empty, `face-00`, `face-24`, `face-99`, upper case, a path, trailing space, `critter-00`, `critter-24`, `geo-00`, `geo-24`, `pixel-00`, `pixel-24`, `face-+1`, `initial2`), without the CSRF token, without a session, then with each of the 93 listed IDs (`initial` and `01` to `23` in `face-`, `critter-`, `geo-`, `pixel-`) and a last one; a new sign-in; the other account
- Observable expectation: Off-list IDs get `400 validation_error` and change and audit nothing; no CSRF token gets `403 csrf_invalid` and no session `401`; each listed ID is answered `200 {avatar}` with `no-store`; the last one chosen stays after a new sign-in and belongs to that account only; `users.version` is unchanged; one `admin.avatar.update` is written per change with `{from, to}`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_025_account_picks_an_avatar_from_the_fixed_list`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-16, issue #87: 24 IDs)

### TEST-AUTH-026 — Activity Lists Only the Account's Own Entries, Ten at a Time

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #62, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md) decision 4
- Representative input: A system administrator with 24 timed avatar changes and its sign-ins, and an auditor with one change, each paging `GET /admin/api/auth/activity` with `nextCursor`; a malformed cursor; no session
- Observable expectation: Pages hold 10, 10, then the rest; every one of the account's own audit rows appears once and none of another account's; newest first; the first entry is `admin.avatar.update` on the account itself with its login ID as `targetLabel`; an `Auditor` may call it; items carry exactly `id`, `createdAt`, `action`, `targetType`, `targetId`, `targetLabel` and `result`, never metadata; `no-store`; a malformed cursor gets `400 validation_error` and no session `401`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_026_activity_lists_only_the_accounts_own_entries_ten_at_a_time`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-14)

### TEST-AUTH-027 — Account Changes Its Own Name, Email, Phone and Department With the Current Password

- State: covered
- Purpose: rule protection, specialized protection
- Source: issues #62 and #74, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md) decision 2, [ADR-0026](docs/adr/0026-signup-email-and-phone.md)
- Representative input: `PATCH /admin/api/auth/account` four times with a wrong current password (below the limit of five in a row, TEST-AUTH-029) and once with none; blank, 200-character and malformed name, email and phone values, a 101-character department, an empty body and the name or department it already has; no CSRF token and no session; then all three at once with surrounding blanks, a new department and a blank one that clears it, only the phone, and an email it already holds; a new sign-in; the auditor's own details
- Observable expectation: A wrong password gets `401 invalid_credentials` and leaves `failed_count` at 0, a missing one `422 invalid_body`; every bad or unchanged value gets `400 validation_error`; after all refusals `version`, name and contact are untouched; no CSRF token gets `403 csrf_invalid` and no session `401`; the full change answers `200` with `no-store`, trimmed values, the unchanged login ID, bumps `version` once and stores the contact sealed (no email or phone text in the column); changing only the phone keeps the email and the name; an already held value is `400`; `/auth/me` shows the new name after a new sign-in; the department starts as the one given at bootstrap, takes a trimmed new value and is cleared by a blank one (clearing an empty one is `400`); each change writes one `admin.account.update` whose metadata has only the four `…Changed` booleans and no value anywhere in `audit_logs`; the auditor's details did not move; the change appears in the account's own activity
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_027_account_changes_its_own_details_with_the_current_password`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-14)

### TEST-AUTH-028 — Activity Details Are an Allowlist of the Audit Metadata

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #62, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md) decision 4
- Representative input: A system administrator changing its avatar, idle timeout and profile through the real handlers and changing its password; audit rows it acted in, written with metadata that also holds another account's email, ID, name and roles, a skill name and scan findings, a 900-character reason, a blank reason, an avatar entry with only one side, and one that is not JSON
- Observable expectation: The avatar entry shows `from`/`to`, the idle timeout `from`/`to` as minutes, the profile change `changed` with only the field names, the password change the counts of ended sessions; a reason is trimmed and cut to 500 characters, a blank reason and unreadable metadata give no details; another account's edit shows field names only; actions without an allowlist (scan rejection, contact view) give none; an avatar entry missing one side gives none; no dropped value (`leak@corp`, `usr_other`, `Other Person`, `private-skill`, `SYSTEM_ADMIN`, `usr_p`) appears anywhere in the response
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_028_activity_details_are_an_allowlist_of_the_audit_metadata`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-14)

### TEST-AUTH-029 — Five Wrong Current Passwords Lock the Console's Password Checks

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #74, [ADR-0033](docs/adr/0033-console-current-password-lock.md), [ADR-0024](docs/adr/0024-console-own-password-change.md) decision 5
- Representative input: One account answers wrong current passwords across `PATCH /admin/api/auth/account`, `POST /admin/api/auth/reauth` and `POST /admin/api/auth/password` (four, then a fifth); then the right password on all three; 600 s later; the console session and a new console login; another account's own change; 301 s more (the lock has run out); one wrong answer, a right one, four more wrong ones; an account locked and then reset by an administrator
- Observable expectation: The first four wrong answers get `401 invalid_credentials` with `details.failedAttempts` 1 to 4 of `maxAttempts` 5, the fifth `429 too_many_attempts` with `Retry-After: 900`, `details.retryAfterSeconds` 900 and `failedAttempts` 5; `failed_count` and `locked_until` of the app lock stay untouched; while locked the right password is refused on all three with the time left (300), the details and version are unchanged, the console session and a new login still work and another account is unaffected; each wrong answer is one `admin.password_check` audit entry with result `FAILURE` and no password in its metadata, shown in the account's own activity; after the lock runs out one wrong answer counts as one, a right answer clears the count and four more wrong ones do not lock; `GET /admin/api/auth/account` reports `passwordCheckLockedSeconds` (300 after 600 of the 900 s) while locked, nothing for another account and nothing once the time ran out; an administrator's password reset clears the lock of the account it resets
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_029_five_wrong_current_passwords_lock_the_console_checks`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-AUTH-030 — A Console Password Change Makes the Linked Client Sign In Again

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #74, [ADR-0024](docs/adr/0024-console-own-password-change.md) decision 3, [ADR-0032](docs/adr/0032-own-details-change-console-only.md) decision 3, `docs/client-integration-auth.md` §8
- Representative input: An account with an app session and a console session, another account with an app session; the first account changes its password in the console; the old access token and the old refresh token are used; the old password and the new one sign in to the app; the other account refreshes
- Observable expectation: The old access token gets `401 session_revoked` before and after the new sign-in; refreshing with the old refresh token gets `401 session_revoked` and issues no token; the old password gets `401`; the new password issues a different, working access and refresh token pair; the other account's refresh still answers `200`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_password_change.rs`
- Test node: `test_auth_030_console_password_change_makes_the_app_sign_in_again`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_password_change`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-AUTH-031 — Profile Changes Show in the User's Flow by Field Name

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #74, [ADR-0034](docs/adr/0034-profile-changes-in-the-users-flow.md), [ADR-0030](docs/adr/0030-account-page-avatar-activity.md) decision 2
- Representative input: An administrator fills in an auditor's email and phone through `PATCH /admin/api/users/{id}`; the auditor changes the name and department with the current password after a wrong password and an unchanged name were refused; the administrator changes the department through the API; `GET /admin/api/approvals/history/user/{id}` for the auditor and for an account never changed
- Observable expectation: `profileChanges` lists, oldest first, `email,phone` by the administrator, `name,department` by the auditor (the actor is the account itself) and `department` by the administrator, and nothing for the refused attempts; `entries` is exactly what it was; the list holds no email, phone, department or password value; an account never changed has no `profileChanges` key
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real handlers with `ManualClock` on SQLite
- Test file: `tests/contract/tests/admin_account.rs`
- Test node: `test_auth_031_profile_changes_show_in_the_users_flow_by_field_name`
- Command: `cargo test -p synapse-lab-contract-tests --test admin_account`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-AUTH-032 — The Links Are the Public Origin Plus the Page Paths

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #78, [ADR-0042](docs/adr/0042-signup-page-and-link.md) decision 1, [ADR-0044](docs/adr/0044-open-account-pages-and-recovery.md) decision 4, [ADR-0035](docs/adr/0035-signup-on-a-server-web-form.md) decision 3
- Representative input: `signup-settings` with no public address, then with `https://admin.corp.example/` set, then with signups paused; a second set; addresses carrying user info, a path, a query or a scheme other than http(s)
- Observable expectation: `links` is `null` before and `{signup: https://admin.corp.example/signup, resubmit: https://admin.corp.example/signup/resubmit}` after, with no `signupUrl`; the links stay when signups are paused; the address is taken once; every address that could carry more than an origin is refused and leaves `links` `null`
- Level: unit, contract
- Execution group: Provider contract tests
- Boundary: Real settings handler on SQLite; the origin check as a unit
- Test file: `tests/contract/tests/signup_department.rs`, `server/crates/api/src/state.rs`
- Test node: `test_auth_032_links_are_the_public_origin_plus_the_page_paths`, `accepts_a_bare_origin_and_drops_the_trailing_slash`, `refuses_anything_that_could_carry_more_than_an_origin`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_department`, `cargo test -p synapse-lab-api --lib public_origin`
- Evidence: Exit 0 — passed (2026-12-16)

### TEST-AUTH-033 — Email and Phone Are Optional at Signup, the Purpose Is Not

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #78, [ADR-0043](docs/adr/0043-signup-email-phone-purpose-optional.md), [ADR-0026](docs/adr/0026-signup-email-and-phone.md) decision 1
- Representative input: Signups with neither email nor phone, with blanks, and with `null`; a signup without a purpose, with a blank one and with a short one; a malformed email and a 6-digit phone; a signup with only a phone; a full signup, rejected, then resubmitted without email and phone
- Observable expectation: The first three are accepted and show no masked email or phone and an empty reveal; a missing purpose answers `422 invalid_body`, a blank or short one `400 validation_error` with `details.field` `purpose`; each malformed contact value answers `400 validation_error` naming its field without echoing the value; a phone alone is kept alone; the resubmission clears the contact while the first submission still shows its email
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real signup, resubmit, approval queue, admin user, decision history and reveal handlers on SQLite
- Test file: `tests/contract/tests/signup_contact.rs`
- Test node: `test_auth_033_email_and_phone_are_optional_and_the_purpose_is_not`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_contact`
- Evidence: Exit 0 — passed (2026-12-16)

### TEST-AUTH-034 — Console Sign-In Tells an Unapproved Account Its State, After the Password

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0044](docs/adr/0044-open-account-pages-and-recovery.md) decision 5, `docs/user-approval.md` §6
- Representative input: Console sign-in as an applicant (pending), then rejected with a reason, then another applicant approved and revoked; each with the right password; a wrong password; an unknown login ID
- Observable expectation: The right password answers `403 account_pending`, `403 account_rejected` with `details.reason`, `403 account_revoked` and opens no session; a wrong password or unknown ID answers `401 invalid_credentials` whatever the state
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real console sign-in, user approval and revoke handlers on SQLite
- Test file: `tests/contract/tests/signup_contact.rs`
- Test node: `test_auth_034_console_sign_in_tells_an_unapproved_account_its_state`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_contact`
- Evidence: Exit 0 — passed (2026-12-16)

### TEST-UI-045 — The Console Login Screen Tells an Unapproved Account Its State and Links to the Open Pages

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0044](docs/adr/0044-open-account-pages-and-recovery.md) decisions 1, 5 and 6
- Representative input: The login screen against a fake server answering `account_pending`, `account_rejected` with a reason holding markup, `account_revoked` and `invalid_credentials`; the screen with no answer; the two recovery pages; the shipped binary asked for the recovery paths
- Observable expectation: A pending account sees a status notice (no error alert, no link) and the password field is emptied; a rejected one sees the reason as plain text, nothing after it, and a "resubmit" link at the bottom right to `/signup/resubmit` with nothing in it; a revoked one sees its notice; a wrong password stays an alert with no notice; the screen has, in this order, links to `/recovery/login-id`, `/recovery/password` and `/signup` ("회원가입") under a rule that separates them from the sign-in button, the first at the left edge, the second centred and the third at the right edge, and a black sign-in button (`btn-primary`), a "remember ID" box under the password (off by default; after a sign-in with it ticked only the login ID is kept in browser storage, never the password; the next visit fills the ID and ticks the box; clearing the box forgets it at once; a wrong password or an unticked box keeps nothing) and a Korean/English control (the signup page's fixed-width segmented control) that shows Korean by default, switches the whole screen and is remembered with the console's own language; each recovery page points to an administrator, sends no request and links back to `/console/`, and can be read in English; the binary serves both recovery paths as the same page with no cookie and `no-referrer`, and `/recovery` and `/recovery/other` are `404`
- Level: unit, e2e
- Execution group: Consumer contract tests, Default server tests
- Boundary: Vitest jsdom with a fake `fetch`; the shipped binary over HTTP
- Test file: `console/src/App.test.tsx`, `console/src/Signup.test.tsx`, `server/crates/api/tests/e2e.rs`
- Test node: `says a pending account awaits approval, in words and not as an error`, `shows a rejection's reason as plain text and offers to send the request again`, `tells a revoked account so, and keeps a wrong password an error with no state in it`, `has links to forgot login ID, forgot password and sign up, in that order, under a rule below the sign-in button`, `offers Korean and English on the login screen, Korean by default, and remembers the choice`, `shows the login screen in the language already chosen`, `is off by default, sits under the password and keeps nothing until someone signs in`, `keeps the login ID, never the password, after a successful sign-in with the box ticked`, `fills the ID and ticks the box on the next visit, and forgets it when the box is cleared`, `keeps nothing when the box is not ticked, and nothing after a wrong password`, `is in the language of the screen`, `point to an administrator, send nothing, and lead back to sign-in`, `offers English and remembers the choice like the signup page`, `test_pkg_003_install_serve_backup_restore_with_the_shipped_binary`
- Command: `npm --prefix console test`, `SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo test -p synapse-lab-api --test e2e`
- Evidence: Exit 0 — 312 console tests passed, e2e passed (2026-12-16)

### TEST-UI-040 — Profile Changes Among a Flow's Steps

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #74, [ADR-0034](docs/adr/0034-profile-changes-in-the-users-flow.md), `docs/design-console.md` §7 (flow timeline)
- Representative input: A user's flow with a signup request, an approval and two detail changes (by an administrator and by the holder); the same flow folded and expanded in the user detail; a flow with no decision left; a flow with one step and no change; the English language
- Observable expectation: The steps and changes are in time order with `정보 변경`, the changed field names (`바뀐 항목 이메일, 전화번호`) and `이름(아이디)`, none of them red and none with a value; folded, the flow shows the approval and not the later change, and expanding shows all with the count including changes; with no decision the latest change shows; a one-step flow offers no expand button; the English words are `Details changed` and `Changed Phone`; an expanded flow taller than its box scrolls inside it with the `scroll-on-hover` class, so its scrollbar shows only while the pointer is over the flow (issue #84; the look is checked by eye on the test board)
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a stubbed API client; checks the class, not the real scrollbar
- Test file: `console/src/components/DecisionTimeline.test.tsx`, `console/src/components/DecisionFlow.test.tsx`, `console/src/ApprovalInbox.test.tsx`
- Test node: `puts detail changes among the steps by time, with names of fields and who changed them`, `words a detail change in English`, `DecisionFlow`, the expanded user flow check in `ApprovalInbox`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-UI-041 — Locked Password Checks Switch the Profile and Password Buttons Off With a Reason on Hover

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #74, [ADR-0033](docs/adr/0033-console-current-password-lock.md) decisions 7–8, `docs/design-console.md` §7 (`계정`)
- Representative input: `설정 > 계정` of an account whose `GET /admin/api/auth/account` reports 720 s of lock; hovering and focusing the buttons, pressing them, pressing Escape; an account with no lock; a refused save in the profile dialog that answers `429` with 900 s, then cancel, then 901 s on a fake clock; the same refusal in the password dialog
- Observable expectation: Both buttons are `aria-disabled` and dimmed but not `disabled`, the pencil loses its native title, pressing opens no dialog; hovering or focusing shows a `role="tooltip"` reading `현재 비밀번호를 여러 번 잘못 입력해 잠겼습니다. 12분 뒤에 다시 시도할 수 있습니다.` that the button points to with `aria-describedby`, leaving or Escape removes it; with no lock the buttons are plain, keep their title, show no tip and open the dialogs; a `429` inside a dialog switches its save button off and both page buttons off when it closes, and the buttons switch back on by themselves when the time is up
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch` and fake timers
- Test file: `console/src/Account.test.tsx`, `console/src/PasswordChange.test.tsx`
- Test node: `switches the profile and password buttons off while the checks are locked, and says why on hover`, `has the buttons on and no tip when nothing is locked`, `switches both buttons off at once when a try inside the dialog reaches the lock, and back on when it ends`, `writes the lock under the fields with 5/5, the time left and that the sign-in stays`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 253 passed across the console suite (2026-12-15)

### TEST-UI-042 — Dialogs Are Drawn on the Page's Top Layer, so Their Dimming Covers the Settings Menu

- State: covered
- Purpose: rule protection, specialized protection
- Source: owner's report 2026-12-15 (issue #74 review), `docs/design-console.md` §7 (`계정`)
- Representative input: `설정 > 계정` with the profile dialog opened, cancelled, and the password dialog opened
- Observable expectation: Each dialog is a direct child of the document body with the full-window overlay classes, not inside the settings page, whose entry animation holds its end state and makes it the frame of a fixed overlay; so the dimming covers the settings menu beside the page and the menu cannot be pressed while a dialog is open. The same holds for the other dialogs (confirmation, avatar, temporary password, terms editor), which are drawn the same way
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/Account.test.tsx`
- Test node: `draws its dialogs on the page's top layer, so the dimming covers the settings menu too`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-UI-043 — Light Theme Is Neutral Grey With an Ink-Black Key Colour; Buttons and Pills Share Colour Classes

- State: covered
- Purpose: rule protection
- Source: owner's request 2026-12-15 (issue #81), ADR-0037, ADR-0038, `docs/design-console.md` §4
- Representative input: `console/src/styles/tokens.css` and the console component sources
- Observable expectation: Every light surface, border, text and rail token is neutral (channels within one step); `--accent-primary` is `#171717` with hover `#3a3a3a` and pressed `#000000`, and no accent token keeps its old orange; the rail, selected-item and hover tokens equal the reference image values; the dark theme defines every new button and rail token; `btn-outline`, `btn-primary`, `btn-danger` and `btn-danger-solid` each define a hover and a pressed face that skip disabled buttons, and a focus ring; no component carries its own `hover:bg-[var(--accent-primary-hover)]`; the pill tokens match the reference colours, every pill text keeps 4.5:1 contrast in both themes, and the chip classes are fully round and use only pill tokens. In the user approval list a signup reads `신규` in a green pill and a resubmission `재신청` in an orange one; in the skill approval list and detail a change reads `변경` in an orange pill, a contribution badge is a grey outlined pill, and the status in the detail header is an orange pill while pending. The `구분` column of the approval lists is a percentage share (not fixed pixels) whose pill is never clipped, review pills never wrap, and a skill-name button ends in an ellipsis with the full name as its tooltip. The skill list reads 스킬명, 소유자 (`이름 (아이디)`), 버전 with no icon before the name, and shows `변경 대기 N건` (tooltip) and `차단 N` as the same outlined pills as the review result beside the version count.
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom; the stylesheet is read from disk because Vitest does not load CSS
- Test file: `console/src/ButtonTone.test.tsx`, `console/src/UserDeletion.test.tsx`, `console/src/SkillReview.test.tsx`, `console/src/ListFilters.test.tsx`, `console/src/SkillDeletion.test.tsx`, `console/src/SkillGovernance.test.tsx`
- Test node: `takes its greys from neutral values, with no blue cast`, `uses an ink-black key colour and no orange`, `matches the reference rail: grey rail, grey selected item with an edge, lighter hover`, `gives the dark theme the same set of button and rail tokens`, `defines hover and pressed faces that skip disabled buttons`, `keeps the black important button for the account sign-out and the sign-in button alone; every other action is a default button`, `is used by every button, so none carries its own accent hover face`, `marks the selected row of every list with a Hanwha-orange bar, not the ink key colour`, `takes the reference colours for the three meanings`, `keeps the text of every pill readable (4.5:1) in both themes`, `is drawn by the shared chip classes as a fully round pill on the pill tokens`, `heads a signup's detail with the request kind, as in the list, instead of its status`, `tells signups from resubmissions and filters by kind` (including the column order 선택·아이디·이름·구분·부서·신청 시각, no icon before the login ID, and the pills of the kind menu), `filter skill requests by kind and period`, `lists deletion requests among share requests under 전체 and decides them there (issue #61)`, `draws the request kind as pills in the list and the detail header: a change needs a look, a contribution is only information` (the contribution is said in the header and a note, not as a list chip), `lists 선택, 스킬, 게시자, 구분, 요청 시각, 검토 결과, with the publisher as name (ID) and the review as plain pills`, `shows a dash in the review column when a request has no scripts and no warnings`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 268 passed across the console suite (2026-12-15)

### TEST-AUTH-021 — A Given Email Address and Phone Number Are Checked and Kept

- State: covered
- Purpose: rule protection
- Source: `docs/adr/0026-signup-email-and-phone.md` decisions 1–4, `docs/client-integration-auth.md` §5.2–5.3, §7.4, `docs/user-approval.md` §5; issue #42
- Representative input: Signups with `jane.doe`, `jane@corp`, `jane doe@corp.com`, `123456`, `010.1234.5678` and 16 digits; a padded valid signup and a second account with the same email; a resubmission with a 4-digit phone, and a valid one with new values; approval and `GET /me`
- Observable expectation: Malformed ones answer `400 validation_error` with `details.field` `email` or `phone` and without the submitted value, and none of them stores an account; values are kept trimmed as written; the same email is accepted twice; the user detail carries only `emailMasked`/`phoneMasked` and the reveal returns the full values; the resubmission must carry both and replaces them; each submission copy in the decision history keeps what it carried (masked, revealed per copy); `/me` returns the latest values in full
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real signup, resubmit, admin user, decision history, reveal and `/me` handlers on SQLite. The format and mask rules themselves are unit-tested in `synapse-lab-domain` (`signup_email_rules`, `signup_phone_rules`, `contact_masks_keep_only_a_hint`)
- Test file: `tests/contract/tests/signup_contact.rs`, `server/crates/domain/src/lib.rs`
- Test node: `test_auth_021_given_email_and_phone_are_checked_and_kept`; `tests::signup_email_rules`, `tests::signup_phone_rules`, `tests::contact_masks_keep_only_a_hint`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_contact`; `cargo test -p synapse-lab-domain --lib`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-AUTH-022 — Administrators Edit Contact Details, Deletion Wipes Them

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/adr/0026-signup-email-and-phone.md` decisions 4–6, `docs/user-approval.md` §4 (삭제), §9 (`PATCH /users/{id}`)
- Representative input: The bootstrap administrator; a signup; `PATCH` with a padded email and a new phone, with only a name, with `""`, `new@`, `" "` and `12`; `PATCH` giving the bootstrap administrator an email; deletion of the signed-up account
- Observable expectation: The bootstrap administrator has neither value; a change is stored trimmed and a change to one keeps the other (checked through the reveal); an omitted field keeps the value; blank or malformed values answer `400 validation_error` naming the field (they cannot be cleared); an account without values can be given one; after deletion `contact_sealed` is empty, the submission copies are gone and the reveal answers `404`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real admin user handlers over HTTP; the deleted row and copies are read from the database
- Test file: `tests/contract/tests/signup_contact.rs`
- Test node: `test_auth_022_admin_edits_contact_and_deletion_wipes_it`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_contact`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-AUTH-023 — Contact Details Are Encrypted, Masked, and Revealed Only With an Audit Entry

- State: covered
- Purpose: specialized protection, rule protection
- Source: [ADR-0026](docs/adr/0026-signup-email-and-phone.md) decisions 7–8, `docs/user-approval.md` §9 (`POST /users/{id}/contact`, `POST /approvals/history/user/.../contact`), §11
- Representative input: Two signups; the stored `contact_sealed` values; user detail, user list and decision history responses; reveals of an account and of a submission by the system administrator; a submission under another account and an unknown account; an Auditor and a SkillAdmin; a session without CSRF token; a sealed value copied to another account's row
- Observable expectation: No stored value contains the email, the phone or their last digits; detail, list and history responses carry no full value; each successful reveal writes exactly one `user.contact_view` with the viewer, the account and `{source}`/`requestId` and no value anywhere in `audit_logs`; a mismatched submission or unknown account answers `404` without an audit entry; the auditor may reveal submissions but not accounts (`403`), the skill administrator neither, the session without CSRF gets `403`; the moved sealed value does not open (`500 internal_error`, no plaintext)
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP; stored values and audit rows read from SQLite. User-approval deputies are covered by `TEST-DEL-002`
- Test file: `tests/contract/tests/signup_contact.rs`
- Test node: `test_auth_023_contact_is_encrypted_masked_and_reveal_is_audited`
- Command: `cargo test -p synapse-lab-contract-tests --test signup_contact`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-CRYPTO-001 — Envelope Encryption, AAD Binding & Key Wrapping

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/content-sharing.md` §4
- Representative input: Encrypt content with AES-256-GCM + target AAD, wrap content key under master key (`kid`), rotate master key ring, hash/verify Argon2id password; attempt decryption with tampered ciphertext, or swapped target ID/version AAD
- Observable expectation: Valid roundtrip recovers exact plaintext; any tamper, AAD swap, or wrong key fails authentication; `kid` rotation unwraps keys under previous master key
- Level: unit
- Execution group: Default server tests
- Boundary: Real `server/crates/crypto` implementation
- Test file: `server/crates/crypto/src/lib.rs`
- Test node: `tests::envelope_encryption_aad_binding_and_key_wrapping`, `tests::argon2id_and_hmac_work`
- Command: `cargo test -p synapse-lab-crypto`
- Evidence: Exit 0 — 3 passed, 0 failed (2026-12-01)

### TEST-SKILL-001 — Encrypted Skill Publish, No Plaintext on Disk & Idempotency

- State: covered
- Purpose: critical path, rule protection
- Source: `docs/architecture.md` §9 Stage 2, `docs/content-sharing.md` §3–§4
- Representative input: Reserve upload (`Idempotency-Key`), upload zip-bomb & mismatched reservation IDs & valid bundle, finalize (`Idempotency-Key`); retry with same key + same body vs different body; inspect server blob storage directory; test non-owner new-version attempt
- Observable expectation: Same key + same body replays identical response; same key + different body returns `409`; stored blob is non-plaintext ciphertext; temporary upload blob is removed after finalize; the finalized version is `PENDING`; `packageId`/`versionId`/`bundleName` mismatch and zip-bomb are rejected (`400`); a non-owner gets `404` before approval and `403` after
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real upload/finalize handlers, `skill-package`, `crypto`, SQLite, and tempdir blob store
- Test file: `tests/contract/tests/stage2_skill_sharing.rs`
- Test node: `test_skill_001_encrypted_publish_no_plaintext_and_idempotency`
- Command: `cargo test -p synapse-lab-contract-tests --test stage2_skill_sharing`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-SKILL-002 — Plaintext Delivery Gating & Version Blocking / Link Revocation

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/architecture.md` §9 Stage 2–3, `docs/content-sharing.md` §3–§4
- Representative input: Approve the published version; download as `ACTIVE` User B and assert byte-for-byte parity with the published archive, the `X-Skill-Archive-Sha256` and `no-store` headers, and that `POST .../key` is gone (`404`); verify `audit_logs` records `skill.publish` and `skill.download` (downloader, no content) and no `skill.key_issue`; block version through the admin API (`403`), unblock, stale `version`, repeated block, revoke User B (`401`), delete skill
- Observable expectation: Delivery succeeds only for `ACTIVE` user + non-blocked version and writes `audit_logs`; blocked version and revoked user are denied immediately; block/unblock require the current `version` (block also a reason) and are audited
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real skill/share handlers on SQLite + blob tempdir
- Test file: `tests/contract/tests/stage2_skill_sharing.rs`, `tests/contract/tests/stage3_skill_governance.rs`
- Test node: `test_skill_002_plaintext_delivery_revocation_and_blocking`, `test_skill_002_admin_version_block_is_enforced_on_app_api`
- Command: `cargo test -p synapse-lab-contract-tests`
- Evidence: Exit 0 — passed (2026-12-01)
- Unverified boundaries: Deletion of cached content on already-installed PCs is linked-edition behaviour; `session/status` carries no blocked-version list yet

### TEST-SKILL-003 — Audited Plaintext Inspection

- State: covered
- Purpose: specialized protection, rule protection
- Source: `docs/content-sharing.md` §4, `docs/user-approval.md` §9
- Representative input: View a bundled script; request missing and traversal-like paths; omit `path`; force the audit insert to fail with a SQLite trigger
- Observable expectation: Exact bytes with `Cache-Control: no-store`; one `skill.plaintext_view` audit per view naming the file but never its content; file inventory alone exposes no content; audit failure returns `500` and no plaintext
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real admin handlers, cookie/CSRF extractor, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage3_skill_governance.rs`
- Test node: `test_skill_003_audited_plaintext_inspection`
- Command: `cargo test -p synapse-lab-contract-tests --test stage3_skill_governance`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-SKILL-004 — Admin Skill Governance RBAC, Owner, Share Revocation & Deletion

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9
- Representative input: App Bearer token and anonymous calls; UserAdmin/Auditor/SkillAdmin sessions; missing CSRF; invalid owner; stale `version` (including after a new publish); revoke and expiry states; delete without recent reauth; finalize a reservation made before deletion
- Observable expectation: Only SystemAdmin/SkillAdmin succeed; rejected attempts change nothing; owner change moves app-side management; revoked link is `404`; delete revokes links, hides plaintext, and cannot be resurrected; actions are audited
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real admin handlers, cookie/CSRF extractor, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage3_skill_governance.rs`
- Test node: `test_skill_004_rbac_owner_and_delete_governance`
- Command: `cargo test -p synapse-lab-contract-tests --test stage3_skill_governance`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-SKILL-005 — Skill Listing Pagination & Disposal Link Revocation

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/user-approval.md` §4, §9
- Representative input: 56 skills with shared timestamps and unordered IDs; invalid cursor/status; delete the owner with `assetDisposition: dispose`
- Observable expectation: Keyset pages visit every row exactly once; invalid input is `400`; disposed skills list as deleted
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real admin handlers, cookie/CSRF extractor, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage3_skill_governance.rs`
- Test node: `test_skill_005_listing_pagination_and_user_disposal`
- Command: `cargo test -p synapse-lab-contract-tests --test stage3_skill_governance`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-UI-002 — Console Skill Governance Safety

- State: covered
- Purpose: rule protection, specialized protection, regression protection
- Source: `docs/architecture.md` §4.6, §7
- Representative input: SkillAdmin session; script file containing HTML; block flow with delayed and `409` responses; Enter during IME composition; default `fetch` that rejects a foreign receiver
- Observable expectation: Only skill menus shown; plaintext requested on demand and rendered inert; reason required and no completion copy before confirmation; conflict reloads; composing Enter ignored; global `fetch` is invoked correctly in browsers
- Level: unit
- Execution group: Consumer contract tests
- Boundary: React components in jsdom with a mocked `fetch`
- Test file: `console/src/SkillGovernance.test.tsx`, `console/src/App.test.tsx`
- Test node: `Stage 3 console skill governance`, `calls the default global fetch without rebinding it to the client`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-KEY-001 — Secrets Survive a Restart

- State: covered
- Purpose: critical path, regression protection
- Source: `docs/architecture.md` §7 (server key storage), `docs/adr/0005-persistent-server-keys.md`
- Representative input: Publish a skill, delete a user, restart the server over the same database, blobs, and key file
- Observable expectation: Same `serverId`; the restarted server decrypts the old ciphertext and delivers the archive; admin plaintext view works; deleted login ID is still `409`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server restarted with only persisted files
- Test file: `tests/contract/tests/key_persistence.rs`
- Test node: `test_key_001_restart_preserves_encrypted_data_identity_and_reservations`
- Command: `cargo test -p synapse-lab-contract-tests --test key_persistence`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-KEY-002 — Key Creation Happens Once and Loading Fails Closed

- State: covered
- Purpose: specialized protection, rule protection
- Source: `docs/architecture.md` §7 (server key storage), `docs/adr/0005-persistent-server-keys.md`
- Representative input: Uninitialized database; second `init`; reused key file; missing, group-readable, mismatched, malformed, or blob-directory key file; data from unsaved keys; damaged stored material; damaged check value at `/readyz`
- Observable expectation: Only `init` creates secrets and never overwrites the file; each inconsistency returns a specific error without echoing key material; `/readyz` returns `503`
- Level: unit, integration
- Execution group: Default server tests, Provider contract tests
- Boundary: Real keystore on SQLite and tempdir files
- Test file: `server/crates/api/src/keystore_tests.rs`, `tests/contract/tests/key_persistence.rs`
- Test node: `keystore::tests::*`, `test_key_002_readyz_fails_when_master_key_check_fails`
- Command: `cargo test --workspace`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-KEY-003 — Binary Serves Only With Initialized Keys

- State: covered
- Purpose: regression protection, critical path
- Source: `docs/architecture.md` §7 (server key storage), `docs/adr/0005-persistent-server-keys.md`
- Representative input: Run the built binary before `init`, with a mistyped subcommand, with `init` twice, and after deleting the key file
- Observable expectation: Refuses to serve with an actionable message and creates no key file; secrets are never printed
- Level: E2E
- Execution group: Default server tests
- Boundary: Spawned `synapse-lab-console` process
- Test file: `server/crates/api/tests/cli.rs`
- Test node: `test_key_003_serving_requires_initialized_keys`
- Command: `cargo test -p synapse-lab-api --test cli`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-ART-001 — Artifact Revision Binding, Plaintext Delivery & Idempotency

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/architecture.md` §9 Stage 4, `docs/content-sharing.md` §3
- Representative input: Create `text/markdown` with `Idempotency-Key` (replay, different body, two concurrent identical requests); download the content as another user; stale and concurrent `expectedRevision` updates; `revision` mismatch on `content`
- Observable expectation: Replay returns the same artifact and a concurrent retry creates exactly one; only ciphertext is on disk (one file per artifact); `GET /content` delivers the content and its `revision` and content type in headers; stale update returns `409 revision_conflict` and leaves no blob; exactly one concurrent update wins and the old ciphertext is removed; an older `revision` is refused with `409 revision_mismatch`; `artifact.download` is audited without content
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real artifact handlers, `crypto`, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage4_artifacts.rs`
- Test node: `test_art_001_plaintext_delivery_revision_binding_and_idempotency`
- Command: `cargo test -p synapse-lab-contract-tests --test stage4_artifacts`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-ART-002 — Artifact Authorization, Lifecycle & Input Limits

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/architecture.md` §9 Stage 4, `docs/content-sharing.md` §3
- Representative input: Anonymous calls on every route; non-owner without role; `SKILL_ADMIN` edit; invalid content type, empty content, path-like file name, long title, exactly 10 MiB and 10 MiB + 1; expiry; delete; revoked user
- Observable expectation: Unauthenticated and revoked users get `401`; non-owners get `403` with no change; admin edits are audited with `asAdmin`; invalid input returns unified `400`/`413`; expired and deleted artifacts return `404` on every path and delete removes the ciphertext
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real artifact handlers, `crypto`, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage4_artifacts.rs`
- Test node: `test_art_002_authorization_lifecycle_and_input_limits`
- Command: `cargo test -p synapse-lab-contract-tests --test stage4_artifacts`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-ART-003 — Artifact Listing Pagination

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/architecture.md` §9 Stage 4, `docs/content-sharing.md` §3
- Representative input: 55 artifacts with shared timestamps and unordered IDs; invalid cursor
- Observable expectation: Keyset pages return every artifact exactly once in `(created_at, id)` descending order; invalid cursor is `400`
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real artifact handlers, `crypto`, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage4_artifacts.rs`
- Test node: `test_art_003_listing_pagination`
- Command: `cargo test -p synapse-lab-contract-tests --test stage4_artifacts`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-ART-004 — User Deletion Transfers or Disposes Artifacts

- State: covered
- Purpose: rule protection
- Source: `docs/architecture.md` §9 Stage 4, `docs/content-sharing.md` §3
- Representative input: Delete one user with `dispose` and another with `transfer`
- Observable expectation: Disposed artifacts disappear with their ciphertext; transferred artifacts keep working under the new owner
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real artifact handlers, `crypto`, SQLite, and blob tempdir
- Test file: `tests/contract/tests/stage4_artifacts.rs`
- Test node: `test_art_004_user_deletion_transfers_or_disposes_artifacts`
- Command: `cargo test -p synapse-lab-contract-tests --test stage4_artifacts`
- Evidence: Exit 0 — passed (2026-12-01)

### TEST-UI-001 — Console CSP Compliance & XSS Plaintext Rendering

- State: in progress
- Purpose: specialized protection
- Source: `docs/architecture.md` §4.3, §4.6, `docs/user-approval.md` §11
- Representative input: Production `console/dist/index.html` + CSS bundle; untrusted `<script>alert("xss")</script><img ...>` rendered in `App`; CSRF header check in `AdminApiClient`
- Observable expectation: Built HTML contains zero inline `<script>` tags and zero external CDN/font URLs; untrusted payloads render strictly as inert text; Rust server sends `script-src 'self'` CSP header
- Level: unit, smoke
- Execution group: Console production build & CSP check
- Boundary: Vitest jsdom + Vite production bundle + `console/scripts/check-csp.mjs`; the embedded-binary serving and headers are covered by `TEST-PKG-003`. Loading the embedded console in a real browser is still unchecked (§6)
- Test file: `console/src/App.test.tsx`, `console/scripts/check-csp.mjs`
- Test node: `Console security and Stage 1 UX invariants`
- Command: `npm --prefix console test && npm --prefix console run build && npm --prefix console run check:csp`
- Evidence: Exit 0 — 4 passed (XSS plain-text, CSRF header, mandatory reason/reauth disable, no premature completion copy), CSP verification OK (2026-12-01)

### TEST-PKG-003 — Shipped Binary: Install Sequence, Embedded Console, Backup, Restore

- State: covered
- Purpose: critical path, specialized protection
- Source: `docs/architecture.md` §5 (설치 순서), §9 Stage 5, `docs/adr/0006-single-binary-packaging-and-key-separated-backup.md`
- Representative input: Built binary run as `init` → `bootstrap-admin … -` (password on stdin) → serve; `GET /console`, `/console/`, the referenced script, `/console/users/42`, a missing asset, traversal attempts; admin login; `backup` while serving; `restore` on a second location without then with the key file; restore a second time; serve the restored data
- Observable expectation: Console is served from the binary with `script-src 'self'` (no `unsafe-*`), `no-cache` on the shell and `immutable` on fingerprinted assets; missing files 404 and traversal yields only the app shell; backup holds no key file; restore without the key fails and creates nothing; a second restore refuses to overwrite; restored server signs the administrator in and reports the same lease public key
- Level: E2E, smoke
- Execution group: Shipped-binary E2E
- Boundary: Spawned `synapse-lab-console` processes, raw HTTP over loopback
- Test file: `server/crates/api/tests/e2e.rs`
- Test node: `test_pkg_003_install_serve_backup_restore_with_the_shipped_binary`
- Command: `SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo test -p synapse-lab-api --test e2e`
- Evidence: Exit 0 — 2 passed with `SYNAPSE_LAB_REQUIRE_CONSOLE=1`, console embedded (2026-12-02)

### TEST-PKG-004 — Backup Refuses Uninitialized Data and Bad Invocations

- State: covered
- Purpose: regression protection
- Source: `docs/adr/0006-single-binary-packaging-and-key-separated-backup.md`
- Representative input: `backup` on a database that was never initialized; `backup` and `restore` with missing or extra arguments
- Observable expectation: Non-zero exit; a failed backup leaves no half-written directory; extra arguments never fall through to starting the server
- Level: E2E
- Execution group: Shipped-binary E2E
- Boundary: Spawned `synapse-lab-console` process
- Test file: `server/crates/api/tests/e2e.rs`
- Test node: `test_pkg_004_backup_refuses_uninitialized_database_and_bad_targets`
- Command: `cargo test -p synapse-lab-api --test e2e`
- Evidence: Exit 0 — 2 passed with `SYNAPSE_LAB_REQUIRE_CONSOLE=1`, console embedded (2026-12-02)

### TEST-BAK-001 — Backup/Restore Rehearsal With the Master Key Kept Apart

- State: covered
- Purpose: critical path, rule protection
- Source: `docs/architecture.md` §5 (키 파일 백업), §9 Stage 5; `docs/adr/0005-persistent-server-keys.md`
- Representative input: Live installation with an encrypted skill and an unreferenced ciphertext file; `create_backup`; restore with a missing key file, another installation's key file, and a non-empty blob directory; then restore onto a fresh location with the key file copied in
- Observable expectation: Backup lists only referenced ciphertext and contains neither the master key secret nor the plaintext archive; each failed restore leaves no database or blob and leaves existing files untouched; the restored server has the same `serverId`, is ready, signs the administrator in, accepts the existing session token, and the stored ciphertext decrypts the stored ciphertext to the original archive
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: In-process server over SQLite and blob tempdirs; real `synapse-lab-crypto` on the client side
- Test file: `tests/contract/tests/stage5_backup_restore.rs`
- Test node: `test_bak_001_backup_and_restore_rehearsal`
- Command: `cargo test -p synapse-lab-contract-tests --test stage5_backup_restore`
- Evidence: Exit 0 — 2 passed (2026-12-02)

### TEST-BAK-002 — Damaged or Misplaced Backups Are Rejected

- State: covered
- Purpose: specialized protection, rule protection
- Source: `docs/adr/0006-single-binary-packaging-and-key-separated-backup.md`
- Representative input: Backup into a used directory and into the blob directory; a flipped byte in a backed-up blob; a removed blob; a modified database snapshot; a ciphertext file damaged in the live store
- Observable expectation: Each case fails with a specific error before anything is restored or carried into a backup; a failed backup removes its partial directory
- Level: integration
- Execution group: Provider contract tests
- Boundary: In-process server over SQLite and blob tempdirs
- Test file: `tests/contract/tests/stage5_backup_restore.rs`
- Test node: `test_bak_002_corrupt_backup_is_rejected`
- Command: `cargo test -p synapse-lab-contract-tests --test stage5_backup_restore`
- Evidence: Exit 0 — 2 passed (2026-12-02)

### TEST-LIST-001 — Keyset Pagination Serves Every Row Exactly Once

- State: covered
- Purpose: regression protection
- Source: Defect found during Stage 6 planning: cursors compared the random `id` while results were ordered by `created_at`
- Representative input: 120 rows per list with shared timestamps and IDs unrelated to creation order; follow `nextCursor` to the end; invalid cursor
- Observable expectation: Admin users, audit logs, and the app skill catalog serve each row exactly once; invalid admin cursors are `400 validation_error`
- Level: integration
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/list_pagination.rs`
- Test node: `test_list_001_admin_user_list_serves_every_row_once`, `test_list_001_audit_log_serves_every_row_once`, `test_list_001_app_skill_catalog_serves_every_row_once`
- Command: `cargo test -p synapse-lab-contract-tests --test list_pagination`
- Evidence: Before the fix all 3 failed with rows served twice and others never served; after it exit 0, 3 passed (2026-12-03)

### TEST-APR-001 — Pending Counts: Exact, Role-Limited, Not a Keep-Alive

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9
- Representative input: 60 pending accounts (more than one list page); SystemAdmin, UserAdmin, SkillAdmin, Auditor, anonymous; poll just before the 30-minute idle limit and again after it
- Observable expectation: Exact count for roles that decide signups, only `pendingSkills` for SkillAdmin, an empty object for Auditor, `401` anonymously; polling never slides the idle timeout while an ordinary request still does
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers, cookie extractor, manual clock, SQLite tempdir
- Test file: `tests/contract/tests/stage6_approval_inbox.rs`
- Test node: `test_apr_001_pending_summary_counts_roles_and_idle_timeout`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_approval_inbox`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-002 — User Decision History List

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/user-approval.md` §9, `docs/adr/0007-skill-share-approval-and-scope.md`
- Representative input: Reject, resubmit, approve, revoke, reinstate, and an undecided signup; action, text, and date filters; invalid filters and cursor; each admin role; 121 decisions with shared timestamps
- Observable expectation: Only administrator decisions, newest first; filters apply; invalid input is `400`; SystemAdmin, UserAdmin, and Auditor read, SkillAdmin sees no user rows and is `403` for `targetType=user`; pages visit every row once
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/stage6_approval_inbox.rs`
- Test node: `test_apr_002_decision_history_list_filters_pagination_and_roles`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_approval_inbox`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-003 — Target Timeline Carries Each Submission and Minimal Identity

- State: covered
- Purpose: specialized protection, rule protection
- Source: `docs/user-approval.md` §9, `docs/adr/0016-signup-submissions-in-decision-history.md`
- Representative input: Signup, rejection, resubmission with a different purpose and approval, read by an Auditor; SkillAdmin; unknown target and type; permanent deletion of the target
- Observable expectation: Steps in order; each request step carries its own submission (name, department, email, phone, purpose, time) and the decision after it carries the same one, so the rejection keeps the first purpose and the approval the second; the serialized target has no contact or session fields and the submission only the submitted fields, with email and phone masked (`emailMasked`, `phoneMasked`, ADR-0026); deleted accounts expose no login ID, name, department or submission, including where they were the actor
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, exact serialized key set
- Test file: `tests/contract/tests/stage6_approval_inbox.rs`
- Test node: `test_apr_003_target_timeline_minimal_identity_and_deleted_accounts`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_approval_inbox`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-UI-003 — Console Approval Inbox

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/design-console.md` §3, §8; `docs/architecture.md` §4.6
- Representative input: Each admin role; server count of 73 with an empty list page; collapsed rail; count poll returning `401`; hostile reason text; Enter during Korean composition; load more; a poll that finds a new user or skill request while that queue is open, an unchanged count, and a failed list reload (issue #13); the `스킬 사용 차단` filter and an account flow holding a skill access block and allow (issue #14)
- Observable expectation: Role-limited menu with `처리 이력` last in the `운영` group; badge shows the server count (dot when collapsed); expiry returns to sign-in; auditors get no counts or account links but keep the flow on the history screen with the chosen decision marked; system administrators see the chosen decision and the submission it decided (or a note when it predates recording) instead of the flow, and a deleted account's flow; reasons and submissions render as text; an open user or skill queue reloads when the polled count changes, keeping checked rows that are still pending, does not reload while the count is unchanged, and a failed background reload keeps the list without a failure notice; skill access switches are filtered by `action=SKILL_ACCESS_REVOKED` and shown in the timeline after the approval with their reason and danger/ok colors; the ledger columns are kind (user or skill, icon and words), decision, target (`name(loginId)` like the actor, `삭제된 사용자`, or the skill name) and time, leaving actor, reason and publisher to the detail; the user list's status filter uses the same button before the search and reloads on a choice; the target and decision filters are toolbar buttons (`대상: 전체`, `처리: 전체`) that open a menu of values with the current one checked, move with arrow keys, close on choice, Escape or a click elsewhere, and show the chosen value
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`. A manual headless Chrome pass against a locally built binary (1440 px, 1120 px, dark 1280 px) showed no console errors, 44 px rows, and no page overflow (2026-12-03); it is not automated
- Test file: `console/src/ApprovalInbox.test.tsx`
- Test node: `Approval inbox navigation`, `History filter menus`, `User status filter`, `Decision history screen`, `Open queues follow the polled count (issue #13)`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08); the three issue #13 tests fail on the code before the fix

### TEST-UI-004 — Console Timestamps in Local Time

- State: covered
- Purpose: rule protection
- Source: `docs/design-console.md` §5
- Representative input: Server UTC timestamps in `Asia/Seoul`, including a year boundary; missing and non-timestamp values; history date filters
- Observable expectation: `YYYY-MM-DD HH:mm` in the local zone with seconds and offset on hover; no raw server string on the history screen; the period filter starts on the last 30 days counted from today, applies presets at once and picked days only on Apply (never a reversed range), and sends the UTC boundaries of the local days
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest with a stubbed `TZ`; other screens share the same formatter but have no dedicated assertion
- Test file: `console/src/lib/datetime.test.ts`, `console/src/ApprovalInbox.test.tsx`
- Test node: `console timestamps`, `Decision history screen`, `History period filter`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08)

### TEST-RET-001 — Retention Settings: Defaults, Upgrade, Validation

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/user-approval.md` §9, `docs/adr/0008-retention-and-decision-history-deletion.md`, `docs/adr/0036-separate-retention-periods.md`
- Representative input: Fresh install; settings stored without the retention fields; settings with the old single `retentionDays` (180, and 3650); each of the four periods at 0, 366 and 3650 and missing; a PUT carrying only the old field; a PUT omitting `autoDeleteEnabled`; UserAdmin session
- Observable expectation: Defaults are on, 90 and 90 days for user and skill approval, 30 and 90 days for read and unread notifications; every older saved value survives the upgrade; the old single period feeds both approval periods and a value above 365 is held to 365; each period is validated on its own (1 to 365) and invalid, missing or partial updates change nothing; the four periods save independently and are audited; only SystemAdmin writes
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers on SQLite tempdir
- Test file: `tests/contract/tests/stage6_retention.rs`
- Test node: `test_ret_001_retention_settings_defaults_upgrade_and_validation`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_retention`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-RET-002 — Automatic Cleanup Removes Only Expired Unapproved Signups

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9, `docs/adr/0008-retention-and-decision-history-deletion.md`
- Representative input: Rejected, unprocessed, resubmitted, approved, revoked, and recently rejected accounts; clock one second before and at 90 days; disabled; shortened period
- Observable expectation: Only expired rejected or pending signups disappear with their history, consents and recorded submissions; resubmission restarts the period; nothing while disabled; one system audit entry each without applicant details; the login ID is free again
- Level: integration
- Execution group: Provider contract tests
- Boundary: Retention pass invoked directly with a manual clock
- Test file: `tests/contract/tests/stage6_retention.rs`
- Test node: `test_ret_002_automatic_cleanup_scope_age_and_audit`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_retention`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-RET-003 — Manual History Deletion Guards and Atomicity

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9, `docs/adr/0008-retention-and-decision-history-deletion.md`
- Representative input: Lapsed reauthentication; UserAdmin, Auditor, anonymous; blank reason; stale version; pending target; own account; unknown target and type; forced audit insert failure; rejected and approved targets
- Observable expectation: Each guard refuses with the documented code; an audit failure deletes nothing; a rejected signup is removed with its data; an approved user keeps the account and can still sign in, and its recorded submissions go with its history (ADR-0016)
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers, cookie/CSRF extractor, SQLite trigger
- Test file: `tests/contract/tests/stage6_retention.rs`
- Test node: `test_ret_003_manual_history_deletion_guards_and_effects`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_retention`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-RET-004 — Shipped Binary Runs Cleanup at Start

- State: covered
- Purpose: critical path
- Source: `docs/user-approval.md` §9, `docs/adr/0008-retention-and-decision-history-deletion.md`
- Representative input: Initialized installation holding an expired and a current pending account, then start the server
- Observable expectation: The expired account is gone shortly after start; the current one stays
- Level: E2E
- Execution group: Default server tests
- Boundary: Spawned `synapse-lab-console` process on the real clock; the hourly repetition is not exercised
- Test file: `server/crates/api/tests/e2e.rs`
- Test node: `test_ret_004_shipped_binary_cleans_up_expired_signups_at_start`
- Command: `cargo test -p synapse-lab-api --test e2e`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-UI-005 — Console Retention Settings and History Deletion

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/design-console.md` §7, §8
- Representative input: Switches; typed, composing and unfinished numbers; window switch; empty, zero, oversized (366, 3650) and fractional periods; each of the four periods (user approval, skill approval, read and unread notifications) shortened and lengthened, cancel and confirm; the switch turned off and on again; terms edited across two fields; quick successive changes; delayed and refused responses; deletion as UserAdmin and SystemAdmin; pending and own targets
- Observable expectation: Approval records (switch and two periods) and always-applied notifications (two periods, no switch) are separate areas; turning the switch off disables only the approval periods; there is no save button; a change is applied only once finished and only its field differs; invalid input (outside 1 to 365) is not sent and is restored; widening deletion (switch on, any shorter period) asks for confirmation that names what goes, and a shorter approval period with the switch off asks nothing; terms are sent together; changes are serialized on the returned version and dropped after a refusal, whose notice counts the unsent ones; success is not announced; deletion needs reason and password and states how many history entries go with it; no completion copy before the server confirms
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`. A manual headless Chrome pass against a debug build changed switches, numbers and terms and confirmed a shorter period with no console errors (2026-12-04)
- Test file: `console/src/Retention.test.tsx`
- Test node: `Server policy settings apply without a save button`, `Decision history deletion`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08)

### TEST-UI-024 — Console Session Timeout Setting and Idle Sign-out

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0023](docs/adr/0023-configurable-admin-idle-timeout.md), `docs/design-console.md` §7 (settings)
- Representative input: Each role and a deputy opening the settings; picking `6시간` in `설정 > 로그인 세션`; a refused change; a session left idle to its end; a session another tab kept alive; a session ended elsewhere; a timeout cut to 15 minutes from the menu; pointer, key, wheel and scroll events within one minute; events in a hidden tab and the return to it; signing out by hand
- Observable expectation: Every account sees `로그인 세션` (after `콘솔 표시`), and only a SystemAdmin the server settings; the value uses the language setting's `FilterMenu`, stays on one line, offers exactly `15분`, `30분`, `1시간`, `3시간`, `6시간`, sends only `PUT /admin/api/auth/idle-timeout {idleMinutes}` and shows the confirmed value; a refusal shows `세션 만료 시간을 바꾸지 못했습니다.` and keeps the held value; the console asks at most every five minutes and when the time is up, never extending, and signs out only on `401`, showing `세션 만료 시간이 초과되었습니다.` with no time in it; a session kept alive elsewhere stays, one ended elsewhere is noticed within five minutes; a changed timeout counts anew; use extends at once and at most once more at the end of the minute, never without use; hidden-tab events are not use and the return only checks; signing out by hand shows no notice
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch` whose session follows the fake clock, and fake timers. Other console tests answer the session endpoints through `console/src/testing/session.ts`. A manual pass on the test board showed `6시간` broken over two lines, fixed by keeping `FilterMenu` buttons from wrapping (2026-12-10)
- Test file: `console/src/SessionTimeout.test.tsx`
- Test node: `Session timeout setting`, `Idle sign-out`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 149 passed across the console suite (2026-12-10)

### TEST-APR-004 — Unapproved Skill Versions Are Unreachable

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/content-sharing.md` §3 (criterion 1), ADR-0007
- Representative input: Pending version requested by another user through catalog, detail, content, key, share, new-version, withdraw and delete; the owner's own requests; an administrator on the app API; console plaintext view
- Observable expectation: Others get `404` everywhere; the owner sees the state but gets `403 version_not_approved` and `409 skill_not_approved`; no key is issued; the console view is audited
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_004_unapproved_version_is_unreachable`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-005 — Skill Decisions and Request Lifecycle

- State: covered
- Purpose: critical path, rule protection
- Source: `docs/content-sharing.md` §3 (criteria 2, 3, 5, 6)
- Representative input: Approve with default and unsupported scope; reject with and without reason; withdraw; second pending request; several pending skills; revoked owner; administrator approving their own request
- Observable expectation: Approval shares with every approved user; the owner alone reads the rejection reason; one pending version per skill and no per-user cap; earlier approved versions stay usable; self-approval records publisher and approver
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_005_decisions_and_request_lifecycle`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-006 — Concurrent Decisions and Atomic Records

- State: covered
- Purpose: specialized protection, rule protection
- Source: `docs/content-sharing.md` §3 (criteria 4, 7)
- Representative input: Simultaneous approve and reject; audit and history inserts forced to fail during finalize, approve, reject and withdraw
- Observable expectation: Exactly one decision succeeds; a failed record leaves state, lock values and ciphertext unchanged
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_006_concurrent_decisions_and_atomic_records`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-007 — Skill Queue, Counts, History and Roles

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/user-approval.md` §9, `docs/content-sharing.md` §3 (criteria 8, 9)
- Representative input: 62 pending requests with shared timestamps; block and unblock; SystemAdmin, SkillAdmin, Auditor, UserAdmin, app token; polling at the idle limit
- Observable expectation: Exact count and every request once across pages; history limited to readable target types; auditors cannot decide; polling does not extend the session
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_007_queue_counts_history_and_roles`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-008 — Deleting or Transferring a Skill With a Pending Request

- State: covered
- Purpose: rule protection
- Source: `docs/content-sharing.md` §3
- Representative input: Administrator delete, owner change, and account disposal while a request is pending (the owner's direct delete was removed by ADR-0018)
- Observable expectation: Deletion withdraws the request and records it; after an owner change the previous owner, who published it, still sees the request and its reason while the new owner does not; after a transfer the new owner handles the request and history keeps the original publisher
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_008_deletion_and_transfer_of_pending_requests`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-009 — Versions Without History Keep Working

- State: covered
- Purpose: regression protection
- Source: `docs/content-sharing.md` §3 (criterion 10)
- Representative input: An approved, pinned and shared version reduced to the state an upgraded installation holds
- Observable expectation: Key issue, share resolution and blocking work; no publisher is invented
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_009_versions_without_history_keep_working`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-APR-010 — Bulk Approval of Skill Share Requests

- State: covered
- Purpose: critical path, rule protection
- Source: `docs/content-sharing.md` §3, ADR-0025 (issue #55)
- Representative input: One bulk call holding two approvable requests, a stale lock value, an already rejected request, a request whose publisher was revoked and an unknown version; 51 items; a `USER_ADMIN` session
- Observable expectation: One outcome per item in request order (`version_conflict`, `invalid_status_transition`, `owner_not_active`, `not_found` for the refused ones); only the approvable versions become `ACTIVE` and are delivered, refused ones keep waiting; each approval has its history step and a `skill.version_bulk_approve` audit record; more than 50 items is `400 validation_error`; non-deciders get `403`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_apr_010_bulk_approval_outcomes_per_version`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-MIG-001 — Upgrade Keeps Existing Skills and Pinned Shares

- State: covered
- Purpose: critical path, regression protection
- Source: `docs/content-sharing.md` §3
- Representative input: Database migrated to 0004 holding active and blocked versions and a pinned share link, then opened by the current server (which runs 0005 and, later, 0019)
- Observable expectation: Versions, locks and block reason survive; publisher recovered from the upload record; no history; the share link table is gone after 0019 (ADR-0022); foreign keys and the one-pending constraint hold
- Level: integration
- Execution group: Default server tests
- Boundary: Real sqlx migrator on a SQLite file
- Test file: `server/crates/storage/tests/upgrade_skill_approval.rs`
- Test node: `test_mig_001_upgrade_keeps_existing_skills`
- Command: `cargo test -p synapse-lab-storage`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-RET-005 — Automatic Cleanup of Rejected and Withdrawn Skill Versions

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9, ADR-0008
- Representative input: Rejected, withdrawn, pending, approved and blocked versions before and after the period; deletion disabled; forced audit failure; open upload reservation
- Observable expectation: Only expired rejected or withdrawn versions go, with key, ciphertext and history; an emptied skill frees its name and cannot be revived by the old reservation
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_ret_005_expired_skill_requests_are_deleted`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-RET-006 — Manual Skill History Deletion

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9, ADR-0008
- Representative input: Lapsed reauthentication; SkillAdmin and Auditor; blank reason; stale version; pending request; unknown skill; forced audit failure; approved and never-approved skills
- Observable expectation: Guards refuse with the documented codes; approved skills keep approved versions and links; never-approved skills disappear; audit failure deletes nothing
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_ret_006_manual_skill_history_deletion`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-03)

### TEST-MIG-003 — Upgrade Keeps Sessions and Drops Devices

- State: covered
- Purpose: regression protection
- Source: `docs/adr/0013-remove-offline-lease-and-device.md`, migration `0009_remove_lease_and_device.sql`
- Representative input: A database at migration 0008 holding a device and an app session, opened by the current server
- Observable expectation: The session row survives with its tokens; the `devices` and `lease_keys` tables are gone
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_remove_device.rs`
- Test node: `test_mig_003_upgrade_keeps_sessions_and_drops_devices`
- Command: `cargo test -p synapse-lab-storage --test upgrade_remove_device`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-UI-006 — Console Skill Approval and Skill History

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/design-console.md` §6, §8
- Representative input: Queue with a newer blocked version; hostile release notes and script; delayed and conflicting decisions; inactive publisher; stale request; two ticked requests approved in bulk, all accepted or one refused; skill history as SystemAdmin, SkillAdmin and Auditor
- Observable expectation: Changes compare with the newest active version; content is inert and fetched on demand; no completion copy before confirmation; reason required to reject; the `선택` column and `선택 승인 (N)` header button work as on the signup screen, rows leave only after the server answers, and refused requests are named with the reason and stay ticked (ADR-0025); roles see only permitted filters, links and deletion; skill managers see the chosen decision on the history screen and the flow in the skill detail, auditors keep the flow on the history screen
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`. A manual headless Chrome pass against a debug build opened the queue, history, skill list and settings and approved and rejected one request each with no console errors (2026-12-03)
- Test file: `console/src/SkillReview.test.tsx`
- Test node: `Skill approval screen`, `Skill bulk approval`, `Skill decision history`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-DEL-001 — Appointing and Releasing Deputies

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/user-approval.md` §9 "대리 승인", ADR-0009 (criteria 1, 7)
- Representative input: Unknown kind, non-active and unknown targets, oneself, past and impossible end times, duplicates; deputy and app callers; lapsed reauthentication; forced audit failure
- Observable expectation: Guards refuse with the documented codes; each change is audited; an audit failure changes nothing
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/delegate_approval.rs`
- Test node: `test_del_001_appointment_guards_and_records`
- Command: `cargo test -p synapse-lab-contract-tests --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-04)

### TEST-DEL-002 — Deputies Reach Only Their Operations

- State: covered
- Purpose: specialized protection, regression protection
- Source: `docs/user-approval.md` §9 "대리 승인", ADR-0009 (criterion 2)
- Representative input: Every `/admin/api` operation in `openapi.json` except sign-in routes, called by a user deputy and a skill deputy
- Observable expectation: Exactly the listed operations are admitted and all others answer `403 forbidden`, including operations added later
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/delegate_approval.rs`
- Test node: `test_del_002_deputies_reach_only_their_operations`
- Command: `cargo test -p synapse-lab-contract-tests --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-11; skill deputies also reach `POST /admin/api/skills/bulk-approve`, ADR-0025; user deputies also reach the two contact reveal endpoints, ADR-0026; user deputies reach `GET /admin/api/approvals/user-queue` and skill deputies `GET /admin/api/approvals/skill-queue`, which leave deletion requests out for them, issue #61)

### TEST-DEL-003 — User Deputy Decides Pending Signups Only

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/user-approval.md` §9 "대리 승인", ADR-0009 (criterion 3)
- Representative input: Pending and non-pending users; approve, reject, bulk approve; `approve` and `reinstate` on a revoked account
- Observable expectation: Only pending signups are visible and decidable; history carries the deputy's identity
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/delegate_approval.rs`
- Test node: `test_del_003_user_deputy_decides_pending_signups_only`
- Command: `cargo test -p synapse-lab-contract-tests --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-04)

### TEST-DEL-004 — Skill Deputy Decides Pending Requests Only

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/user-approval.md` §9 "대리 승인", ADR-0009 (criterion 3), ADR-0007
- Representative input: Pending and decided skills; plaintext of pending and approved versions; block; the deputy's own request
- Observable expectation: Only pending requests and their content are visible; views and decisions are recorded; self-approval records both identities
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/delegate_approval.rs`
- Test node: `test_del_004_skill_deputy_decides_pending_requests_only`
- Command: `cargo test -p synapse-lab-contract-tests --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-04)

### TEST-DEL-005 — Expiry and Release Apply at Once

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 "대리 승인", ADR-0009 (criterion 4)
- Representative input: Requests one second before and at the end time; release of one of two kinds; appointment after lapse
- Observable expectation: Permission ends with the next request and sign-in is refused; no scheduled job is involved
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/delegate_approval.rs`
- Test node: `test_del_005_expiry_and_release_apply_at_once`
- Command: `cargo test -p synapse-lab-contract-tests --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-04)

### TEST-DEL-006 — Deputy Accounts Are Protected and Released

- State: covered
- Purpose: specialized protection, regression protection
- Source: `docs/user-approval.md` §9 "대리 승인", ADR-0009 (criteria 5, 6), `docs/user-approval.md` §9 관리자 권한
- Representative input: A user administrator changing a deputy and a system administrator by every user route, including single session revocation; revocation, reinstatement and deletion of the deputy
- Observable expectation: All changes are `privilege_escalation_forbidden`; appointments end with revocation or deletion and do not return
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/delegate_approval.rs`
- Test node: `test_del_006_deputy_accounts_are_protected_and_released`
- Command: `cargo test -p synapse-lab-contract-tests --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-04)

### TEST-UI-007 — Console Deputy Settings and Deputy Menus

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/design-console.md` §8
- Representative input: Search by login ID and Korean name, own and already appointed rows, composing Enter, keyboard choice, no match; appointment with past, future and no end date; delayed, refused and stale responses; deputy and user administrator sessions; lapsed and lost permission; a deputy signing in after a system administrator in the same tab
- Observable expectation: Only a chosen active user can be appointed; the end is the last second of the local day; password required and no completion copy before confirmation; deputies see only their screens; menus follow lapsed permission; nothing of the previous sign-in remains
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`. A manual headless Chrome pass against a debug build appointed and released a deputy, approved a signup as a user deputy and opened the screens of a skill deputy with no console errors (2026-12-04)
- Test file: `console/src/Deputy.test.tsx`
- Test node: `Deputy appointment settings`, `Deputy console`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 75 passed across the console suite (2026-12-04)

### TEST-UI-008 — Console Failure-Only Notices and the Temporary Password Dialog

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/design-console.md` §7 item 9
- Representative input: Known, unknown and unanswered failures in both languages; refused approvals followed by row and screen changes and another failure; approval whose list reload then fails; partly refused bulk approval; password reset answered, refused, with and without a clipboard
- Observable expectation: Nothing is announced on success; a failure shows a title and one to three detail lines at the top of the sheet, stays until its close button is used and is replaced by a newer one; a confirmed change is never reported as failed and no outcome is claimed without an answer; the temporary password is shown only in a dialog, is not stored, and copying is claimed only after it succeeded
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch` and a stubbed clipboard
- Test file: `console/src/Failure.test.tsx`
- Test node: `Failure wording`, `Failure banner`, `Temporary password dialog`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 75 passed across the console suite (2026-12-04)

### TEST-UI-009 — Console Busy Buttons and One-Click User Actions

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/design-console.md` §7 item 3
- Representative input: Reinstate pressed twice before the answer; session termination and password reset with the detail reloaded; another user chosen while a request is on its way; confirmation dialog while submitting; skill approval while pending
- Observable expectation: One request is sent; the four user actions lock together and only the pressed one shows a circle beside its unchanged label with `aria-busy`; the session count follows the server after the change; a late answer does not move the selection back
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch` whose changes are answered by the test
- Test file: `console/src/BusyButtons.test.tsx`
- Test node: `One-click actions on a user`, `Confirmation dialog while submitting`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 75 passed across the console suite (2026-12-04)

### TEST-SIM-001 — Linked-Client Acceptance Scenarios Over Real HTTP

- State: covered
- Purpose: critical path, rule protection
- Source: `docs/client-integration-auth.md` §11 (items 1–8), §5.2, §6.1, §6.2; `docs/user-approval.md` §6, §8
- Representative input: Skill access switched off and on through the admin API while the client keeps its session; signup, rejection, resubmission and approval through the admin API; lost signup and refresh responses; expired access tokens with 8 concurrent requests; temp-password reset; revoke and reinstate; logout and user switch; lockout; signup disabled
- Observable expectation: Unapproved users never hold a token; one signup per `Idempotency-Key`; exactly one refresh call under concurrent expiry; a lost refresh response is resent with the same token and the session survives; a revoked account locks the client through both the protected-API path and `session/status`
- Level: E2E
- Execution group: Linked-client simulator
- Boundary: The shipped `synapse-lab-console` binary on a temp directory, driven over real HTTP by `LinkedClient`. The desktop entry-point restriction (§11 item 9) and TLS are not covered. Token and lockout expiry are simulated by editing the temp database. A mutation check (single-flight, retry and replay removed from the client) made S05 and S06 fail
- Test file: `tools/linked-client-sim/src/scenarios.mjs`
- Test node: `S01`–`S07`, `S10`–`S16`
- Command: `node tools/linked-client-sim/bin/sim.mjs scenarios`
- Evidence: Exit 0 — 13 scenarios passed, 2 known defects (2026-12-08). Rerun 2026-12-11 with email and phone in every signup and resubmission and S12 checking their `422 invalid_body` and `validation_error` and the unified `400 malformed_json`/`415 unsupported_media_type`: all 24 scenarios of the run passed, no known defects. Rerun 2026-12-11 with `S16` (account deletion request: kept working while pending, duplicate `409`, withdrawal, rejection with reason and notification, approval ending the session, ADR-0027): all 25 scenarios passed

### TEST-SIM-002 — Fixed Server Defects Stay Fixed Over Real HTTP

- State: covered
- Purpose: regression protection
- Source: `docs/client-integration-auth.md` §10 items 1, 2 (both resolved 2026-12-10; item 4 no longer applies after ADR-0015, scenario K4 removed)
- Representative input: Three rounds of six concurrent refreshes with one refresh token; eight wrong current passwords through `auth/password` with a live session
- Observable expectation: Every `200` refresh response carries a usable token; the sixth wrong password answers `429 too_many_attempts` and the client stays logged in
- Level: E2E
- Execution group: Linked-client simulator
- Boundary: Same as `TEST-SIM-001`. K1 and K2 were "known defect" scenarios (K1: 11 of 18 `200` responses unusable; K2: no lockout after 8 attempts) and are now ordinary scenarios that fail the run if the defects return. K1 is a race, so one pass does not prove absence; `TEST-AUTH-014` covers it in-process
- Test file: `tools/linked-client-sim/src/scenarios.mjs`
- Test node: `K1`, `K2`
- Command: `node tools/linked-client-sim/bin/sim.mjs scenarios --only K1,K2 --strict-known`
- Evidence: Exit 0 — both passed (K1: 18 of 18 usable); full run 24 passed, 0 failed, three runs in a row (2026-12-10)

### TEST-SIM-003 — Secret Masking and Input Units

- State: covered
- Purpose: rule protection
- Source: `docs/client-integration-auth.md` §2
- Representative input: Request bodies holding passwords and tokens; bodies and nested responses holding `email` and `phone`, including a phone sent as a number
- Observable expectation: Tokens and passwords never reach the trace; email and phone reach it only masked like the console (`j***@corp.example.com`, `***-****-5678`); the original object is unchanged
- Level: unit
- Execution group: Linked-client simulator
- Boundary: Pure functions, no server
- Test file: `tools/linked-client-sim/test/mask.test.mjs`
- Test node: all (`node:test`)
- Command: `npm --prefix tools/linked-client-sim test`
- Evidence: Exit 0 — passed (2026-12-07); contact masking added, 27 passed across the simulator suite (2026-12-11)

### TEST-SIM-004 — Request Detail Text and Signup Password Generator Units

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/client-integration-auth.md` §5.2 (password rules), §2 (error shape)
- Representative input: A signup exchange with headers and a body; a request without a body; a refused connection; a response lost after the server answered; an entry in the earlier format; 300 generated passwords for login IDs that collide with the prefix (`sim-`, `demo`, `lab-x`), a long minimum length and a short maximum length
- Observable expectation: The detail view splits one log entry into a request (line, headers, body) and a response (status, headers, body) without mixing them; every header name and JSON key is English; a lost response is marked as never received by the client; every generated password satisfies the server's length range and never contains the login ID
- Level: unit
- Execution group: Linked-client simulator
- Boundary: Pure functions shared with the browser page, no server. The screen itself was checked in headless Chrome against a temp server: weak password rejected with `400` in manual mode, auto-filled password accepted, the same visible password prefilled on the login tab, and login `200` after approval. Since 2026-12-11 the login tab gets only the login ID after signup; the password field starts empty and opts out of browser autofill, and the generated value stays on the signup tab to type in
- Test file: `tools/linked-client-sim/test/format.test.mjs`, `tools/linked-client-sim/test/password.test.mjs`
- Test node: all (`node:test`)
- Command: `npm --prefix tools/linked-client-sim test`
- Evidence: Exit 0 — 15 passed across the simulator suite (2026-12-07)

### TEST-SIM-005 — Test Board Instance Control Units

- State: covered
- Purpose: specialized protection
- Source: `tools/linked-client-sim/README.md`; `.claude/commands/test-board.md`
- Representative input: No run record and nothing listening; a record whose process already exited; a record whose pid now belongs to an unrelated process; no record but a server answering on the port; command lines of `sim.mjs up`, `sim.mjs scenarios`, an editor and a sleeper
- Observable expectation: `stop` ends only a process whose command line is `sim.mjs up`; a reused pid is never signalled and only the stale record is removed; an unrecorded server on the port is reported with a `lsof` hint and left running; stopping twice is harmless
- Level: unit
- Execution group: Linked-client simulator
- Boundary: Real child processes and a real HTTP listener on loopback, records in a temp directory. The real CLI was also run end to end on spare ports: `up`, `status`, `stop` (admin server stopped with it), and `stop` against a server started before the record existed (left running). The slash command file itself was not run through Claude Code
- Test file: `tools/linked-client-sim/test/instance.test.mjs`
- Test node: all (`node:test`)
- Command: `npm --prefix tools/linked-client-sim test`
- Evidence: Exit 0 — 15 passed across the simulator suite (2026-12-07)

### TEST-SIM-006 — Dummy Data Is Generated per Menu, Shown, Then Sent As Shown

- State: covered
- Purpose: specialized protection
- Source: `tools/linked-client-sim/README.md` (손으로 시험하기 6)
- Representative input: For each menu (사용자 승인 pending and rejected, 스킬 승인, 사용자, 스킬, 기여 버전, 자동 반려, 폐기 요청, 계정 폐기 신청) generate then send on a temp server; generating skill, contribution, auto-reject or deletion-request data without the data each needs (an approved dummy user or skill, a second dummy user, a skill with no pending version or deletion request); generating user data with a stub admin API that must not be called; a generated bundle
- Observable expectation: Generation calls nothing that changes the server and returns the full preview (including file contents and the reject reason); sending creates exactly one item whose name, department, owner and script presence match the preview; user previews list the email (from the login ID) and a `010-` phone number that the server accepts; a contribution is queued as one with its publisher and base version, an auto-reject is `REJECTED` with its finding and absent from the queue, a deletion request is queued with its reason, an account deletion request is in the user deletion queue with its login ID and reason; each menu's description names the menus to fill first, and missing prerequisites are refused with the menu to use first; the fake secret matches a built-in rule; the bundle carries the reserved ids and name with entries in order; the dummy password meets the password rules
- Level: E2E, unit
- Execution group: Linked-client simulator
- Boundary: The shipped `synapse-lab-console` binary on a temp directory over real HTTP (scenario `T01`), and `POST /sim/dummy-generate` and `/sim/dummy-send` on a spare-port `up` for every menu (the three skill-review menus rechecked 2026-12-10). The browser tab itself was not clicked
- Test file: `tools/linked-client-sim/src/scenarios.mjs`, `tools/linked-client-sim/test/dummy.test.mjs`
- Test node: `T01`; all in `dummy.test.mjs`
- Command: `node tools/linked-client-sim/bin/sim.mjs scenarios --only T01`; `npm --prefix tools/linked-client-sim test`
- Evidence: Exit 0 — T01 passed; 26 passed across the simulator suite, including menu descriptions naming the menus to fill first (2026-12-10). Rerun with contact details: T01 and 26 unit tests passed (2026-12-11). Rerun with the 계정 폐기 신청 menu (ADR-0027): T01 and 27 unit tests passed (2026-12-11)

### TEST-SIM-007 — Skill Flows Over Real HTTP

- State: covered
- Purpose: critical path, rule protection
- Source: `docs/skill-registry-design.md` §4, §10, §12.1 (items 1, 2, 4, 5, 6, 8–15, 17, 18), §12.2 (items 2, 5, 9), §12.3
- Representative input: Registration with a lost finalize response; another user browsing before and after approval; file listing and reading, two downloads by one user and one by the owner; a contribution to an `owner_only` then `open` skill; a bundle with a fake Slack token, then a fixed one; installed versions checked after a new version, a block and an administrator deletion; a deletion request refused, re-requested, withdrawn and approved; skill access switched off; the 스킬 tab's owned-skill list read across pages with a contributor's skill in it, and its withdraw with a pending, rejected or missing request
- Observable expectation: Unapproved versions stay hidden from everyone but the publisher; one version per `Idempotency-Key`; the client verifies the archive hash and the manifest ids before keeping a receipt; statistics count installers, not repeats or the owner; contributions are hidden from the owner until approved and then notify both; secrets are rejected by the system without the value in the response or the notice; the status check reports `updateAvailable`, `BLOCKED` and `DELETED`; deletion requests keep the skill usable but block new versions and notify the owner of each decision; the owner's direct delete is `405`; the 스킬 tab offers only skills the logged-in user owns and withdraws only a `PENDING` request; notifications, the badge and marking read work with skill access off
- Level: E2E, unit
- Execution group: Linked-client simulator
- Boundary: The shipped `synapse-lab-console` binary on a temp directory, driven over real HTTP by `LinkedClient` and `SkillClient`; administrator steps through the admin API. Installs are verified in memory and never written to disk (install location is undecided, §14 Q6), so §12.2 items 3, 4 and 6 are covered only up to the receipt (unit test for refusing a bad hash or manifest). Atomicity on failure (§12.1 item 7) is left to the contract tests. Scenario R06 found the newest-version ordering bug fixed under `TEST-SKL-006`
- Test file: `tools/linked-client-sim/src/skill-scenarios.mjs`, `tools/linked-client-sim/test/skill-client.test.mjs`
- Test node: `R01`–`R08`; all in `skill-client.test.mjs`
- Command: `node tools/linked-client-sim/bin/sim.mjs scenarios --only R01,R02,R03,R04,R05,R06,R07,R08`; `npm --prefix tools/linked-client-sim test`
- Evidence: Exit 0 — full run 22 passed, 2 known defects, 0 failed, three runs in a row; 25 unit tests passed (2026-12-10). After the K1/K2 fixes the full run is 24 passed, 0 known defects. With the 스킬 tab's deletion request (#61): R01–R08 and T01 passed, 29 unit tests passed, and the tab's actions checked by hand on a temp server (owner sees 2 skills, contributor 0 with `contributedOnly` 1; non-owner `403 not_skill_owner`, blank reason `400`, request `201`, repeat `409 deletion_request_pending`, withdraw `204`, second withdraw `no_pending_request`) (2026-12-11)

### TEST-SKILL-006 — Skill Access Permission Gates Every Skill Route

- State: covered
- Purpose: rule protection, critical path
- Source: `docs/adr/0011-plaintext-delivery-and-skill-access-permission.md`, `docs/content-sharing.md` §3, `docs/user-approval.md` §9
- Representative input: A published and approved skill; the administrator switches User B's skill access off with no reason, a blank reason, a 501-character reason, then a valid reason; User B calls the skill routes (list, `mine`, detail, unknown id, content, upload reserve/content/finalize, withdraw, deletion request and its withdrawal) and `me`, `session/status`, artifacts, and logs in again; same state, stale `version`, then switching on without a reason
- Observable expectation: The three bad reasons return `400 validation_error` and change nothing; every skill route returns `403 skill_access_denied`, known or unknown; `me`, `session/status` and login report `skillAccess: false`, artifacts and the other user's download keep working; the console list and detail show the state, reason and time and `version` moves by one; `user.skill_access_revoke` is audited with the reason; repeating the state is `409 invalid_status_transition`, an old `version` `409 version_conflict`; switching on restores the download byte for byte, clears the reason and audits `user.skill_access_grant`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real app and admin handlers on SQLite and a blob tempdir. Disabling the check in `SkillAuth` makes this test fail
- Test file: `tests/contract/tests/skill_access.rs`
- Test node: `test_skill_006_permission_gates_every_skill_route_and_is_audited`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_access`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-SKILL-007 — Permission Guards, Persistence and Atomic Audit

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 "스킬 사용 권한" and §12 items 13–14
- Representative input: The administrator changes their own account; a user administrator changes a plain account and an `AUDITOR` account; an auditor changes a user; the flag is set, then the account is revoked, changed while revoked, reinstated and its password reset; a trigger makes the audit insert fail
- Observable expectation: Own account `403 self_action_forbidden`; user administrator may change plain accounts and gets `403 privilege_escalation_forbidden` for an admin role holder, who a system administrator can change; auditor `403 forbidden`; a revoked account gives `409 invalid_status_transition`; the flag and its reason survive revoke, reinstate and password reset; a failing audit write returns `500` and leaves the flag and `version` unchanged
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real admin handlers, role rows inserted in SQLite, console sessions per user
- Test file: `tests/contract/tests/skill_access.rs`, `tests/contract/tests/delegate_approval.rs` (deputies are refused on the new endpoint)
- Test node: `test_skill_007_permission_guards_persistence_and_atomic_audit`, `test_del_002_deputies_reach_only_their_operations`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_access --test delegate_approval`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-SKILL-008 — Download Is Audited Before Plaintext Is Returned

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/adr/0011-plaintext-delivery-and-skill-access-permission.md`, `docs/content-sharing.md` §4
- Representative input: A trigger makes the `skill.download` audit insert fail, then is dropped; User B downloads the approved skill
- Observable expectation: With the failing audit the response is `500` with none of the archive; afterwards the archive is delivered byte for byte and `skill.download` names the downloader, version, skill and byte count while no audit entry holds the content
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real skill handler, SQLite trigger on `audit_logs`
- Test file: `tests/contract/tests/skill_access.rs`
- Test node: `test_skill_008_download_is_audited_before_plaintext_is_returned`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_access`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-MIG-002 — Upgrade Leaves Existing Users With Skill Access

- State: covered
- Purpose: regression protection
- Source: `docs/adr/0011-plaintext-delivery-and-skill-access-permission.md`, migration `0007_skill_access.sql`
- Representative input: A database at migration 0006 holding active, revoked and pending users, opened by the current server
- Observable expectation: No existing account has a block recorded; a block can be written to one row without touching the others
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_skill_access.rs`
- Test node: `test_mig_002_upgrade_leaves_existing_users_with_skill_access`
- Command: `cargo test -p synapse-lab-storage --test upgrade_skill_access`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-SKILL-009 — Skill Access Switches Appear in Decision History

- State: covered
- Purpose: rule protection
- Source: issue #14, `docs/adr/0014-skill-access-in-decision-history.md`, `docs/user-approval.md` §9 "처리 이력"
- Representative input: The administrator blocks a user's skill access with a padded reason and allows it again; the history list filtered by `action=SKILL_ACCESS_REVOKED`; the account's timeline; a system administrator then deletes the account's decision history; a failing audit write during a switch
- Observable expectation: The list holds the block with the trimmed reason and the administrator, and the allow without a reason; the timeline shows block then allow right after the approval even within one second; history deletion leaves no steps while both audit entries stay; a failing audit write adds no history step
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real admin and approval handlers, manual clock, SQLite trigger on `audit_logs`
- Test file: `tests/contract/tests/skill_access.rs`
- Test node: `test_skill_009_skill_access_switches_appear_in_decision_history`, `test_skill_007_permission_guards_persistence_and_atomic_audit`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_access`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-MIG-004 — Upgrade Recovers Skill Access History From the Audit Log

- State: covered
- Purpose: regression protection
- Source: `docs/adr/0014-skill-access-in-decision-history.md`, migration `0010_skill_access_history.sql`
- Representative input: A database at migration 0009 whose audit log holds successful and failed switches, a switch older and one newer than a deletion of that account's decision history, and a switch on an account that no longer exists
- Observable expectation: Only successful switches on existing accounts that are newer than any history deletion become steps, with their action, reason, actor and time
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_skill_access_history.rs`
- Test node: `test_mig_004_upgrade_recovers_skill_access_history_from_audit_log`
- Command: `cargo test -p synapse-lab-storage --test upgrade_skill_access_history`
- Evidence: Exit 0 — passed (2026-12-07)

### TEST-MIG-005 — Upgrade Keeps the Department Name as Text

- State: covered
- Purpose: regression protection, rule protection
- Source: `docs/adr/0015-signup-department-free-text.md`, migration `0011_signup_department_text.sql`
- Representative input: A database at migration 0010 with a department, a rejected user in it carrying `extra_json` and skill access fields, a user without a department, a status history row and a session
- Observable expectation: Each user keeps every other column and gets the old department name as `department` (or none); history and sessions survive the rebuild of `users`; `departments`, `department_id` and `extra_json` are gone; the pool still refuses a row referencing a missing user
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database, run on the migration connection with foreign keys off followed by `PRAGMA foreign_key_check`
- Test file: `server/crates/storage/tests/upgrade_signup_department_text.rs`
- Test node: `test_mig_005_upgrade_keeps_department_name_as_text`
- Command: `cargo test -p synapse-lab-storage --test upgrade_signup_department_text`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-MIG-006 — Upgrade Keeps the Latest Signup Submission

- State: covered
- Purpose: regression protection, rule protection
- Source: `docs/adr/0016-signup-submissions-in-decision-history.md`, migration `0012_signup_applications.sql`
- Representative input: A database at migration 0011 with a rejected-then-resubmitted-and-approved user, a pending user without a department, a deleted user, and an account with no request step
- Observable expectation: Only the latest request step of each account still holding its personal data gets a submission with the current name, department and purpose and the step's time; earlier steps, deleted accounts and accounts without a request step get none
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_signup_applications.rs`
- Test node: `test_mig_006_upgrade_keeps_latest_signup_submission`
- Command: `cargo test -p synapse-lab-storage --test upgrade_signup_applications`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-MIG-007 — Upgrade Copies the Current Terms Text Into Agreements

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0013_consent_terms_text.sql`, `docs/user-approval.md` §10 (`user_consents`)
- Representative input: Databases at migration 0012 with agreements to the current and to an older terms version, once with saved server settings and once without
- Observable expectation: Agreements to the version in force get its text (from the saved settings, or the built-in terms without them); agreements to other versions keep none
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_consent_terms_text.rs`
- Test node: `test_mig_007_upgrade_copies_current_terms_text`
- Command: `cargo test -p synapse-lab-storage --test upgrade_consent_terms_text`
- Evidence: Exit 0 — passed (2026-12-08)

### TEST-MIG-008 — Upgrade Adds an Empty Notification Inbox

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0014_notifications.sql`, `docs/skill-registry-design.md` §8
- Representative input: A database at migration 0013 with one user
- Observable expectation: The user is kept, the inbox is empty, a notification for the user can be stored, one for an unknown user is refused, and deleting the user removes their notifications
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_notifications.rs`
- Test node: `test_mig_008_upgrade_adds_empty_notification_inbox`
- Command: `cargo test -p synapse-lab-storage --test upgrade_notifications`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-NTF-001 — Notification List Is Own, Newest First and Paged

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.10, §7, ADR-0019
- Representative input: Two users with notifications; `unread=true`, `unread=false`, `unread=maybe`; 53 notifications for one user
- Observable expectation: A user sees only their own notifications, newest first, with plain text title and a reference; the unread filter works; pages hold 50 and a cursor continues; a bad `unread` gives `400 validation_error`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; rows written with `notify_tx`
- Test file: `tests/contract/tests/notifications.rs`
- Test node: `test_ntf_001_list_is_own_newest_first_and_paged`
- Command: `cargo test -p synapse-lab-contract-tests --test notifications`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-NTF-002 — Marking Read Is Scoped and Validated

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.10
- Representative input: Reading another user's id and an unknown id; `all: true`; empty, both, neither, and 101 ids
- Observable expectation: Other users' and unknown ids are ignored with `204` and change nothing; `all` marks only the caller's rows; malformed bodies give `400 validation_error`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/notifications.rs`
- Test node: `test_ntf_002_mark_read_is_scoped_and_validated`
- Command: `cargo test -p synapse-lab-contract-tests --test notifications`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-NTF-003 — Status Count and Independence From Skill Access

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.10, ADR-0011, ADR-0019
- Representative input: Unread notifications; a user whose skill access is switched off; a request without a token
- Observable expectation: `session/status` reports `unreadNotifications`; the inbox works with skill access off while `/skills` stays `403`; no token gives `401`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/notifications.rs`
- Test node: `test_ntf_003_status_count_and_access_independence`
- Command: `cargo test -p synapse-lab-contract-tests --test notifications`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-MIG-009 — Upgrade Numbers Approved Versions and Starts Statistics Empty

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0015_skill_registry_catalog.sql`, `docs/skill-registry-design.md` §8
- Representative input: A database at migration 0014 with active, blocked, rejected, pending and withdrawn versions (two with the same creation time), two skills, and approval history entries
- Observable expectation: Approved versions are numbered per skill by creation time then id, the others have no number; the approval time is the latest history entry or the creation time; skills start `owner_only`; no download is counted; numbers are unique per skill; deleting a version removes its download counts
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_skill_catalog.rs`
- Test node: `test_mig_009_upgrade_numbers_approved_versions_and_starts_statistics_empty`
- Command: `cargo test -p synapse-lab-storage --test upgrade_skill_catalog`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SKL-001 — Catalog and Detail Carry Owner, Policy, Numbers and Publisher

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.2, §5.3, §8
- Representative input: Two approved versions and one pending version of a skill, listed by another user and by the owner
- Observable expectation: The list shows owner login ID and name, `owner_only`, the newest approved version and its number, the approval time as `updatedAt` and rank 1; the detail numbers versions 1 and 2 on approval, the pending one has none, and each version names its publisher; other users do not see the pending version
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_001_metadata_and_version_numbers`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SKL-002 — Download Statistics and Rank

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §6, ADR-0020
- Representative input: Repeated downloads by one user, the owner downloading, reading a file, then counted days moved 31 days back
- Observable expectation: Downloads add to `downloadCount` and, once per user, to the installer counts; the owner is not counted; reading files is not a download; each download has an audit record; the rank follows recent installers, then all installers, then age
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_002_statistics_and_rank`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SKL-003 — Sort Orders the Catalog and Cursors Stay With Their Sort

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.2
- Representative input: `sort` recent, name, popular and an unknown value; cursors made for another sort; an unreadable cursor
- Observable expectation: Each sort gives its own order (default newest first); an unknown sort and a cursor from another sort give `422 validation_error`; an unreadable cursor gives `400`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_003_sort_and_cursor_binding`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SKL-004 — File Listing and Reading Without Download

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.5, ADR-0011
- Representative input: Listing and reading an approved version, missing and traversal paths, a pending version, a blocked version, skill access off
- Observable expectation: Files are listed with full bundle paths and read as text; unknown paths are `404`; each read is audit logged as `skill.file_view` and counts no download; a pending version gives its publisher `403 version_not_approved` and others `404`; blocked gives `403 version_blocked`; skill access off gives `403 skill_access_denied`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_004_file_listing_and_reading`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SKL-005 — Installed Skill Status Check

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.9, §4.5
- Representative input: Installed versions with a newer approved version, a never-approved skill, an unknown skill, a blocked version, a deleted skill, 201 items, skill access off
- Observable expectation: Skill and version states and `updateAvailable` are reported; never-approved and unknown skills are both `NOT_FOUND`; more than 200 items give `422`; skill access off gives `403`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_005_installed_status_check`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SKL-006 — The Newest Approved Version Follows the Version Number

- State: covered
- Purpose: regression protection
- Source: `docs/skill-registry-design.md` §8 (`version_number` is assigned at approval); found by simulator scenario R06 (`TEST-SIM-007`)
- Representative input: Two approved versions where the older one has the later creation time, as a same-second tie with random IDs may produce; a pending third version; a deletion request
- Observable expectation: The catalog, the status check, the approval queue and the deletion queue all name the version with the highest number as the newest
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; the creation time is set in the database to force the tie. Without the fix the test fails on the catalog
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_006_newest_version_follows_version_number`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed; fails without the fix (2026-12-10)

### TEST-SKL-007 — Share Links Are Removed

- State: covered
- Purpose: regression protection
- Source: ADR-0022, `docs/skill-registry-design.md` §5.1
- Representative input: Link creation, resolution and revocation on the app API; the link list, summary and revocation on the admin API; the app and admin skill detail
- Observable expectation: Every removed route answers the unified `404 not_found`; neither skill detail carries a `shares` field
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_catalog.rs`
- Test node: `test_skl_007_share_links_are_removed`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_catalog`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-MIG-010 — Upgrade Adds a Base Version Without a Foreign Key

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0016_skill_contribution.sql`, `docs/skill-registry-design.md` §8
- Representative input: A database at migration 0015 with an approved version and an open reservation
- Observable expectation: Existing rows keep their data and have no base version or policy; a version may point at a base that does not exist and deleting the base is not blocked; the reservation policy only takes `owner_only` or `open`
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_skill_contribution.rs`
- Test node: `test_mig_010_upgrade_adds_base_version_without_a_foreign_key`
- Command: `cargo test -p synapse-lab-storage --test upgrade_skill_contribution`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-CTB-001 — Policy Is Owner Only and Audited

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §3, §5.7, ADR-0017
- Representative input: The owner and another user changing the policy, the same value twice, an unknown skill, a new skill reserved as open, a skill nobody approved
- Observable expectation: Only the owner changes the policy and a real change records `skill.policy_change`; the same value records nothing; a new skill can start `open`; a skill nobody approved is `404` for others
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_contribution.rs`
- Test node: `test_ctb_001_policy_is_owner_only_and_audited`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_contribution`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-CTB-002 — Reserving Contributions Follows the Policy

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.4, §5.11, ADR-0017
- Representative input: Another user reserving a version under `owner_only` and `open`, a wrong name, bases from another skill or unknown, a base on a new skill, a waiting version
- Observable expectation: `owner_only` gives `403 not_skill_owner`, `open` allows it; a wrong name is `400`; a base that is not a version of the skill is `422 invalid_base_version`; a valid base is kept and the publisher is the contributor; a waiting version gives owner and contributor a bare `409 skill_review_pending` without publisher or version details
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_contribution.rs`
- Test node: `test_ctb_002_reserving_contributions`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_contribution`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-CTB-003 — Unapproved Contribution Belongs to Its Publisher

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §3 (contribution permissions), ADR-0017
- Representative input: Bob contributes to Alice's skill; Alice and Bob read, list, download, cancel; an administrator rejects it
- Observable expectation: The owner sees no trace: not in the detail, `mine`, files, content or cancel (all `404`); the publisher sees the version, gets `403 version_not_approved` for its content, finds the skill under `mine` with the request state, reads the rejection reason alone and can cancel
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_contribution.rs`
- Test node: `test_ctb_003_publisher_based_visibility`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_contribution`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-CTB-004 — Approval Data and Owner Notice

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §3, §7, §9.2, ADR-0017
- Representative input: The owner's own version and a contribution with an outdated base in the queue; approval with a revoked publisher; approval of the contribution
- Observable expectation: The queue shows publisher, `isContribution`, base and newest versions and `baseOutdated`; approval needs an ACTIVE publisher (`owner_not_active`); the owner gets `skill.contribution_approved` only once the contribution is approved and none for their own versions, while the publisher gets `skill.version_approved`; the console detail shows policy, publisher, number and base
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_contribution.rs`
- Test node: `test_ctb_004_approval_data_and_owner_notice`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_contribution`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-UI-010 — Console Rail Width Is Adjustable Within Bounds

- State: covered
- Purpose: rule protection
- Source: `docs/design-console.md` §2
- Representative input: A 1280 px window; arrow key; drag past the upper and lower bounds; double-click; collapsing the rail; the narrow-desktop auto-collapse
- Observable expectation: The expanded rail starts at the breakpoint width, moves in 16 px steps, stops at 200 px and at a quarter of the window (at most 360 px), is kept in the browser, returns to the breakpoint width on reset, disables the rail transition only while dragging, and has no handle when collapsed; the inspector split keeps its own behavior
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a stubbed `PointerEvent` and window width; the visual drag was not checked in a real browser
- Test file: `console/src/App.test.tsx`, `console/src/components/ResizableSplit.test.tsx`
- Test node: `toggles desktop rail collapse and respects narrow desktop auto-collapse`, `resizes the expanded rail within its bounds, remembers it, and resets to the breakpoint`, `ResizableSplit`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08)

### TEST-UI-011 — Decision Flow in the User and Skill Detail Panels

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9, `docs/adr/0016-signup-submissions-in-decision-history.md`
- Representative input: Opening a user from the history screen; a two-step user flow with a hostile purpose; a skill with two steps; an empty pending list next to a filled history list
- Observable expectation: In the user detail the flow sits right under the signup purpose and above the admin roles, with the action buttons last; the panel shows only the latest step; `전체 보기 (N건)` shows every step oldest first in a box limited to 320 px that scrolls; the request step shows its submission as text, outlined on the panel's own background; `접기` returns to the latest step; an empty-list notice has no line under it while rows with data keep theirs
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/ApprovalInbox.test.tsx`, `console/src/SkillGovernance.test.tsx`, `console/src/SkillReview.test.tsx`
- Test node: `opens the user detail with the latest step, and expands the whole flow in a bounded box`, `Empty lists`, `shows the skill's latest decision in its detail and expands the whole flow`, `shows the publisher, version and flow, and links skill managers to the skill`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08)

### TEST-UI-047 — Console Skill Access Switch

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/design-console.md` §6 and §7, `docs/user-approval.md` §9
- Representative input: A list with an allowed, a blocked and a revoked user; block with a padded reason; allow again; a `409` from the server
- Observable expectation: Only blocked users carry the badge; the detail shows the state and reason; blocking is disabled until a reason is typed, sends the trimmed reason with the lock `version`, closes the dialog and reloads the state; allowing opens a dialog with no reason field and sends no reason; a refusal keeps the dialog open with an alert; an account that is not active offers no switch
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`. A headless Chrome pass against a debug build with the console embedded blocked and allowed a user and showed no console errors beyond the pre-sign-in `401` and the missing `favicon.ico` (1440 px, light)
- Test file: `console/src/SkillAccess.test.tsx`
- Test node: `Skill access permission on a user`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 80 passed across the console suite (2026-12-07)

### TEST-UI-012 — User List Shows the Status Once

- State: covered
- Purpose: rule protection
- Source: `docs/design-console.md` §6 (no repeated status icon when a status column exists)
- Representative input: The user list with an active user and a skill-blocked user
- Observable expectation: The login ID cell carries no status icon; the status column shows the icon with its label; the skill block badge stays next to the ID
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/SkillAccess.test.tsx`
- Test node: `User list status`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08); fails on the code before the change

### TEST-UI-013 — Every Page Is Titled With Its Menu Name

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/design-console.md` §8; the user page was titled `사용자 관리` and settings `운영 정책 설정` while their menus read `사용자` and `설정`
- Representative input: The Korean and English copy of every menu and page
- Observable expectation: No console text carries a `(Enter)` key hint; each page title equals its menu name in both languages; the user and settings pages render `사용자` / `설정` (`Settings`) as their heading
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest over the message tables, plus the rendered headings in the app tests
- Test file: `console/src/lib/i18n.test.ts`, `console/src/App.test.tsx`, `console/src/ApprovalInbox.test.tsx`
- Test node: `console copy`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08)

### TEST-LIST-002 — List Totals and the User Summary

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/user-approval.md` §9 (admin API), `docs/design-console.md` §3; the user screen counted only the loaded page and the user list showed deleted accounts
- Representative input: Active (locked, expired lock, unlocked), revoked (one locked), pending, rejected and deleted accounts; status and search filters; 120 seeded users and audit logs; 62 pending skill versions; 56 skills; 121 decisions
- Observable expectation: Every admin list (users, audit logs, decision history, skill queue, skills) states the same `total` on each page, counting the filters but not the cursor; the default user list leaves deleted accounts out; `GET /admin/api/users/summary` returns total 6 (accounts approved at least once that are not deleted), active 4 (locked included), revoked 2, locked 1 (active and locked now only), ignores filters and needs a session; `GET /admin/api/skills/summary` counts the 56 seeded skills that have an approved version with the same per-skill numbers as the list rows and drops deleted skills
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers on SQLite tempdir
- Test file: `tests/contract/tests/list_pagination.rs`, `stage6_approval_inbox.rs`, `stage6_skill_approval.rs`, `stage3_skill_governance.rs`
- Test node: `test_list_002_user_totals_and_summary`, `test_list_001_*`, `test_apr_002_*`, and the queue and skill list tests
- Command: `cargo test -p synapse-lab-contract-tests`
- Evidence: Exit 0 — 113 passed across the server workspace (2026-12-08)

### TEST-UI-014 — Numbered Pages and the List Footer on Every List

- State: covered
- Purpose: rule protection
- Source: `docs/design-console.md` §3
- Representative input: 51 pending requests over two pages with a checked row; a two-page decision history; an empty pending list; the paging hook walking forward, back, and onto a page emptied by changes
- Observable expectation: The rows scroll in a box of their own and the footer sits outside it, so scroll bars appear above the footer on every list; the footer holds the only refresh control (an icon, also on empty lists), which spins until the reload ends and for at least 0.5 s, stops after a failed reload, and ignores presses while spinning; and page numbers marking the current page, with `‹`/`›` only where there is a page to go to; a page not reached yet is found by walking forward once, after which going back and forth walks no more, and new filters drop the old cursors; the footer shows no total count, only the current page (`1`, then `2`); `다음` loads with the kept cursor and replaces the rows; `이전` returns to the first page without a cursor and clears checks; the buttons disable at the ends; an empty list has no footer; a later page that has emptied steps back; the user summary reads `총 사용자`, `사용 승인`, `승인 철회`, `일시 잠금` from the server and does not follow the list's filter; the skill ribbon shows the server's counts, not the rows on the page
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with fake `fetch` responses that carry `total` (`src/testing/json.ts`); skill queue, skills and audit logs use the same pager but have no paging test of their own
- Test file: `console/src/components/Pager.test.tsx`, `console/src/ApprovalInbox.test.tsx`, `console/src/SkillGovernance.test.tsx`, `console/src/ListFilters.test.tsx`
- Test node: `useCursorPager`, `Pager refresh`, `List pages`, `User summary`, `Skill summary`, `filters by decision, ignores Enter during Korean composition, and pages`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 151 passed across the console suite (2026-12-10)

### TEST-LIST-003 — List Filters Narrow Rows and Totals

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 (admin API), `docs/design-console.md` §3
- Representative input: Users with sign-up times and skill blocks; audit entries with a non-success result and searchable actors and targets; 62 pending skill requests across days
- Observable expectation: `skillAccess`, sign-up `from`/`to` and search narrow the user list; `outcome`, `q` and time bounds narrow audit logs; `kind` splits the skill queue and a day's bounds hold its ten requests; rows and `total` agree under every filter; unknown values and malformed times answer `400 validation_error`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers on SQLite tempdir with seeded rows
- Test file: `tests/contract/tests/list_pagination.rs`, `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_list_003_user_and_audit_filters`, the skill queue pagination test
- Command: `cargo test -p synapse-lab-contract-tests`
- Evidence: Exit 0 — 113 passed across the server workspace (2026-12-08)

### TEST-LIST-004 — The User and Skill Lists Hold Only What Has Been Approved at Least Once

- State: covered
- Purpose: rule protection
- Source: owner's decision 2026-12-15 (issue #81), ADR-0039, `docs/user-approval.md` §9, `docs/skill-registry-design.md` §9
- Representative input: Accounts that are active, revoked, locked, pending, rejected, deleted after approval and deleted before approval; skills approved, waiting for a first approval, approved with a second version waiting, and approved then blocked
- Observable expectation: `GET /admin/api/users?managed=true` lists the approved-at-least-once accounts (the deleted one that was approved among them) and not the pending, rejected or never-approved ones, with `status=PENDING` or `REJECTED` empty; without `managed` the list and the approval queue read as before; `GET /admin/api/skills?managed=true` lists the skills that have had an `ACTIVE` or `BLOCKED` version and leaves out the one waiting for its first approval; the summaries count the same items, skills `approved` counts those with an `ACTIVE` version (2 of 2, then 1 after the only version of one is blocked). The console always asks with `managed=true`, and the user status filter offers `전체`, `사용 승인`, `승인 철회`, `삭제됨`
- Level: integration, contract, unit
- Execution group: Provider contract tests, Consumer contract tests
- Boundary: Real handlers on SQLite tempdir; Vitest jsdom with a fake `fetch`
- Test file: `tests/contract/tests/list_pagination.rs`, `tests/contract/tests/skill_catalog.rs`, `tests/contract/tests/stage3_skill_governance.rs`, `console/src/ApprovalInbox.test.tsx`, `console/src/SkillGovernance.test.tsx`
- Test node: `test_list_002_user_totals_and_summary`, `test_skl_008_managed_skill_list_and_summary`, `test_skill_005_listing_pagination_and_user_disposal`, `uses the history filter button, sits before the search, and reloads on a choice`, `lists only skills that have had an approved version (ADR-0039)`
- Command: `cargo test -p synapse-lab-contract-tests`, `npm --prefix console test`
- Evidence: Exit 0 — 205 passed across the server workspace and 274 passed across the console suite; simulator acceptance scenarios 25 passed, 0 failed (2026-12-15)

### TEST-UI-015 — Every List Has the Same Toolbar

- State: covered
- Purpose: rule protection
- Source: `docs/design-console.md` §3 (toolbar)
- Representative input: Each of the six list screens other than the decision history, opened as SystemAdmin against empty lists
- Observable expectation: Filter buttons come before the search box and `조회`, period filters read `기간` and the request kind `구분` on every screen; defaults are all time for the two queues, `사용 중` for skills and the last 30 days for audit logs; the language and mode settings use the same menu button without the changed-filter emphasis; each choice sends its query parameter (`from`, `kind`, `skillAccess`, `status`, `outcome`); typing alone sends nothing and Enter or `조회` sends `q`
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`; the decision history toolbar keeps its own tests (TEST-UI-003, TEST-UI-004)
- Test file: `console/src/ListFilters.test.tsx`, `console/src/App.test.tsx`
- Test node: `List toolbars`, `defaults to Korean and switches UI language via Settings menu`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 114 passed across the console suite (2026-12-08)

### TEST-UI-016 — Lists Keep One Line Instead of Wrapping or Scrolling Sideways

- State: covered (manual)
- Purpose: rule protection
- Source: `docs/design-console.md` §3 (one line per row)
- Representative input: Every list in headless Chrome at 1280 × 800 with the inspector at its widest (540 px), so the list pane is about 520–550 px; the user list holds a skill-blocked account
- Observable expectation: No header is taller than one line; no list scrolls sideways; cells that do not fit end in `…` (66 in audit logs, 7 in decision history); times, checkboxes and action buttons show whole; a skill block badge shrinks to its whole icon before the login ID does
- Level: manual (layout cannot be measured in jsdom)
- Execution group: Manual verification
- Boundary: Headless Chrome driven over the DevTools protocol against the test board (`sim.mjs up --keep`); the script is not kept in the repository
- Test file: none
- Test node: none
- Command: headless Chrome with `--remote-debugging-port`, a Node script measuring `th` heights and `.ledger-scroll` `scrollWidth`
- Evidence: All seven lists `sideways=false`, no wrapped headers, with the inspector at 330 px and at 540 px (2026-12-08); screenshots checked for user approvals (one pending row), audit logs, skills, users and decision history: short columns (`결과`, `종류`, `처리`) take their content's width, every header is left-aligned, and the skill `버전` column is 120 px

### TEST-UI-017 — User Approvals and Users Show the Department and Agreed Terms

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/design-console.md` §8 (user approvals, users, terms agreement view)
- Representative input: A pending signup with a department and agreed terms; on the user screen an account whose agreed text was kept (with markup in it), one without a kept copy, and one that never signed up
- Observable expectation: The pending list has a `부서` column; both details show the department and the terms version with a `열람` button and no agreement time or row version (`v1`); both title the purpose `사용 목적` in the label font and show it on the next line without a box, and the version in the value font; in both details the purpose comes just before the terms row in the same list with no dividing line, beside its title like the other rows and wrapping left-aligned within the value column; on the user screen a single line separates the list from the decision flow; `열람` opens the text below as plain text on the sheet background (not the dark viewer) and closes on a second press or X; another user starts closed; a missing copy says the text was not kept; no agreement shows `-` without a button
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/App.test.tsx`, `console/src/SkillAccess.test.tsx`
- Test node: `shows the department in the pending list, and the department and agreed terms in its detail`; `Terms agreement on a user` (2 tests)
- Command: `npm --prefix console run test`
- Evidence: Exit 0 — 117 passed (2026-12-08)

### TEST-UI-018 — Settings Replace the Rail Menu and Show One Page at a Time

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/design-console.md` §7 item 8, §8 (settings)
- Representative input: A system administrator and a user administrator opening the settings from the footer gear, choosing pages from the settings menu, switching the language, and going back; the policy, retention and deputy pages opened from the settings menu
- Observable expectation: The rail shows `콘솔로 돌아가기` and the settings menu instead of the admin menu, without the admin footer, logout or collapse button, which come back with the console's rail; the menu lists `콘솔 표시`, `접근 정책`, `데이터 보존`, `대리 승인` for a system administrator and only `콘솔 표시` otherwise; the settings open on `콘솔 표시`, marked current, with the settings menu and page rising into place (`settings-enter`, 300 ms; the motion itself is not measured in jsdom); each page is titled with its menu name and shows only its own fields; the language and mode buttons show only the chosen value (`한국어`, `라이트 모드`), without the filter's `언어:`/`모드:` prefix, and are named `언어 설정: 한국어`/`모드 설정: …` for screen readers; going back returns to the screen the settings were opened from, with the admin menu
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/App.test.tsx`, `console/src/Retention.test.tsx`, `console/src/Deputy.test.tsx`
- Test node: `defaults to Korean and switches UI language via Settings menu`; `returns from the settings to the screen they were opened from, and shows others only the display page`; the `Server policy settings apply without a save button` and `Deputy appointment settings` suites open their page from the settings menu
- Command: `npm --prefix console run test`
- Evidence: Exit 0 — 119 passed (2026-12-09)

### TEST-UI-019 — The Detail Opens Only for a Chosen Row and Closes from Its X

- State: covered
- Purpose: rule protection, regression protection
- Source: `docs/design-console.md` §3 item 5 (split workspace), `docs/architecture.md` §4.6
- Representative input: The shared split with nothing chosen, then a chosen row, then its close button
- Observable expectation: With nothing chosen the list takes the whole width (`minmax(0, 1fr)`) with no detail, resize handle, close button or empty-state text; choosing a row opens the detail beside the list at its width, sliding in (`inspector-enter`, 100 ms, 24 px; the motion itself is not measured in jsdom); the `상세 닫기` X over the detail's top-right corner clears the choice and removes the detail at once; a detail that fails to load closes with the failure notice instead of waiting on `처리 중...`
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`; the X position and the motion were reviewed by eye in the simulator console (2026-12-09)
- Test file: `console/src/components/ResizableSplit.test.tsx`, `console/src/SkillGovernance.test.tsx`
- Test node: `shows the list alone until a row is chosen, and closes the detail from its X`
- Command: `npm --prefix console run test`
- Evidence: Exit 0 — 119 passed (2026-12-09)

### TEST-UI-020 — Approval Screen Shows Contributions and Decides on the Publisher

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §3, §9.2, ADR-0017
- Representative input: A queue item published by someone other than the owner, with a base version older than the newest approved one; the same item with a revoked publisher and a current base
- Observable expectation: The screen shows the publisher and the owner, the `소유자가 아닌 사용자의 버전` mark in the list and the detail, the base version, and a warning naming both versions when the base is outdated; approval is disabled with the inactive-publisher message when the publisher (not the owner) is not active, rejection stays possible, and no warning shows for a current base
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/SkillReview.test.tsx`
- Test node: `shows a contribution: its publisher, the owner, the base and a warning when it is outdated`; `decides on the publisher's status, not the owner's, and warns about nothing for a current base`
- Command: `npm --prefix console run test`
- Evidence: Exit 0 — 121 passed (2026-12-09)

### TEST-MIG-011 — Upgrade Keeps Review History and Seeds the Built-in Rules

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0017_secret_scan.sql`, `docs/skill-registry-design.md` §5.12, §8
- Representative input: A database at migration 0016 with a rejected and an approved version and review history with and without an actor
- Observable expectation: History and versions survive the rebuild; earlier rejections are marked `admin`; `AUTO_REJECTED` without an actor is accepted while unknown actions and sources are refused; seven built-in rules are seeded with action `reject` and the rule set starts at version 1
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_secret_scan.rs`
- Test node: `test_mig_011_upgrade_keeps_history_and_seeds_built_in_rules`
- Command: `cargo test -p synapse-lab-storage --test upgrade_secret_scan`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SCN-001 — Built-in Rules Reject and Look-alikes Pass

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.12, ADR-0021
- Representative input: One made-up value per built-in rule on the third line of a script; assignments, addresses and short or partial strings
- Observable expectation: Each value gives a `REJECTED` version with `secret_detected`, rules version 1, one finding with rule ID and name, `skills/…/check.sh` and line 3, a reason that names rule and place, and no value anywhere in the response; the look-alikes become `PENDING`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; the made-up secrets are built from pieces at run time
- Test file: `tests/contract/tests/secret_scan.rs`
- Test node: `test_scn_001_built_in_rules_reject_and_lookalikes_pass`
- Command: `cargo test -p synapse-lab-contract-tests --test secret_scan`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SCN-002 — A Rejection Stores No Content and No Value

- State: covered
- Purpose: rule protection
- Source: `CLAUDE.md` (secret scan, no plaintext on disk), `docs/skill-registry-design.md` §5.12, ADR-0021
- Representative input: An AWS-style value in a new skill; the database file and its log, the blob directory and every response read afterwards; the approval queue; a new upload; retention after 91 days
- Observable expectation: The version is born `REJECTED` by `system` with findings and no ciphertext, and no blob file is left; history has the request then `AUTO_REJECTED` without actor; the audit record has no actor and holds rule IDs and counts; the publisher is notified with rule and place; the value is in no database byte, backup file or response and a backup still verifies; it is not in the queue or count, does not block a new upload, has no admin file view, and retention removes it
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; the made-up secrets are built from pieces at run time
- Test file: `tests/contract/tests/secret_scan.rs`
- Test node: `test_scn_002_records_without_content_or_value`
- Command: `cargo test -p synapse-lab-contract-tests --test secret_scan`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SCN-003 — Contribution Rejection and the Rule Table

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §3, §5.12, §9.2, ADR-0017, ADR-0021
- Representative input: A contributor's version with a made-up Slack-style value on an open skill; history filter `AUTO_REJECTED`; a rule set to `off`; the rule set version raised
- Observable expectation: The owner sees no trace and gets no notification about the rejected version while the contributor is told; the console shows source `SYSTEM` and the findings; the history entry has no actor and names the publisher and skill; a rule set to `off` is skipped; the rule set version in force is the one reported
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; the made-up secrets are built from pieces at run time
- Test file: `tests/contract/tests/secret_scan.rs`
- Test node: `test_scn_003_contribution_history_and_rule_table`
- Command: `cargo test -p synapse-lab-contract-tests --test secret_scan`
- Evidence: Exit 0 — passed (2026-12-09)

### TEST-SCR-001 — Filter Rules Are Changed Only by the System Administrator, Audited and Bounded

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/skill-registry-design.md` §5.13, §12.1-19·21, ADR-0021
- Representative input: The rule list; a custom rule with defaults; patterns with look-around, a back-reference and one matching empty text; a blank reason; renaming and deleting a built-in rule; an unchanged update; a built-in rule switched off, then the same request again; one request changing a custom rule's pattern and allow-list; a skill administrator; a reauthentication older than five minutes; a 101st rule
- Observable expectation: Seven built-in rules (`REGEX`, case-sensitive, `REJECT`) and rule set version 1; a custom rule defaults to `TEXT`, ignoring case, `WARN`, and raises the version; `422 invalid_pattern`, `400 validation_error`, `422 builtin_rule_readonly`, `409 version_conflict`, `403 forbidden` for the skill administrator (who still lists and tests), `403 reauth_required`, `409 rule_limit_reached`; every change writes one audit entry per kind (`scan_rule.create`, `update`, `action_change`, `allowlist_change`, `delete`) with reason, rule set version and the values before and after, and never `scan_rule.enable`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process, manual clock; the rule limit is reached by inserting rows directly
- Test file: `tests/contract/tests/secret_scan_rules.rs`
- Test node: `test_scr_001_rule_management_and_permissions`
- Command: `cargo test -p synapse-lab-contract-tests --test secret_scan_rules`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-SCR-002 — Block, Warn, Off, Allow-lists and Literal Text at Finalization

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/skill-registry-design.md` §5.12, §5.13, §12.1-19·20, ADR-0021
- Representative input: A `WARN` text rule `password=` and a bundle with `PASSWORD=…`; approval of that version; a bundle matching a `WARN` and a `REJECT` rule; the rule switched to `REJECT`; a built-in rule switched off; `VALUE` and `PATH` allow-list entries; a text rule `a.b(` against `axb(` and `A.B(`
- Observable expectation: The `WARN` match leaves the version `PENDING` with `scanWarnings` (rule, file, line, rule set version) for its publisher and the approver (`scanWarningCount`, admin detail); once approved the publisher no longer sees them while the administrator does; `REJECT` wins and keeps only its own findings; a changed rule applies to later finalizations only and the approved version stays `ACTIVE`; `OFF` and allowed findings pass; text rules are literal and follow the case setting
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; the made-up secrets are built from pieces at run time
- Test file: `tests/contract/tests/secret_scan_rules.rs`
- Test node: `test_scr_002_actions_allow_lists_and_warnings`
- Command: `cargo test -p synapse-lab-contract-tests --test secret_scan_rules`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-SCR-003 — The Rule Test Keeps Nothing and the Scan Has a Time Budget

- State: covered
- Purpose: specialized protection, regression protection
- Source: `docs/skill-registry-design.md` §5.13, §12.1-22, ADR-0021
- Representative input: A sample with a marker string, Korean text and three matches, one allowed by value; a `PATH` allow-list with a path; 300 matches; a 64 KiB + 1 sample; a look-behind pattern; a finalization with the scan budget set to 0, then the same request with the budget restored
- Observable expectation: The response holds UTF-16 positions and the allowed flag but no matched text or sample; at most 200 matches with `truncated`; `413 payload_too_large`; `422 invalid_pattern`; no audit entry mentions the sample; the timed-out finalization is `503 secret_scan_timeout`, creates no version, is audited as `skill.secret_scan_timeout` with result `FAILURE`, and the same upload finalizes to `PENDING` afterwards
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process; the budget is lowered through the test server's state
- Test file: `tests/contract/tests/secret_scan_rules.rs`, `server/crates/api/src/secret_scan.rs` (unit tests of literal text, refused patterns, path globs and UTF-16 positions)
- Test node: `test_scr_003_rule_test_and_scan_time_budget`, `secret_scan::tests`
- Command: `cargo test -p synapse-lab-contract-tests --test secret_scan_rules && cargo test -p synapse-lab-api --lib secret_scan`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-UI-021 — Console Shows Automatic Rejections and the System as Actor

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §9.2, ADR-0021
- Representative input: A rejected version with 52 findings of which one is listed; a decision timeline with an automatic rejection
- Observable expectation: The skill screen shows the rule set version, the count, rule, file and line and `외 51건`; the timeline names `시스템` (`System`) instead of a deleted account for the automatic rejection; the labels are written in Korean and English
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/SkillGovernance.test.tsx`, `console/src/components/DecisionTimeline.test.tsx`
- Test node: `shows what the secret scan found by rule, file and line, and the shown text holds no value`; `names the system as the actor of an automatic rejection, never a deleted account`; `writes the English labels too`
- Command: `npm --prefix console run test`
- Evidence: Exit 0 — 124 passed (2026-12-09)

### TEST-MIG-012 — Upgrade Keeps Review History and Adds Deletion Requests

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0018_skill_deletion_requests.sql`, `docs/skill-registry-design.md` §8, ADR-0018
- Representative input: A database at migration 0017 with an approved version and review history with and without an actor
- Observable expectation: History survives the rebuild with `request_id` empty; the three deletion actions and `request_id` are accepted while unknown actions are refused; a skill takes one pending request at a time and a decided one frees the slot; unknown request states are refused
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_skill_deletion_requests.rs`
- Test node: `test_mig_012_upgrade_keeps_history_and_adds_deletion_requests`
- Command: `cargo test -p synapse-lab-storage --test upgrade_skill_deletion_requests`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-MIG-013 — Upgrade Removes Share Links and Keeps the Rest

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0019_remove_skill_shares.sql`, ADR-0022
- Representative input: A database at migration 0018 with a skill, an approved version, a share link pinning it, its audit entry, and idempotency keys for link creation and for an upload
- Observable expectation: The `skill_shares` table and the replayable link-creation responses are gone; the skill, the version, the audit entry and the other idempotency key stay; the version can then be deleted without a link holding it
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_remove_skill_shares.rs`
- Test node: `test_mig_013_upgrade_removes_share_links_and_keeps_the_rest`
- Command: `cargo test -p synapse-lab-storage --test upgrade_remove_skill_shares`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-MIG-014 — Upgrade Adds the Match Type and Keeps the Rules

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0020_secret_scan_rule_match_type.sql`, `docs/skill-registry-design.md` §5.13, §8
- Representative input: A database at migration 0019 with the seeded rules, one of them changed (`warn`, an allow-list, version 3)
- Observable expectation: No rule is lost; every rule becomes a case-sensitive regular expression and keeps its action, allow-list and version; the new columns refuse other values
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_secret_scan_rule_match_type.rs`
- Test node: `test_mig_014_upgrade_adds_match_type_and_keeps_rules`
- Command: `cargo test -p synapse-lab-storage --test upgrade_secret_scan_rule_match_type`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-MIG-015 — Upgrade Gives Every Account the Default Idle Timeout

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0021_console_idle_minutes.sql`, [ADR-0023](docs/adr/0023-configurable-admin-idle-timeout.md) decision 1
- Representative input: A database at migration 0020 with an active account at version 4 and a pending one
- Observable expectation: Both accounts keep their rows and version and get 30 minutes; the column takes every preset and refuses 0, 45, 720 and -1
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_console_idle_minutes.rs`
- Test node: `test_mig_015_upgrade_gives_accounts_the_default_idle_timeout`
- Command: `cargo test -p synapse-lab-storage --test upgrade_console_idle_minutes`
- Evidence: Exit 0 — passed (2026-12-10)
### TEST-MIG-016 — Upgrade Leaves Existing Accounts Without Contact Details

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0023_signup_contact.sql`, [ADR-0026](docs/adr/0026-signup-email-and-phone.md) decision 5
- Representative input: A database at migration 0022 with a pending account at version 3 and its signup submission copy
- Observable expectation: The account keeps its login ID, name and version, the copy keeps its purpose, and both have an empty `contact_sealed`; both take a sealed value afterwards
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_signup_contact.rs`
- Test node: `test_mig_016_upgrade_leaves_existing_accounts_without_contact`
- Command: `cargo test -p synapse-lab-storage --test upgrade_signup_contact`
- Evidence: Exit 0 — passed (2026-12-11)

### TEST-DLR-001 — The Owner Requests and Withdraws a Deletion

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.8, §5.11, ADR-0018
- Representative input: A non-owner, an empty or 501-character reason, a skill without an approved version, a second request, a new version reserved while pending, a withdrawal by someone else and by the owner twice, the owner's `DELETE /skills/{id}`
- Observable expectation: Only the owner asks (`403 not_skill_owner`, `400`, `404`); a second request is `409 deletion_request_pending`; only the owner sees `deletionRequest`; the skill stays downloadable while pending but a new version is `409 skill_deletion_pending`; withdrawing works once (`409 deletion_request_closed` after) and frees new versions; the owner's direct deletion answers `405`; history and audit hold `DELETE_REQUESTED` and `DELETE_REQUEST_WITHDRAWN`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/skill_deletion.rs`
- Test node: `test_dlr_001_owner_requests_and_withdraws`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_deletion`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-DLR-002 — Approval Deletes the Skill and Tells the Owner

- State: covered
- Purpose: critical path
- Source: `docs/skill-registry-design.md` §4.6, §5.8, §9.3, ADR-0018
- Representative input: A pending request on a skill with a waiting version; approval without recent re-authentication, with a stale lock value, with an unknown request id, then approval, then a second decision
- Observable expectation: The queue and `pendingSkillDeletions` show the request; approval needs `reauth_required` cleared and the lock value; afterwards the skill is gone for everyone, the waiting version is `WITHDRAWN`, the name is free, the timeline ends with `DELETED` by the administrator after `DELETE_REQUESTED`, `skill.delete_approve` is audited once and the owner has one `skill.deletion_approved` notification; a second decision finds no skill (`404`)
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/skill_deletion.rs`
- Test node: `test_dlr_002_approval_deletes_the_skill`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_deletion`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-DLR-003 — Rejection Keeps the Skill

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.8, §9.3, ADR-0018
- Representative input: Rejection without a reason, with one, then again; a new request; an administrator's direct deletion with a request open
- Observable expectation: A reason is required; rejection leaves the skill, the owner reads the status and reason in the detail and in a `skill.deletion_rejected` notification, the decision is in the history list under `DELETE_REQUEST_REJECTED` while the owner's own steps are refused as an `action` filter, a second decision is `409 deletion_request_closed`, the owner may ask again, and a direct deletion settles the open request
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/skill_deletion.rs`
- Test node: `test_dlr_003_rejection_keeps_the_skill`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_deletion`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-DLR-004 — An Administrator May Approve Their Own Request

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §9.3, ADR-0018
- Representative input: The system administrator owns a skill, asks for its deletion and approves it in the console
- Observable expectation: The approval succeeds (`204`) and the owner's account receives the approval notification
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir
- Test file: `tests/contract/tests/skill_deletion.rs`
- Test node: `test_dlr_004_an_administrator_may_approve_their_own_request`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_deletion`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-NTF-004 — Version Decisions Notify the Publisher and the Owner

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §7, ADR-0017, ADR-0019
- Representative input: An owner's own version approved; a contribution rejected and another approved; a contributed version and the owner's own version blocked, then both unblocked
- Observable expectation: The publisher gets `skill.version_approved` and `skill.version_rejected` (with the reason); the owner never hears of the rejected contribution; a block gives `skill.version_blocked` with the reason to the publisher and the owner, once when they are the same person; unblocking writes nothing; every notice refers to the skill and version
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_notifications.rs`
- Test node: `test_ntf_004_version_decisions_notify_publisher_and_owner`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_notifications`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-NTF-005 — Owner Change, Direct Deletion and Account Cleanup Notify Owners

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §7
- Representative input: The console moves a skill to another owner, then deletes it with a reason; an account deletion that transfers skills; an account deletion that disposes of them
- Observable expectation: Both owners get `skill.owner_changed`; the current owner gets `skill.deleted_by_admin` with the reason; a transfer tells only the new owner, once per skill; a disposal writes no notification
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process
- Test file: `tests/contract/tests/skill_notifications.rs`
- Test node: `test_ntf_005_owner_change_deletion_and_account_cleanup`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_notifications`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-NTF-006 — Notification Retention Runs on Its Own Periods

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/skill-registry-design.md` §7, ADR-0019
- Representative input: Notifications read 31 and 29 days ago, unread ones made 91 and 89 days ago, automatic deletion switched off; a second pass; the clock moved two days; then the read period cut to 5 days and the unread period to 30 days, and both approval periods cut to 1
- Observable expectation: By default only notifications read more than 30 days ago or unread for more than 90 days go, whatever the switch says; a pass that deletes leaves one system `notification.auto_delete` entry with the count and the periods applied, an empty pass leaves none; each notification period applies on its own to notifications already stored; the approval periods do not touch notifications
- Level: contract
- Execution group: Provider contract tests
- Boundary: Retention pass on the real database, manual clock
- Test file: `tests/contract/tests/skill_notifications.rs`
- Test node: `test_ntf_006_notification_retention`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_notifications`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-RET-007 — Automatic Cleanup of Closed Deletion Requests

- State: covered
- Purpose: rule protection, specialized protection
- Source: `docs/skill-registry-design.md` §5.8, §8, ADR-0008
- Representative input: A rejected, a withdrawn and a pending deletion request; passes before the period, with deletion off, and after switching it back on
- Observable expectation: Only rejected and withdrawn requests past the period go, with the history linked by `request_id`; the pending request and the skill stay and the skill's lock moves; each deletion leaves a system `approval_history.auto_delete` entry with scope `skill_deletion_request`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Retention pass on the real database, real HTTP server, manual clock
- Test file: `tests/contract/tests/skill_notifications.rs`
- Test node: `test_ret_007_closed_deletion_requests_are_deleted`
- Command: `cargo test -p synapse-lab-contract-tests --test skill_notifications`
- Evidence: Exit 0 — passed (2026-12-10)

### TEST-RET-008 — Approval Records Follow Their Own Periods

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9, `docs/adr/0036-separate-retention-periods.md`
- Representative input: A rejected signup 40 days old and a rejected skill version 40 days old; the user period 1, 30 and 365 days, the skill period 1, 30 and 365 days, notification periods 1 day; the switch turned off and on
- Observable expectation: A signup goes only by the user approval period and a skill version only by the skill approval period, whatever the other approval period and the notification periods say; the switch gates both; the system audit entry records the period that applied
- Level: contract
- Execution group: Provider contract tests
- Boundary: Retention pass on the real database, real HTTP server, manual clock
- Test file: `tests/contract/tests/stage6_retention.rs`, `tests/contract/tests/stage6_skill_approval.rs`
- Test node: `test_ret_008_signups_follow_the_user_approval_period`, `test_ret_008_skill_records_follow_the_skill_approval_period`
- Command: `cargo test -p synapse-lab-contract-tests --test stage6_retention --test stage6_skill_approval`
- Evidence: Exit 0 — passed (2026-12-15)

### TEST-UI-022 — Console Lists and Decides Deletion Requests

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §9.2, §9.3, ADR-0018
- Representative input: A pending request with a hostile reason text; approval with a password, rejection with a reason, a `409` answer, and a deputy session
- Observable expectation: The badge adds versions and deletions; the reason shows as inert text; approval first re-authenticates and sends the lock value and shows no success before the server answers; rejection needs a reason; a stale request reloads with an explanation; a deputy gets no `폐기` filter
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/SkillDeletion.test.tsx`
- Test node: `counts versions and deletion requests in one badge, and shows the request as inert text`; `asks for the password before approving, then reloads only after the server confirms`; `requires a reason to reject`; `reloads and explains when the request was already decided`; `offers no deletion filter to a deputy, who cannot decide deletions`
- Command: `npm --prefix console run test`
- Evidence: Exit 0 — 129 passed (2026-12-10)

### TEST-UI-023 — Console Filter Rules and Scan Warnings in Approval

- State: covered
- Purpose: rule protection
- Source: `docs/skill-registry-design.md` §5.13, §9.2
- Representative input: Settings > Filter rules as system administrator and as skill administrator; switching a built-in rule off and an off rule on; choosing block for a custom rule; pressing `? 필터 동작` with room below and without; editing a rule's exceptions; adding a rule; the regex example; a pattern test in the rule editor; a pending request with three warnings
- Observable expectation: The settings menu gains `필터 규칙` (system administrators; skill administrators see it read-only next to display); each rule shows its description under the name, `차단`·`경고` and an on/off switch, the choice disabled while off and showing what switching on uses; built-in rules offer `예외 편집` only (no clone, no test); pressing `? 필터 동작` (not hovering) opens a card below that explains block, warn and the switch, closes on a second press, Escape or a click elsewhere, is drawn on the page's top layer and opens above only when there is no room below; lowering protection shows a warning in the confirmation, raising it does not; every change asks for a reason and the password and reauthenticates before the change; a new rule is sent as text, ignoring case, warning; the editor's test marks the match in the locally kept sample; skill administrators get `예외 보기` without saving; the approval queue shows `경고 3건` and the detail lists rule, file and line with the rest counted, while approval stays available
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a stubbed fetch and stubbed element positions; the real look was checked by the user on the test board
- Test file: `console/src/FilterRules.test.tsx`, `console/src/SkillReview.test.tsx`, `console/src/App.test.tsx`
- Test node: `Settings > Filter rules`, `shows warnings of warn rules in the queue and the detail, and still offers the decision`, `defaults to Korean and switches UI language via Settings menu`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 138 passed across the console suite (2026-12-10)

### TEST-UI-025 — Every Detail Pins Its Heading and Buttons, Scrolling Only the Body

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #43, `docs/design-console.md` §3 item 5
- Representative input: A detail pane with a heading, a body and buttons; the same pane while loading; the user approval detail and the skill approval detail with a selected request
- Observable expectation: Every detail (user approvals, users, skill approvals, deletion requests, skills, history, audit logs) is one non-scrolling column of a heading (status and name, with room on the right for the `상세 닫기` X), a body and a button area; only the body scrolls (`overflow-auto`, `min-h-0`, `flex-1`) while the heading and buttons keep their height (`shrink-0`); `승인 확정` and `반려 사유 입력` sit in the button area and not in the body, the name sits in the heading, and the facts sit in the body; a pane without buttons or a heading (loading, audit log) draws no empty area for them
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom checks structure and classes, not real scrolling; the scrolling itself is checked by eye on the test board
- Test file: `console/src/components/InspectorPane.test.tsx`, `console/src/App.test.tsx`, `console/src/SkillReview.test.tsx`
- Test node: `InspectorPane`, `shows the department in the pending list, and the department and agreed terms in its detail`, `pins the status and name above the scrolling detail and the decision below it`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 154 passed across the console suite (2026-12-11)

### TEST-UI-026 — Console Password Change Dialog

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #45, [ADR-0024](docs/adr/0024-console-own-password-change.md), `docs/design-console.md` §7 (settings)
- Representative input: Each role and a deputy opening the settings; an Auditor opening `설정 > 계정`, pressing `비밀번호 변경` and filling the dialog with a mismatched and then a matching confirmation and pressing the button; each field's eye button pressed twice, then all three shown and the change confirmed; a deputy pressing Enter; a wrong current password; a common new password
- Observable expectation: Every account sees `계정` first in the settings menu and no `비밀번호 변경` menu item (issue #62, ADR-0030); the dialog has no last-change line and does not ask for it, only three password fields, the current one empty with `autocomplete="off"`, read-only until focused and marked for password managers to skip, the new ones `new-password` and the policy under the new one; each eye button (`현재 비밀번호 보기` and so on, `aria-pressed`) shows only its own field as plain text and hides it again (`… 숨기기`) without sending anything, and a confirmed change hides all three; the button stays off until all three are filled and match, and a mismatch shows `새 비밀번호와 확인이 일치하지 않습니다.`; it sends only `POST /admin/api/auth/password {currentPassword, newPassword}`, then empties the fields, with no success words, no time and the console still signed in, and the current field is read-only again; a wrong current password shows `비밀번호를 바꾸지 못했습니다.` with `현재 비밀번호가 올바르지 않습니다.` (not the sign-in wording), keeps the typed values and stays signed in; a policy refusal says `흔히 쓰이는 비밀번호는 쓸 수 없습니다.` ; a warning note above the first field says the linked client must sign in again and the other console sessions end (issue #74); a wrong current password is written in red under the fields of the dialog with `(2/5)`, not in the notice at the top, and goes away when the password is typed again; a `429 too_many_attempts` is written there too with `(5/5)`, the minutes left and that the sign-in stays, keeping the dialog and what was typed (ADR-0033); any other refusal still goes to the notice at the top
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/PasswordChange.test.tsx`, `console/src/SessionTimeout.test.tsx`, `console/src/App.test.tsx`
- Test node: `Password change dialog`, `is offered to every console account, deputies included`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 159 passed across the console suite (2026-12-11)

### TEST-UI-027 — Settings Close from the Heading's X, and the Rail Has No Fold Button

- State: covered
- Purpose: regression protection
- Source: issue #58, `docs/design-console.md` §2 and §7 item 8
- Representative input: A UserAdmin opening the settings from `사용자`; the settings body scrolled down 40px and back to the top; another settings page opened while scrolled; the X pressed; the console on a narrow (`max-width: 1199px`) and a wide window
- Observable expectation: The settings heading row holds the page title and the `설정 닫기` X with no description under the title; the row never shrinks (`shrink-0`) and only the body below scrolls (`overflow-auto`, `flex-1`) and is centred across the sheet (`mx-auto`); the line under the heading is transparent at the top, shows once the body has scrolled and hides again back at the top, and another page starts without it; the X returns to the screen the settings were opened from, with its menu; the rail has no button to fold or open it on either width, a narrow window still folds it to icons with the pending dot and no width handle
- Level: unit
- Execution group: Console tests
- Boundary: Vitest jsdom checks structure, classes and scroll events, not real layout; the look (centring, transparent X and scrollbar track, scrollbar colour) is checked by eye on the test board
- Test file: `console/src/App.test.tsx`, `console/src/ApprovalInbox.test.tsx`
- Test node: `closes the settings with the X at the heading's right, which stays put while the body scrolls`, `folds the rail to icons on a narrow desktop, with no toggle to open or close it`, `shows the server's exact pending count, and a dot when the rail is collapsed`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 160 passed across the console suite (2026-12-11)

### TEST-UI-028 — Console Shows Signup Contact Details as Plain Text

- State: covered
- Purpose: rule protection
- Source: `docs/design-console.md` §8 (사용자 결재, 사용자), `docs/user-approval.md` §9 (신청 내용), [ADR-0026](docs/adr/0026-signup-email-and-phone.md)
- Representative input: A pending signup with masked values; users with and without them; a reveal answered and a reveal refused with `403`; another user selected after a reveal; a rejected signup's decision history whose submission carries masked values
- Observable expectation: The pending and user details show `이메일` and `전화번호` right after the department and before the purpose, masked or `-`, with `연락처 보기` and the audit note only when there is something to reveal; the button sends `POST .../contact` and the full values appear only after the answer, `가리기` and another selection mask them again; a refusal keeps the masked values and shows `연락처를 불러오지 못했습니다`; the submission in the decision history is revealed through its own endpoint, and its values read in the same color as the other submitted values
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`; not checked in a browser
- Test file: `console/src/App.test.tsx`, `console/src/SkillAccess.test.tsx`, `console/src/ApprovalInbox.test.tsx`
- Test node: `Contact details on a user` (2 tests); the pending detail and decision history tests in the other two files
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 166 passed across the console suite (2026-12-11)

### TEST-UI-029 — Password Fields Start Empty and Are Never Filled by the Browser

- State: covered
- Purpose: specialized protection
- Source: `docs/design-console.md` §8 "비밀번호 칸 자동 입력 방지"
- Representative input: The sign-in screen; the reauthentication field of the confirm dialog
- Observable expectation: Each password field starts empty and read-only with `autocomplete="off"` and password-manager opt-outs, and becomes editable on focus (the current-password field of the password dialog under 설정 > 계정 already did, `TEST-UI-026`)
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom; real browser autofill not exercised
- Test file: `console/src/App.test.tsx`
- Test node: `keeps the sign-in password empty and read-only until focused...`, `keeps the reauth password empty and read-only until focused...`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 166 passed across the console suite (2026-12-11)

### TEST-UI-030 — A Collapsed Flow Shows the Line Continuing Above

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 (흐름의 위치)
- Representative input: A user's flow of two steps in the user detail, collapsed, expanded and collapsed again; a timeline of one step with and without folded steps
- Observable expectation: While collapsed with earlier steps, the shown step carries one stub of the line in the dot's column, a plain `--border-default` segment without a gradient; expanded, or with nothing folded, there is none
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom; the drawing itself was not checked in a browser
- Test file: `console/src/ApprovalInbox.test.tsx`, `console/src/components/DecisionTimeline.test.tsx`
- Test node: the user detail flow test; `draws the stub of the line above only when earlier steps are folded away`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 167 passed across the console suite (2026-12-11)

### TEST-UI-031 — Detail-Panel Flows List Steps Without Submissions

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 (흐름의 위치)
- Representative input: A rejected signup's flow in the user detail, expanded; the same account's flow on the decision history screen for an auditor
- Observable expectation: The user detail flow shows the steps but no submission, purpose or `연락처 보기`; the history screen still shows each request step's submission, outlined on the panel's background with every value in the same color
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/ApprovalInbox.test.tsx`
- Test node: the user detail flow test; `gives auditors read-only history without queues, counts, or account links`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 167 passed across the console suite (2026-12-11)

### TEST-UI-032 — The Flow and the History Screen Name People as Name(Login ID)

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 (흐름의 위치)
- Representative input: Flow steps by an applicant and an administrator with names, by an account without a name, by a deleted account, and an automatic rejection; a selected decision on the history screen; the history list and detail responses
- Observable expectation: The server returns `actorName` beside `actorLoginId` in list items and flow entries (absent once the account is deleted); each flow step reads `제인(jane.doe)`, `System Admin(sysadmin)`, `old.admin`, `삭제된 사용자` or `시스템` with no `처리자` label; the history screen's selected decision keeps its `처리자` label and reads `Console Admin(console.admin)`; the history list's target reads `Alice Kim(alice.kim)` instead of `alice.kim (Alice Kim)`; the login ID is in the ID font
- Level: unit, contract
- Execution group: Consumer contract tests, Provider contract tests
- Boundary: Vitest jsdom; real handlers over HTTP for `actorName`
- Test file: `console/src/components/DecisionTimeline.test.tsx`, `console/src/ApprovalInbox.test.tsx`, `tests/contract/tests/stage6_approval_inbox.rs`
- Test node: `names who decided as name(loginId) without a label`; `shows the chosen decision and the submission it decided...`; `test_apr_002_decision_history_list_filters_pagination_and_roles`, `test_apr_003_target_timeline_minimal_identity_and_deleted_accounts`
- Command: `npm --prefix console test`; `cargo test -p synapse-lab-contract-tests --test stage6_approval_inbox`
- Evidence: Exit 0 — 168 passed across the console suite; contract tests passed (2026-12-11)

### TEST-UI-033 — Server Information Lives in the Settings, Not the Rail

- State: covered
- Purpose: rule protection
- Source: issue #64, `docs/design-console.md` §3, §7 (서버 정보, 설정)
- Representative input: A system administrator, an auditor, a user administrator and a skill administrator open the console and the settings; `GET /admin/api/system/status` answering `0.9.1`, `mk_2026_12`, `sqlite-wal`, or refusing with 503
- Observable expectation: The rail shows no server status card, master key, storage or version and the console does not ask for the status until the page opens; `설정 > 서버 정보` is the last menu for the system administrator and the auditor only, and lists `버전 v0.9.1`, `마스터 키 mk_2026_12`, `저장소 sqlite-wal`; a refused status shows `서버 정보를 불러오지 못했습니다.` and no values
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/ServerInfo.test.tsx`, `console/src/SessionTimeout.test.tsx`, `console/src/App.test.tsx`
- Test node: `is no longer shown at the top of the rail`; `shows the version, master key and storage in the settings for %s`; `is not offered to roles the server does not let read it`; `reports a failure to load and shows no made-up values`; `is offered to every console account, deputies included`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 173 passed across the console suite (2026-12-11)

### TEST-UDR-001 — Account Holders Ask Once, Keep Working, and Only System Administrators See the Queue

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §4 (폐기 신청), §6, §9, ADR-0027
- Representative input: An empty and a 501-character reason, a trimmed reason, a second request, `/me` while pending, the queue searched by login ID, an app token on the queue, a user administrator's summary, queue and rejection
- Observable expectation: Reasons are validated (`400 validation_error`) and trimmed; a second request is `409 deletion_request_pending`; the account keeps working; the queue lists the request with status, roles and owned counts and `pendingUserDeletions` is `1`; an app token gets `401`; a user administrator gets `403` on the queue and decisions and no `pendingUserDeletions`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_001_request_queue_and_count`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UDR-002 — The Holder Withdraws a Pending Request Once and May Ask Again

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §4 (폐기 신청), §6, §9, ADR-0027
- Representative input: Withdrawal twice, an unknown request ID, a decision on the withdrawn request, a new request after it
- Observable expectation: The first withdrawal is `204`, the second `409 deletion_request_closed`, an unknown ID `404`; the holder reads `WITHDRAWN` with `closedAt`; the queue and count are empty; a later decision is `409 deletion_request_closed`; a new request is accepted and the timeline shows `DELETE_REQUESTED`, `DELETE_REQUEST_WITHDRAWN`, `DELETE_REQUESTED`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_002_withdraw`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UDR-003 — Rejection Needs a Reason, Keeps the Account and Tells the Holder

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §4 (폐기 신청), §6, §9, ADR-0027
- Representative input: Rejection without a reason, with a stale lock value, then with a reason; the history list filtered by `DELETE_REQUEST_REJECTED` and by `DELETE_REQUESTED`
- Observable expectation: `400 validation_error`, then `409 version_conflict`, then `204`; the holder reads `REJECTED` with `decisionReason` and keeps using the account; one `user.deletion_rejected` notification carries the reason; the timeline ends `DELETE_REQUESTED`, `DELETE_REQUEST_REJECTED`; the history list holds the rejection for the user while the holder's own step is refused as an `action` filter
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_003_reject`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UDR-004 — Approval Deletes the Account as a Direct Deletion Does

- State: covered
- Purpose: critical path
- Source: `docs/user-approval.md` §4 (폐기 신청), §6, §9, ADR-0027
- Representative input: Approval with lapsed re-authentication, a transfer without a target, a transfer to the requester, a stale lock value, then a transfer to another active user with a reason, then a second approval
- Observable expectation: `403 reauth_required`, `400 validation_error` twice and `409 version_conflict` change nothing; the approval is `204`, the holder's session answers `401 session_revoked`, the queue and count are empty, a second approval is `404`; the history marks the target deleted and ends `DELETE_REQUESTED` (holder's reason) then `DELETED` (administrator's reason); the request is `APPROVED` and `user.delete_approve` is audited once
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_004_approve_deletes_account`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UDR-005 — Nobody Decides Their Own Request, and Deputies Never Decide

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §4, §9 (대리 승인), ADR-0009, ADR-0027
- Representative input: The system administrator asks from the app and tries to approve and reject it; a user deputy reads the summary and queue and rejects another user's request
- Observable expectation: Both own decisions are `403 self_action_forbidden`; the deputy has `pendingUsers` but no `pendingUserDeletions` and gets `403 forbidden` on the queue and the decision
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_005_self_and_deputy_refused`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UDR-006 — Pending Requests Block History Deletion; Retention and Direct Deletion Close Them

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §4, §9 (보존 기간과 이력 삭제), ADR-0008, ADR-0027
- Representative input: History deletion with a pending request; a rejection; a retention pass 91 days later; a new request and a direct deletion of the account
- Observable expectation: History deletion is `409 pending_review_exists`; the retention pass removes the rejected request (`user_deletion_requests_deleted = 1`) and its history steps while the account stays `ACTIVE`; a direct deletion closes the pending request as `APPROVED` and empties the queue
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_006_direct_delete_history_and_retention`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UDR-007 — The Signup Queue Tells First Signups From Resubmissions

- State: covered
- Purpose: rule protection
- Source: `docs/user-approval.md` §9 (사용자 결재), ADR-0027
- Representative input: One first signup and one resubmission after a rejection, listed with `status=PENDING` alone, with `kind=signup`, `kind=resubmit` and an unknown kind
- Observable expectation: Every row carries `resubmitted`; `kind=signup` lists only the first signup with `total` 1, `kind=resubmit` only the resubmission, and an unknown kind is `400 validation_error`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/user_deletion.rs`
- Test node: `test_udr_007_signup_kind_filter`
- Command: `cargo test -p synapse-lab-contract-tests --test user_deletion`
- Evidence: Exit 0 — 7 passed (2026-12-11)

### TEST-UI-034 — Console User Approval Shows Request Kinds and Decides Account Deletions

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #60, `docs/user-approval.md` §9 (사용자 결재), ADR-0027
- Representative input: A system administrator's inbox with a first signup, a resubmission and a deletion request with a hostile reason; owned content; approval with a password, with a transfer target; rejection; a `409` answer; a user administrator's inbox
- Observable expectation: Rows show `가입 신청` or `재신청` and the `구분` filter offers `전체`, `가입 신청`, `재신청`, `폐기` and sends `kind`; the badge adds deletions; the reason shows as inert text with owned counts and an admin-role note and no bulk approval; approval re-authenticates first, sends `dispose` when nothing is owned, blocks confirmation until a transfer target is picked and sends `transferToUserId`, and claims nothing before the server answers; rejection needs a reason; a stale request reloads with an explanation; a user administrator gets no `폐기` choice
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/UserDeletion.test.tsx`
- Test node: `tells signups from resubmissions and filters by kind`; `shows the request as inert text with what the account owns`; `asks for the password before approving, then reloads only after the server confirms`; `transfers owned content only once a recipient is chosen`; `requires a reason to reject`; `reloads and explains when the request was already decided`; `offers no deletion filter to a user administrator, who cannot decide deletions`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 180 passed across the console suite (2026-12-11)

### TEST-QUE-001 — The Skill Queue Merges Share and Deletion Requests

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #61, `docs/skill-registry-design.md` §5.8, `docs/user-approval.md` §9 관리 API (`/approvals/skill-queue`), ADR-0009, ADR-0018
- Representative input: An approved skill whose owner asks for deletion and another user's pending version; the system administrator's list, a search by skill name and by owner, a `from` bound, a bad cursor; a skill deputy's list; an app token
- Observable expectation: Rows come newest first, each carrying exactly the payload its `kind` names with its request time; search and period narrow both kinds and the total; a bad cursor is `400 validation_error`; the deputy gets share requests only with `total` 1; an app token is `401`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/approval_queue.rs`
- Test node: `test_que_001_skill_queue_merges_share_and_deletion_requests`
- Command: `cargo test -p synapse-lab-contract-tests --test approval_queue`
- Evidence: Exit 0 — 3 passed; full workspace `cargo test --workspace --no-fail-fast` passed (2026-12-11)

### TEST-QUE-002 — The User Queue Merges Sign-ups and Account Deletion Requests

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #61, `docs/user-approval.md` §9 관리 API (`/approvals/user-queue`), ADR-0009, ADR-0027
- Representative input: A new sign-up and an account deletion request; the system administrator's list and a search; a user deputy's list; the user deputy asking for the skill queue
- Observable expectation: Rows come newest first with the payload their `kind` names (a sign-up's time is its sign-up time); search narrows the total; the user deputy gets sign-ups only and is refused the skill queue with `403 forbidden`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/approval_queue.rs`
- Test node: `test_que_002_user_queue_merges_signups_and_account_deletion_requests`
- Command: `cargo test -p synapse-lab-contract-tests --test approval_queue`
- Evidence: Exit 0 — 3 passed (2026-12-11)

### TEST-QUE-003 — Paging a Merged Queue Serves Every Row Once, Newest First

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #61; keyset cursors over `(created_at, id)` (`server/crates/api/src/pagination.rs`)
- Representative input: 60 pending sign-ups and 60 account deletion requests seeded with shared timestamps and IDs whose order differs from insertion order; unit cases for a merge within one page and a full page split across two queues
- Observable expectation: Following `nextCursor` serves all 120 rows exactly once in non-increasing time order with `total` 120 on every page; the merged page keeps 50 rows and its cursor continues after the last row kept
- Level: integration, contract, unit
- Execution group: Provider contract tests, Default server tests
- Boundary: Real handlers over HTTP with rows inserted into SQLite; pure function for the unit cases
- Test file: `tests/contract/tests/approval_queue.rs`, `server/crates/api/src/pagination.rs`
- Test node: `test_que_003_merged_paging_serves_every_row_once`; `merge_tests::merges_newest_first_and_sums_totals`, `merge_tests::a_full_page_continues_after_its_last_row`
- Command: `cargo test -p synapse-lab-contract-tests --test approval_queue`; `cargo test -p synapse-lab-api --lib merge_tests`
- Evidence: Exit 0 — 3 contract and 2 unit tests passed (2026-12-11)

### TEST-UI-035 — The "All" View of Both Approval Screens Lists and Bulk-Approves Deletion Requests

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #61, ADR-0028, `docs/design-console.md` (사용자 결재, 스킬 결재)
- Representative input: A system administrator's user approval screen and a skill administrator's skill approval screen on `구분: 전체`, each with deletion requests whose reason is hostile markup; single approval held until the fake server answers; two ticked skill deletions, one refused with `version_conflict`; a ticked account deletion that owns content, ticked with a signup; a wrong password
- Observable expectation: The default `구분` is `전체`, read from the merged queue; the deletion row shows a `폐기` chip, comes in time order and has a checkbox; selecting it opens the deletion detail with the reason as inert text, and a single approval re-authenticates and claims nothing before the server answers. `선택 승인 (N)` with a deletion opens a dialog that says it cannot be undone, lists accounts with owned content and their counts, and sends nothing before the password; then it re-authenticates, sends the signups or share requests and the deletions to their bulk endpoints with each row's lock value, and names a refused request in one notice. A wrong password keeps the dialog open and approves nothing. The pager's refresh clears every tick and the open detail and reloads the list. The `폐기` view has the same checkbox column, button and dialog
- Level: component
- Execution group: Console tests
- Boundary: Vitest jsdom with a fake `fetch`; older fakes answer the merged user queue from their sign-up list (`signupsAsUserQueue`)
- Test file: `console/src/UserDeletion.test.tsx`, `console/src/SkillDeletion.test.tsx`
- Test node: `refresh clears every tick and the open detail, then reloads the list` (both files); `approves ticked requests in bulk from the 폐기 view after the password (ADR-0028)` (both files); `refresh in the 폐기 view clears the ticks and the open detail`; `lists deletion requests among signups under 전체 and decides them there (issue #61)`; `approves a ticked deletion with signups after the password, naming what is disposed of (ADR-0028)`; `keeps a wrong password in the dialog and approves nothing`; `lists deletion requests among share requests under 전체 and decides them there (issue #61)`; `approves ticked deletion requests in bulk only after the password, naming refused ones (ADR-0028)`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 190 passed across the console suite; `check:csp` OK (2026-12-11)

### TEST-QUE-004 — Skill Deletion Requests Are Approved in Bulk After One Re-authentication

- State: covered
- Purpose: rule protection, specialized protection
- Source: ADR-0028, ADR-0018, ADR-0009
- Representative input: Three skills with pending deletion requests; a bulk request with two current items, one with a stale lock value and one unknown request, sent without a recent re-authentication, by a skill deputy, with 51 items, then after re-authentication
- Observable expectation: Without re-authentication `403 reauth_required` and nothing changes; the deputy gets `403 forbidden`; 51 items is `400 validation_error`; then one outcome per item in order: the two current items are approved (skills deleted, two `skill.delete_bulk_approve` audit rows, two `skill.deletion_approved` notifications), the stale one is refused with its code and stays in the queue, the unknown one is `not_found`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock (moved past the 5-minute re-authentication window)
- Test file: `tests/contract/tests/approval_queue.rs`
- Test node: `test_que_004_skill_deletions_are_approved_in_bulk`
- Command: `cargo test -p synapse-lab-contract-tests --test approval_queue`
- Evidence: Exit 0 — 5 passed; full workspace 186 passed (2026-12-11)

### TEST-QUE-005 — Account Deletion Requests Are Approved in Bulk, Disposing of Owned Content

- State: covered
- Purpose: rule protection, specialized protection
- Source: ADR-0028, ADR-0027, ADR-0009
- Representative input: Account deletion requests from an account owning a skill, another account and the system administrator's own account; sent without a recent re-authentication, by a user deputy, then after re-authentication
- Observable expectation: Without re-authentication `403 reauth_required`; the deputy gets `403 forbidden`; then both other accounts are `DELETED`, the owned skill is deleted, two `user.delete_bulk_approve` audit rows record `assetDisposition: dispose`, and the administrator's own request is refused with `self_action_forbidden` and stays in the queue
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP, SQLite + blob tempdir, manual clock
- Test file: `tests/contract/tests/approval_queue.rs`
- Test node: `test_que_005_account_deletions_are_approved_in_bulk`
- Command: `cargo test -p synapse-lab-contract-tests --test approval_queue`
- Evidence: Exit 0 — 5 passed (2026-12-11)

### TEST-TERMS-001 — An Installation Starts With Its Terms in Force and the Settings Hold None

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decision 9, [ADR-0048](docs/adr/0048-default-terms.md), `docs/user-approval.md` §6, §9
- Representative input: Fresh install; signup settings; server settings
- Observable expectation: One terms version, `seq` 1, in force; `signup-settings` carries its name and text; `GET /admin/api/settings` has no `terms*` key
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_001_installation_starts_with_terms_in_force`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-TERMS-002 — Publication Order Follows Publishing, Status Moves One Way

- State: covered
- Purpose: rule protection, critical path
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decisions 2–4
- Representative input: Three unpublished terms named v3, v4, v5; v5 then v3 published; publishing and editing retired and published terms
- Observable expectation: `seq` is 2 for v5 and 3 for v3, not the names' order; unpublished terms have none; the first terms and v5 are retired; exactly one is in force and `signup-settings` follows it; the list is in force, unpublished newest first, retired by `seq`; publishing a retired or published version is `409 terms_not_publishable`; editing them is `409 terms_not_editable` and changes nothing
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_002_publication_order_and_one_way_status`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-TERMS-003 — Unpublished Terms Are Edited and Validated; Concurrent Changes Are Refused

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decisions 1, 4, 6
- Representative input: Edit of an unpublished version; a second view on the old `revision`; names differing only in case; blank, 41-character and multi-line names; blank, 10,001-character and control-character texts; unknown id
- Observable expectation: Edit trims, keeps the author and grows `revision`; a stale `revision` refuses the edit, the publish and the delete with `409 terms_changed` and changes nothing; names are unique ignoring case on add and rename (`terms_version_exists`), a version may keep its own name; invalid input is `400 validation_error`; the limits (40, 10,000) are accepted; an unknown id is `404`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_003_edit_validation_and_concurrent_changes`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-TERMS-004 — The Terms in Force Cannot Be Deleted; Agreements Keep Their Text; Numbers Are Not Given Twice

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decisions 3, 5
- Representative input: An agreement to the first terms; the terms in force; delete requests without a reason and with 501 characters; retired and unpublished deletions; a name written again
- Observable expectation: `409 terms_published` for the version in force; a missing reason is `400 validation_error` and deletes nothing; retired and unpublished terms are deleted with `204`; the agreement keeps its version and text; a second delete is `404`; the next publication gets the next number; a deleted name can be written again as new unpublished terms and gets its own number
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_004_deletion_rules_and_stable_numbers`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-TERMS-005 — Signups Follow the Terms in Force

- State: covered
- Purpose: critical path, regression protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decision 7, `docs/client-integration-auth.md` §5.1
- Representative input: A signup before and after another version is written and published; a signup naming the previous version; the stored agreements
- Observable expectation: Writing terms changes nothing for signups; after publishing, `signup-settings` shows the new name and text; the previous version is `400 terms_version_mismatch` and the new one is accepted; each agreement keeps the text it agreed to; nobody is asked to agree again
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_005_signup_follows_the_terms_in_force`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-TERMS-006 — Only the System Administrator Manages Terms; Every Change Is Audited Atomically

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decision 10, `docs/user-approval.md` §9
- Representative input: A user administrator, a skill administrator and an auditor on every terms endpoint; no session; one create, edit, publish and delete each; a trigger that refuses `terms.%` audit rows
- Observable expectation: All other roles get `403 forbidden` and no session `401`, nothing changes; each change writes one audit row naming versions (old and new name, `textChanged`, `seq`, the reason) and never the text; with the audit insert refused the change fails with `500` and the list is unchanged
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_006_permissions_and_atomic_audit`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-TERMS-007 — A Failed Publish Leaves the Terms in Force

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md) decisions 2, 3
- Representative input: Publishing with a trigger that refuses the `terms.publish` audit row, then without it
- Observable expectation: The publish fails with `500`; the old terms stay in force, the new ones keep no `seq`, `signup-settings` is unchanged; once the trigger is gone the same publish succeeds
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir
- Test file: `tests/contract/tests/terms_versions.rs`
- Test node: `test_terms_007_failed_publish_leaves_the_terms_in_force`
- Command: `cargo test -p synapse-lab-contract-tests --test terms_versions`
- Evidence: Exit 0 — 7 passed; full workspace passed (2026-12-14)

### TEST-MIG-017 — Upgrade Turns the Settings Terms Into Version 1

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0025_terms_versions.sql`, [ADR-0029](docs/adr/0029-terms-versions.md) decision 9
- Representative input: A database at migration 0024 with and without saved server settings
- Observable expectation: The saved terms name and text, become the only row: `seq` 1, `revision` 1, in force, published at the settings' last change; without saved settings the only row is the default terms that replace the built-in ones (TEST-MIG-020)
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_terms_versions.rs`
- Test node: `test_mig_017_upgrade_turns_the_settings_terms_into_version_one`
- Command: `cargo test -p synapse-lab-storage --test upgrade_terms_versions`
- Evidence: Exit 0 — passed (2026-12-14)

### TEST-UI-036 — Console Terms Management

- State: covered
- Purpose: rule protection, specialized protection
- Source: [ADR-0029](docs/adr/0029-terms-versions.md), `docs/design-console.md` "약관 관리"
- Representative input: Settings of a system administrator and of the other roles; rows of every status; add, edit, save-and-publish and delete; a taken name; a refused publish
- Observable expectation: The menu entry is the system administrator's only; sections are in force, unpublished (no numbers) and publish history (`배포 이력`, numbers descending, no side note) and rows carry no status label; each row has the version, its number badge and the author on the first line and the written and in-force times on the second, with no badge on unpublished terms, and the author reads `name(loginId)` or `서버` for terms the server made; the chevron sits at the right end after the delete icon and the whole header is one hover and click area (the delete icon only deletes), the row tints on hover only and an open row marks its chevron with the active colour, and unpublished terms carry no note beside their edit and publish buttons; rows open to plain text under a `약관 내용` subtitle, on the row's own background without a dashed border, ruled above and below only (no side borders, corners or fill) and aligned with the subtitle, and offer edit and publish only when unpublished; the terms in force have a disabled delete; adding suggests a `yyyy-mm-dd-vN` name dated today and numbered within that day, stays open until the server answers and shows a taken name inside the dialog; edit and publish send the revision they saw, and the publish confirmation names the number, the terms it retires and the others left unpublished; delete needs a reason and sends the revision; a refused publish closes the dialog, reloads and shows the failure notice
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom with a stateful fake of the terms API
- Test file: `console/src/Terms.test.tsx`
- Test node: `Console terms management`
- Command: `cd console && npx vitest run src/Terms.test.tsx`
- Evidence: Exit 0 — 13 passed; full console 202 passed (2026-12-14)

### TEST-UI-037 — Console Account Page: Profile, Permissions, Activity and Avatar

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #62, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md), `docs/design-console.md` §7 (settings, `계정`)
- Representative input: A system administrator who is also an auditor and a deputy opening `설정 > 계정`; an account with no email or phone; 23 activity entries paged with `더보기`; a refused action, a sign-in on the account itself and an unknown action whose target label is `<b>bold</b>`; a failing second page; choosing `얼굴 3` and saving; a refused avatar and cancelling; the English console; the `Avatar` component for `console.admin`, `정훈`, listed and unlisted IDs
- Observable expectation: Two columns (`grid-cols-2`) with no rule between them, the sheet wider than the one-column pages and the profile with name, full email and phone, `비밀번호 변경` and `아바타 변경` buttons and no text input; permission chips list roles then deputy appointments; no groups reads `속한 그룹이 없습니다.`; missing email and phone read `등록되지 않음`; activity loads 10, then 10 more per press with `?cursor=` and a rule under every entry and the button gone on the last page; a refused entry shows `실패`, the account's own name is not repeated as a target, an unknown action reads `기타 작업` and its label stays text; a failing page keeps what is shown and names the failure; headings and the `더보기` button are in the console's language only, with no English `Profile` or `Activity Stream` beside the Korean headings (`Show more` in English); the profile lists name, email, phone and department; the pencil is the last element of the profile title row and opens a dialog (`프로필 편집`) with name, email, phone, department and, last, a read-only current password field, with `저장` disabled until something changed, the password is typed and no name, email or phone is blank (a blank department clears it), sending only the changed fields and the password, dismissing the dialog once confirmed, showing the server's answer and loading the activity first page again, while a wrong password shows `계정 정보를 바꾸지 못했습니다.` with `현재 비밀번호가 올바르지 않습니다.`, keeps the dialog and what was typed, and `취소`, the X and Escape close it and a new dialog starts from the stored values, and an account with no email, phone or department can add them; no activity entry has a dot or icon before it; entries are grouped under day headings (`오늘` and `어제` with the full date, other days by their date and weekday, English `Today`/`Yesterday`) with a `--border-default` rule under each heading and `--border-faint` rules between entries, the last entry of a day without one, the time of day (`HH:mm`, seconds and offset on hover) sits right after the title and not in a column of its own, and entries appended by `더보기` join the day they continue; each day heading is a button (`aria-expanded`) with an arrow at its right end, every day starts open, folding hides only that day's entries (no count is shown), a folded day stays folded after `더보기` while a new day arrives open, and a day's entries are indented 16px under its heading; each entry's details are shown from the start in a box under the title (`바뀐 항목`, `변경` as `기본 → 얼굴 4` or `30분 → 1시간`, `종료된 세션`, `사유`), worded in the console's language, with no button or `aria-expanded` to fold them, an entry without details has no box, a reason stays text and an unknown field or key is left out; the title is `12.5px`, medium weight and `--text-soft`, the labels, target and time `--text-muted` at `11.5px`; a `로그아웃` button is the last thing in the profile column, under a rule after the groups, for every console account including deputies: it asks the server to end the session without a confirmation and the console returns to its sign-in screen, and when the server refuses it shows `로그아웃하지 못했습니다.`, stays signed in and the button is usable again; the avatar itself is the edit button (`아바타 변경` label, no separate button or help line) with a pencil overlay shown only on hover or focus; the avatar dialog offers four category tabs (`인물`, `동물`, `조형`, `레트로`), starts on the tab of the current avatar, shows 24 radios per tab (the default `initial` first plus 23 presets of that category), saves disabled until a change, sends `PUT` only on save and changes the page only after the server answered, keeps the dialog and the old avatar on refusal; English labels; the initial is drawn at 22 units or more of 40, at weight 500, in `--avatar-initial-fg` on one of `--avatar-initial-1` to `-30` chosen from the login ID by hash (the same ID always the same colour, 300 IDs reach at least 27 of the 30; a face keeps its own `--avatar-bg-*`); every one of the 92 presets across the 4 categories draws using only `--avatar-*` tokens and an unlisted ID (`face-24`, `critter-24`, `geo-00`, `pixel-99`) draws the initial; activity detail rows format preset changes in Korean and English
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/Account.test.tsx`, `console/src/ActivityGroups.test.tsx`
- Test node: `Account page, Avatar, groupActivityByDay, Activity list by day`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 278 passed across the console suite (2026-12-16, issue #87)

### TEST-UI-038 — Console Sidebar Footer: Avatar Card, Logout Icon, Settings and Information Icons

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #62 (sidebar footer), issue #75 (information icon), `docs/design-console.md` §3 (rail)
- Representative input: An administrator with a face avatar, one with none, in the wide rail and in the rail that floats open from the strip on a narrow window: pressing the profile, the gear, the logout icon (once answered and once refused with `500`) and the disabled question mark; picking another avatar on the account page
- Observable expectation: The footer has no rule over it; the card shows the avatar, `name(login ID)` and the granted permissions (one name as it is, several as the first and the number of the others, such as `시스템 관리자 외 4`, on one line with the full list, roles then deputy appointments worded as on the account page, as its tooltip) with a logout icon at its right end (`aria-label` and title `로그아웃`, no text button anywhere in the rail); under a `--border-default` rule an icon row has the gear at its left end and a disabled `정보` button titled `정보 (추후 제공)` at its right end; the profile opens `설정 > 계정` (current in the settings menu) and the gear opens the settings at `콘솔 표시`; the logout icon asks the server to end the session and the console shows its sign-in screen, and a refusal shows `로그아웃하지 못했습니다.` and stays signed in; an account without an avatar draws its initial and the sidebar shows a newly picked face once back from the settings; in the strip of a narrow window there is no footer until the rail floats open, then the same footer shows
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`
- Test file: `console/src/RailFooter.test.tsx`
- Test node: `Sidebar footer`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 230 passed across the console suite (2026-12-14)

### TEST-UI-039 — Console Rail Folds to a Strip and Floats Open on Hover

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #63, [ADR-0031](docs/adr/0031-console-rail-fold-and-float.md), `docs/design-console.md` §3 (rail)
- Representative input: Pressing `<<` and `>>`; a reload after folding; the pointer resting on, and merely passing over, the strip; keyboard focus on the strip and `Escape`; choosing a menu in the floating rail; opening the settings from a floating rail and returning; a narrow window (`matchMedia` 1199px) with the console and with the settings
- Observable expectation: Folding leaves a strip of `--rail-strip-width` with only the open button (no menu, footer or resize handle) and remembers it in `console:rail-folded`; `>>` unfolds and forgets it; resting on the strip floats the full rail over the page while the page column keeps the strip's width, with the pending badges and footer, and leaving folds it back without touching the remembered choice; a pass over the strip shorter than the delay opens nothing; focus opens it and `Escape` closes it; a menu chosen in the floating rail works and the rail stays open while the pointer is on it; the settings rail is full width with no fold button or floating and the console returns as a closed strip; on a narrow window the console rail is always the strip with no fold or unfold button (its `사이드바 열기` button only floats the rail) and the settings rail is the `62px` icon rail
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with a fake `fetch`; the strip's hover delays run on real timers. The overlay's look in a real browser is not covered by a test
- Test file: `console/src/RailFold.test.tsx`
- Test node: `Console rail fold`
- Command: `npm --prefix console test`
- Evidence: Exit 0 — 241 passed across the console suite (2026-12-14)

### TEST-UI-044 — The Signup Web Page Serves Both Forms, Shows Terms as Text and Never Echoes the Server

- State: covered
- Purpose: rule protection, critical path, specialized protection
- Source: issue #78, [ADR-0035](docs/adr/0035-signup-on-a-server-web-form.md), [ADR-0042](docs/adr/0042-signup-page-and-link.md), [ADR-0044](docs/adr/0044-open-account-pages-and-recovery.md), `docs/client-integration-auth.md` §5
- Representative input: The page, opened at `/signup` and at `/signup/resubmit`, against a fake server: terms with markup, a signup, a resubmission, `validation_error` for `email` with an echoing message, `login_id_unavailable`, `terms_version_mismatch`, a network failure then an edit, signups paused, settings unreadable; the links between the forms and the browser's back button; the shipped binary asked for `/signup`, `/signup/resubmit` and paths below them
- Observable expectation: The terms are text with the version; the button stays off until login ID, password and its confirmation, name, purpose and the terms are all done (the terms alone, or a blank name, switch it off), and the email and phone are marked optional, checked only when written and left out of the request when empty, while the purpose is required and says "required" when left empty; a signup sends `credentials: omit`, one `Idempotency-Key` (kept for the same body, new after an edit), the shown `termsVersion` and no confirmation field, and the done screen holds no password; a resubmission sends the login ID, current password and `newPassword: null` with no key; mismatched passwords and a short purpose stop before sending; a refusal appears under its field in the page's wording and the server's message never reaches the page; the form is the one the path names and there is no toggle; the link to the other form keeps the login ID and drops every typed password, and back restores the other form; a taken ID asks for another and offers resubmission, until the ID is edited; resubmission stays open while new signups are paused; changed terms reload and clear the consent while keeping the typed values; paused signups show a notice instead of the form; English can be chosen and is remembered; a failed settings load can be retried. The binary serves `/signup` as HTML with `no-cache`, `Referrer-Policy: no-referrer`, the console CSP and no cookie, its script is served, `/signup/resubmit` is the same page with the same headers, `/signup/extra`, `/signup/resubmit/extra` and the reserved `/recovery/password` are `404`, and without an embedded console `/signup` and `/signup/resubmit` are `404`; `check:csp` finds no inline script or external URL in either page
- Level: unit, e2e
- Execution group: Consumer contract tests, Default server tests
- Boundary: Vitest jsdom with a fake `fetch`; the shipped binary over HTTP
- Test file: `console/src/Signup.test.tsx`, `server/crates/api/tests/e2e.rs`, `console/scripts/check-csp.mjs`
- Test node: `shows the terms as plain text and keeps the button off until they are agreed to`, `switches the button on only when every required box and the terms are done`, `marks email and phone optional, sends only what is written, and keeps the purpose required`, `says a required box is required when it is left empty, and clears that on typing`, `sends the signup with the shown terms version and an Idempotency-Key, no cookie, no confirm field`, `catches mistakes before sending: mismatched passwords and a short purpose`, `checks values the way the server does`, `shows a server refusal under its field in words of its own, never the server's text`, `asks for another login ID when it is taken`, `reloads the terms and asks again when they changed, and keeps what was typed`, `reuses the key when the same body is sent again after a network failure, and not after an edit`, `tells a closed installation so and offers no form`, `resubmits with the login ID and current password, an optional new password and no confirm`, `opens the form its path names, with no toggle between them`, `moves between the forms by a link, keeps the login ID, and drops every typed password`, `follows the browser's back button between the forms`, `offers resubmission under a login ID the server says is unavailable`, `keeps resubmission open when new signups are paused`, `offers English, remembers the choice, and can show or hide a password`, `keeps both language buttons one fixed width, so choosing one does not resize the control`, `says so, and can try again, when the settings cannot be loaded`, `test_pkg_003_install_serve_backup_restore_with_the_shipped_binary`
- Command: `npm --prefix console test`, `npm --prefix console run build && npm --prefix console run check:csp`, `SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo test -p synapse-lab-api --test e2e`
- Evidence: Exit 0 — 307 console tests passed, CSP check OK, e2e passed (2026-12-16)

### TEST-MIG-018 — Upgrade Migration Adds Group Tables and Preserves Existing Data

- State: covered
- Purpose: rule protection, migration safety
- Source: issue #96, [ADR-0045](docs/adr/0045-group-management-and-scoped-approvals.md), `docs/group-management-design.md` §3
- Representative input: Existing database migrated through `0027`, upgraded with `0028_groups.sql`, verified for case-insensitive active group name uniqueness, partial uniqueness after soft delete, and `WITHDRAWN` group review status
- Observable expectation: All new group tables/columns and indexes exist, pre-existing users/skills keep `visibility = 'org'` and `requested_group_id = NULL`, duplicate active names fail while soft-deleted names can be reused
- Level: integration
- Execution group: Default server tests
- Boundary: Real SQLite schema migration harness (`synapse-lab-storage`)
- Test file: `server/crates/storage/tests/upgrade_groups.rs`
- Test node: `test_mig_018_upgrade_adds_group_tables_and_preserves_existing_rows`
- Command: `cargo test -p synapse-lab-storage --test upgrade_groups`
- Evidence: Exit 0 — passed (2026-12-17)

### TEST-GRP-001 through TEST-GRP-005 — Group Lifecycle, Scoped Leader Approvals, and Per-Group Skill Deployment

- State: covered
- Purpose: rule protection, critical path, security boundary
- Source: issue #96, [ADR-0045](docs/adr/0045-group-management-and-scoped-approvals.md), `docs/group-management-design.md` §2–§5
- Representative input:
  - `TEST-GRP-001`: Admin group CRUD with nullable initial leader, regular-user `CREATE` request & leader `DELETE` request approval/rejection, open console login for plain users, `409 leader_cannot_be_removed` and `409 group_leader_protected`, `USER_ADMIN` privilege escalation guard on leader accounts (`403 privilege_escalation_forbidden`).
  - `TEST-GRP-002`: Unauthenticated `signup-settings` group list (`id`/`name` only), signup & resubmit with group selection, leader approval + auto-enrollment, leader blocked from revoking/resetting/deleting `ACTIVE` users and from reading other groups' PII/history, unassigned/leaderless signups handled by global admins.
  - `TEST-GRP-003`: Multi-group skill upload (`TeamA`, `TeamB`), independent approval by Leader A (immediate deploy to A while B pending/rejected), version × group visibility isolation (`v2` approved for A only never leaks to B), partial-approval `v2` auto-withdrawing stale `v1` pending review, `bulk-approve` preserving `groupId` scope, non-owner `open` contributor scope lock.
  - `TEST-GRP-004`: Group deletion moves pending signups to unassigned and halts sole-group skill deployment without widening to `org`; `POST /v1/synapse-lab/skills/status` reports removed/unscoped skills as unavailable.
  - `TEST-GRP-005`: Leader-scoped `GET /admin/api/skills` and `PATCH /admin/api/skills/{id}/scope` (own-group exclude/re-include only; block/owner/delete/other-group rejected with `403`).
- Observable expectation: Every permission boundary, optimistic lock, audit record, and isolation rule holds over real HTTP + SQLite
- Level: contract, integration
- Execution group: Provider contract tests
- Boundary: Real HTTP server, in-process SQLite WAL, `ManualClock`
- Test file: `tests/contract/tests/groups.rs`
- Test node: `test_grp_001_group_lifecycle_requests_and_leader_protection`, `test_grp_002_signup_group_routing_and_leader_scope_boundaries`, `test_grp_003_multi_group_independent_skill_approval_and_isolation`, `test_grp_004_group_deletion_and_membership_removal_safety`, `test_grp_005_leader_skill_scope_management_and_restrictions`
- Command: `cargo test -p synapse-lab-contract-tests --test groups`
- Evidence: Exit 0 — 5 passed (2026-12-17)

### TEST-UI-048 — Groups Panel, Unified Account & Group Approvals, Scoped Skill Review/Scope UI, and Signup Group Dropdown

- State: covered
- Purpose: rule protection, critical path
- Source: issue #96, [ADR-0045](docs/adr/0045-group-management-and-scoped-approvals.md), `docs/group-management-design.md` §6
- Representative input: Regular active user landing on `그룹` and submitting a group creation request; admin inspecting a leaderless group and assigning a leader; `USER_ADMIN` approving a `GROUP_CREATE` request in `계정·그룹 결재`; group leader reviewing a group-scoped skill (preserving `groupId` & `groupReviewVersion`) and toggling own-group deployment in `스킬` without delete/owner/block controls; `SignupPage` selecting an optional group with `미지정` default
- Observable expectation: Menus, badges, Proposal A inspector controls, `btn-outline` button tiers, plain-text rendering, and API payloads match the OpenAPI contract
- Level: unit
- Execution group: Consumer contract tests
- Boundary: Vitest jsdom with fake `fetch`
- Test file: `console/src/Groups.test.tsx`
- Test node: `Groups & Scoped Approvals UI (#96)`
- Command: `npm --prefix console test && npm --prefix console run build && npm --prefix console run check:csp`
- Evidence: Exit 0 — 318 console tests passed, CSP check OK (2026-12-17)

### TEST-CRYPTO-002 — Stored-Data Labels Survive the Product Rename

- State: covered
- Purpose: regression protection, specialized protection
- Source: `docs/adr/0046-product-rename-to-synapse-lab.md` (issue #100)
- Representative input: Build the associated data for skill, artifact, master key check, login ID HMAC, account contact and signup contact
- Observable expectation: Each label is byte-for-byte what data already written is bound to (`adehone:v1:...`)
- Level: unit
- Execution group: Default server tests
- Boundary: Real label functions
- Test file: `server/crates/crypto/src/lib.rs`, `server/crates/api/src/keystore_tests.rs`
- Test node: `tests::stored_content_labels_keep_their_bytes`, `stored_key_and_contact_labels_keep_their_bytes`
- Command: `cargo test -p synapse-lab-crypto && cargo test -p synapse-lab-api --lib`
- Evidence: Exit 0 — 219 workspace tests passed, 0 failed (2026-12-17)

### TEST-LIFE-001 — An Unused Account Is Deactivated and Activated Again on Request

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 3, 6, 7, 8 (issue #88)
- Representative input: 31 days without use, then sign-ins with a wrong and a right password, a request, a duplicate and an approval
- Observable expectation: Status `REVOKED`/`INACTIVITY`; a wrong password stays `401`; `403 account_dormant` with `requestPending`; duplicate `409`; approval activates and restarts the period; history and audit steps written
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_001_unused_account_is_deactivated_and_reactivated_on_request`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-LIFE-002 — Rejection Reason and Administrator Deactivation

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 8, 9 (issue #88)
- Representative input: A rejection without and with a reason; an administrator revocation followed by a request
- Observable expectation: Reason required and shown in `details.rejectionReason`; an administrator-deactivated account gets `account_revoked` and its request `409`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_002_rejection_and_administrator_deactivation`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-LIFE-003 — Use and Exemptions Keep Accounts Active

- State: covered
- Purpose: safety, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 3, 5 (issue #88)
- Representative input: Token refresh on day 20, checks on day 40 and day 440 with a group leader and the only system administrator
- Observable expectation: The refreshed account stays active on day 40; the leader and the last system administrator are never deactivated
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_003_use_and_exemptions_keep_accounts_active`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-LIFE-004 — A Group Leader Decides Only Their Members' Activation Requests

- State: covered
- Purpose: safety
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 8 (issue #88)
- Representative input: A leader lists and approves before and after the applicant leaves the group
- Observable expectation: Outside the group the request is not listed and deciding it is `404`
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_004_group_leader_scope`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-LIFE-005 — The Inactivity Period Is Changed With Reason and Reauth

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 4 (issue #88)
- Representative input: Updates without reauth, with 45 days, without a reason, with an old version, then 15 days
- Observable expectation: `403`, `400`, `400`, `409`; 15 days applies to an existing account on day 16
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_005_inactivity_settings`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-LIFE-006 — An Inactive Skill Blocks New Installs Only

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 10 (issue #88)
- Representative input: Disable, list, detail, download as owner and as a new user, status query, enable
- Observable expectation: Hidden and not downloadable by a new user, downloadable by the holder, `skillState: DISABLED`, restored by enable
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_006_inactive_skill_blocks_new_installs_only`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-LIFE-007 — An Inactive Group Has No Effect and Keeps Its Members

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md) decisions 11 (issue #88)
- Representative input: Disable a group with a leader and a member, then enable it
- Observable expectation: Not offered at signup, leader role gone, member count kept, role restored
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Real handlers over HTTP on SQLite tempdir, manual clock
- Test file: `tests/contract/tests/status_lifecycle.rs`
- Test node: `test_life_007_inactive_group`
- Command: `cargo test -p synapse-lab-contract-tests --test status_lifecycle`
- Evidence: Exit 0 — 7 passed (2026-12-17)

### TEST-MIG-019 — Upgrade Adds the Lifecycle States and Keeps Skill History

- State: covered
- Purpose: regression protection
- Source: `server/crates/storage/migrations/0029_status_lifecycle.sql`, [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md)
- Representative input: A database at migration 0028 with active, inactive and pending accounts, a group and a skill history step
- Observable expectation: Inactive accounts become `ADMIN`, only active accounts get `last_active_at`, history rows survive the table rebuild and `DISABLED`/`ENABLED` are accepted
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_status_lifecycle.rs`
- Test node: `test_mig_019_upgrade_adds_lifecycle_states_and_preserves_history`
- Command: `cargo test -p synapse-lab-storage --test upgrade_status_lifecycle`
- Evidence: Exit 0 — passed (2026-12-17)

### TEST-UI-046 — Console Shows the Three States, Activation Requests and the Inactivity Setting

- State: covered
- Purpose: rule protection, regression protection
- Source: [ADR-0047](docs/adr/0047-active-inactive-discarded-states.md), [design-console.md](docs/design-console.md)
- Representative input: A dormant sign-in, a queue row approved and rejected, a period change, a group deactivation
- Observable expectation: The request form sends login ID, password and reason; decisions send the read version and a rejection a reason; the period is sent only after reason and password; the group shows as inactive
- Level: component
- Execution group: Console tests
- Boundary: React components against a fake fetch
- Test file: `console/src/StatusLifecycle.test.tsx`
- Test node: `Sign-in of an account made inactive from disuse; Activation requests in the approval screen; Inactivity setting; Deactivating a group`
- Command: `cd console && npx vitest run src/StatusLifecycle.test.tsx`
- Evidence: Exit 0 — 6 passed (2026-12-17)

### TEST-2FA-001 — One Device per Account, Registered Only by the Owner

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Register a client-made `deviceId` (43 characters, 32 bytes) with the right and the wrong current password, and with a malformed, short, long and repeated-byte value; repeat the same registration (a lost answer); register a second `deviceId` with the right password; sign in from another computer;  release with the right and a wrong `deviceId`; an administrator reset with and without a reason and on oneself
- Observable expectation: A malformed or repeated-byte ID is `400 validation_error`; the first registration stores only the SHA-256 (the ID appears in no column, log, audit record or response); a wrong password is `401` and counts toward the app sign-in lock; the same ID again is `200` and changes nothing; a second ID is `409 two_factor_device_exists` even with the right password and signing in elsewhere never replaces the device; the login request and response are unchanged and no environment field is accepted; a wrong release is `403 two_factor_device_mismatch`; a reset needs a reason and recent re-auth, is refused on oneself and, for `UserAdmin`, on admin-role and deputy accounts (`SystemAdmin` may reset them), is audited and ends waiting challenges and clears the lock without touching sessions or the password
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/two_factor_device.rs`
- Test node: `test_2fa_001_device_is_registered_by_the_owner_and_never_overwritten`, `test_2fa_001_fifth_wrong_password_locks_registration_with_the_sign_in_lock`, `test_2fa_001_administrator_resets_a_device_with_a_reason`, `test_2fa_001_administrator_cannot_reset_own_account`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_device`
- Evidence: Exit 0 — 4 passed (2026-12-18); simulator `S17` repeats the registration, mismatch and reset steps against the built binary with the device requirement switched off (ADR-0050 decision 9; the harness policy has it off). Release and direct reset now also end every app session; that is checked here and in `TEST-2FA-015`

### TEST-2FA-002 — Approval Needs the Token and the Registered Device

- State: covered
- Purpose: rule protection, critical path
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Approve a waiting challenge from the account's session with the registered `deviceId`, with another `deviceId`, with no registered device, from another user's session, and for an unknown or foreign challenge ID
- Observable expectation: Only the matching device approves (`200`); a wrong or missing device is `403 two_factor_device_mismatch` and counts no wrong number; another user's or unknown ID is `404 two_factor_challenge_not_found`; the list never carries the number; `session/status` shows `pendingTwoFactor` and a read-only call writes nothing
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server
- Test file: `tests/contract/tests/two_factor_challenge.rs`
- Test node: `test_2fa_002_only_the_registered_device_approves_and_the_number_is_never_listed`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_challenge`
- Evidence: Exit 0 — passed (2026-12-18); the waiting list and approve calls are also sent by the simulator tab `2차 인증`, whose scenario `S17` checks the empty list, `pendingTwoFactor` 0 and the unknown-ID `404`

### TEST-2FA-003 — Challenge Life, Single Use and Action Binding

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Approve at 119 s and at 121 s; confirm 59 s and 61 s after approval and after 180 s in all; confirm twice; confirm a `profile_change` with the same and with a changed field value; approve a denied, failed or used challenge (clock moved with `state.clock`)
- Observable expectation: Approval after 120 s is `409 two_factor_challenge_closed` (`expired`); confirm works until 60 s after approval and never past 180 s; a challenge is used once and the second confirm fails; a changed field is `409 two_factor_action_mismatch` and uses nothing up; denied and failed challenges are never approved
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, controllable clock
- Test file: `tests/contract/tests/two_factor_challenge.rs`
- Test node: `test_2fa_003_an_approval_after_120_seconds_is_closed_and_one_before_is_not`, `test_2fa_003_confirm_is_used_once_within_60_seconds_of_the_approval`, `test_2fa_003_a_changed_action_is_refused_and_uses_nothing_up`, `test_2fa_003_denied_and_replaced_challenges_are_never_approved`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_challenge`
- Evidence: Exit 0 — 5 passed with 002 (2026-12-18)

### TEST-2FA-004 — Three Wrong Numbers Close a Challenge, Five in a Row Lock Approving for 15 Minutes

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Enter wrong numbers 3 times on one challenge; request a new one and enter 2 more; enter the right number while locked; deny while locked; wait 15 minutes; succeed once, then fail again; parallel wrong numbers
- Observable expectation: The third wrong number is `409` (`failed`) and the fifth in a row is `429 too_many_attempts` with `retryAfterSeconds` even if it was also the third; the count carries across re-issued challenges and survives a new session; the right number is `429` while locked, deny still works, no session ends and neither the app sign-in lock nor the console current-password lock moves; the first wrong number after the lock counts as one; a success resets to 0; parallel guesses are all counted
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, controllable clock
- Test file: `tests/contract/tests/two_factor_lock.rs`
- Test node: `test_2fa_004_three_wrong_numbers_close_a_challenge_and_five_in_a_row_lock`, `test_2fa_004_parallel_wrong_numbers_are_all_counted`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_lock`
- Evidence: Exit 0 — passed (2026-12-18)

### TEST-2FA-005 — Re-Issue Limits and the Client's Query Guard

- State: covered
- Purpose: rule protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Issue a challenge for a signed-in account twice within 30 s, six times within 10 minutes, then after the windows; list challenges twice within 2 s
- Observable expectation: A second issue within 30 s and a sixth within 10 minutes are `429 too_many_attempts` with `Retry-After`; the windows open again on schedule; a second list within 2 s is `429` and writes no row
- Level: integration, contract
- Execution group: Provider contract tests
- Boundary: Controllable clock
- Test file: `tests/contract/tests/two_factor_lock.rs`
- Test node: `test_2fa_005_reissue_is_limited_to_one_per_30_seconds_and_five_per_10_minutes`, `test_2fa_005_the_waiting_list_cannot_be_read_twice_within_two_seconds`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_lock`
- Evidence: Exit 0 — 4 passed with 004 (2026-12-18)

### TEST-2FA-006 — Open Recovery Answers Are the Same for Every Input

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #83, issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md) (ADR-0044 decisions 6 and 7)
- Representative input: Recover a password and a login ID with: an eligible account, an unknown login ID, a wrong name, an account with no device, a locked device, a revoked account, an admin-role account, a re-issue inside the 30-second cooldown, an ambiguous name and department; then deny or wrongly answer the real ones; switch the method off
- Observable expectation: Every first answer is `202` with the same keys, a four-digit number and the same life, and the confirm is `409 two_factor_pending` then `409 two_factor_expired` for all (a denied, failed or replaced real challenge also reads as pending until it expires); decoys store no account and write no audit row; a real one is audited without the number, secret or id; a login ID matches whatever its case; a name is usable only when exactly one active account has it; malformed input is `400` for everyone and an unreadable body is not echoed; the method off is the same `403 two_factor_disabled` for every input and removes `app` from `recoveryChannels`; `links` carries the two recovery pages once the public address is set
- Level: contract, unit (console)
- Execution group: Provider contract tests, Consumer contract tests
- Boundary: Real HTTP server, jsdom
- Test file: `tests/contract/tests/two_factor_recovery.rs`, `tests/contract/tests/signup_department.rs`, `console/src/Signup.test.tsx`
- Test node: `test_2fa_006_*` and `test_2fa_011_switching_the_method_off_closes_the_open_pages`, `test_auth_010_*`, `test_auth_032_*`, `Recovery pages (ADR-0044, ADR-0049)`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_recovery --test signup_department`, `npm --prefix console test -- --run Signup`
- Evidence: Exit 0 — 10 recovery contract tests (7 here, 1 in `TEST-2FA-011`'s switch, 2 links/shape), 26 console tests passed (2026-12-18); simulator `S21` repeats the same-shape and waiting steps against the built binary. The number, secret and `deviceId` in no log is by construction (never passed to `tracing`) and is not asserted by a log capture

### TEST-2FA-007 — An Approved Recovery Gives a Temporary Password or the Login ID Once

- State: covered
- Purpose: critical path, rule protection
- Source: issue #83, issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Recover a password and a login ID for an eligible account, approve with the number, confirm; confirm again; a confirm at the other purpose's endpoint; a wrong secret; the account revoked after the approval; sign in with the temporary password
- Observable expectation: The first confirm returns `{temporaryPassword, expiresAt}` (24 hours) or `{loginId}` with `Cache-Control: no-store`; every app session ends; the next sign-in is `403 password_change_required` and the old password is `401`; a second confirm is `409 two_factor_expired`; a challenge of one purpose is never used up by the other's endpoint or by a wrong secret; an account that lost eligibility after the approval gets nothing and is untouched; `user.password_recovery` and `user.login_id_recovery` are audited in the same transaction with only `{"method":"two_factor"}`
- Level: contract, e2e
- Execution group: Provider contract tests, Linked-client simulator
- Boundary: Real HTTP server, linked-client simulator against the built binary
- Test file: `tests/contract/tests/two_factor_recovery.rs`, `tools/linked-client-sim/src/scenarios.mjs` (`S21`)
- Test node: `test_2fa_007_*`, `S21`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_recovery`, `node tools/linked-client-sim/bin/sim.mjs scenarios`
- Evidence: Exit 0 — 3 contract tests passed; simulator 30 scenarios passed (2026-12-18). Not yet covered: the confirm failing after the challenge was used up (a database error between the two steps leaves the person to ask again)

### TEST-2FA-008 — Admin-Role and Unregistered Accounts Never Use the Number Match

- State: in progress
- Purpose: rule protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Start a `profile_change` or a recovery for an account with an admin role, for a revoked account and for an account that released its device
- Observable expectation: No real challenge is made; the console keeps its password re-check (ADR-0024, ADR-0033); the open page's answer is the decoy shape; the administrator request of ADR-0044 stays available
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server
- Test file: `tests/contract/tests/two_factor_settings.rs`
- Test node: `test_2fa_008_admin_role_revoked_and_unregistered_accounts_get_no_challenge`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_settings`
- Evidence: Exit 0 — passed (2026-12-18) for the issue side: no challenge for an account without a device (`409 two_factor_device_required`), with an admin role or revoked (`403 two_factor_not_available`). The open recovery page answers with the decoy shape for a revoked account, an admin-role account and an account with a locked device (`TEST-2FA-006`)

### TEST-2FA-009 — Challenge Storage Holds No Plain Number and Is Swept

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md)
- Representative input: Make and approve challenges, read `two_factor_challenges`, logs and `audit_logs`; let rows expire and make a new challenge
- Observable expectation: Only the HMAC of the number and the hash of the web secret are stored; no number, secret, `deviceId` or temporary password in any column, log or audit record; expired rows are never accepted and are removed ten minutes after expiry; challenges are not in `notifications`; deleting the user removes the device
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, controllable clock
- Test file: `tests/contract/tests/two_factor_settings.rs`
- Test node: `test_2fa_009_challenges_hold_only_hashes_and_expired_rows_are_swept`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_settings`
- Evidence: Exit 0 — passed (2026-12-18): no number or secret in any column, decoy rows have no account, rows are removed ten minutes after expiry, deleting the account removes its device and challenges. Logs and audit rows are not asserted here; the audit actions carry no value by construction

### TEST-2FA-010 — The Simulator Drives the Whole Flow Without the Real Client

- State: in progress
- Purpose: critical path
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md), [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md)
- Representative input: `tools/linked-client-sim` signs in with a `deviceId`, registers through the sign-in dialog, is refused from another PC, asks for a reset, and registers on its own (switch off); the dummy-data seeder registers its accounts the same way; the recovery scenario runs end to end (issue #97)
- Observable expectation: Each scenario ends with the expected status codes and no value from 1–9 printed in its output; `registrationToken` and `deviceId` are masked in the trace
- Level: E2E
- Execution group: Linked-client simulator
- Boundary: Node 22+, built `target/debug/synapse-lab-console`
- Test file: `tools/linked-client-sim/`
- Test node: `S17`, `S18`, `S19` (and the whole suite, 28 scenarios); `test/mask.test.mjs`
- Command: `node tools/linked-client-sim/bin/sim.mjs scenarios --only S17,S18,S19`
- Evidence: Whole suite passed against the built binary (2026-12-18): 28 passed, 0 failed (`S17` the optional registration from settings with the requirement off, `S18` required device and its reset request, `S19` temporary password and the switch). Still missing: the recovery scenario (issue #97) and a waiting challenge to approve (needs a web page that issues one: issues #82 and #97)

### TEST-2FA-011 — The Method Switch Is Controlled by the System Administrator and Keeps Registered Devices

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md) decision 11
- Representative input: Read and change `/settings/two-factor` as `SYSTEM_ADMIN`, as `UserAdmin`, as a deputy and as an app user; turn `app` off with and without a reason, with a stale `version`, without recent re-auth; send an unknown or missing method; with a challenge waiting and a device registered, turn off and on again
- Observable expectation: Only `SYSTEM_ADMIN` changes it (others `403`); the default is on; turning off needs a reason (1 to 500 characters), turning on does not; both need recent re-auth and write `settings.two_factor_update` with the method, before and after and the reason in the same transaction; a stale `version` is `409`; an unknown, duplicated or missing method is `400 validation_error` (an unavailable method gets `409 two_factor_method_unavailable` once one exists with issue #93); off ends waiting challenges, makes no new one, answers `enabled:false` on `GET /two-factor/device`, `403 two_factor_disabled` on registration (removing `app` from `recoveryChannels` comes with issue #97); the registered device is still there after turning it on again and the number limits are not in the settings
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/two_factor_settings.rs`
- Test node: `test_2fa_011_only_system_administrators_change_the_switch`, `test_2fa_011_switching_off_needs_a_reason_and_keeps_registered_devices`, `test_2fa_011_user_detail_shows_the_registered_device_without_its_identifier`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_settings`
- Evidence: Exit 0 — 5 passed with 008 and 009 (2026-12-18)

### TEST-2FA-012 — The Two-Factor Settings Screen Draws One Row Per Method With Reason-Gated Off

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #94, [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md) decision 11
- Representative input: Open `설정 > 인증` as `SYSTEM_ADMIN` and as other roles; turn the switch off and cancel, off with an empty and a valid reason, and on; a failed save; an unavailable method row
- Observable expectation: The menu shows only to `SYSTEM_ADMIN`; one row (`앱 숫자 매칭`) with its explanation under the name and no explanation button; off asks for a reason and shows the effect text, and the switch changes only after the server confirms; a failure keeps the switch and shows the top failure notice; the user detail shows the device name and date as plain text and offers a reset (reason and password) only when a device exists and it is not one's own account; no field for digits, seconds or tries exists
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/TwoFactorSettings.test.tsx`
- Test node: `설정 > 인증`, `2차 인증 기기 in the user detail`
- Command: `cd console && npx vitest run src/TwoFactorSettings.test.tsx`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-2FA-013 — Sign-In and Refresh Need the Registered Device, and a Temporary Password Never Registers One

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decisions 1–4
- Representative input: With the requirement on, sign in with no `deviceId`, with a malformed one, from an account with no device, with the registered ID and from another computer; register through `POST /auth/device` with a wrong, an expired and a right `registrationToken`, and again with the same ID; refresh with a copied refresh token from another computer; an administrator's temporary password followed by the change with its `changeToken`
- Observable expectation: Order of checks is password, status, `password_change_required`, device; a missing or malformed ID is `400 validation_error`; no device is `403 device_registration_required` and another device `403 device_mismatch` (with the device name and date and the state of a request), both carrying a one-time hashed `registrationToken` that lasts 10 minutes; registration is `201` with a session (the same ID again `200`), writes `two_factor.device_registered` (`via: sign_in`) and a wrong token is `401 invalid_registration_token`; refresh from another computer is `403` without rotating the token, revoking the family or giving a token, and the owner's session still refreshes; the temporary-password change is `204` with no session and the next sign-in meets the registration dialog; no stored value or response holds the ID
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/two_factor_required.rs`
- Test node: `test_2fa_013_sign_in_needs_the_registered_device`, `test_2fa_013_refresh_from_another_computer_is_refused_and_changes_nothing`, `test_2fa_013_a_temporary_password_never_registers_a_device`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_required`
- Evidence: Exit 0 — 8 passed with 014–016 (2026-12-18); simulator `S18`, `S19` repeat the flow against the built binary

### TEST-2FA-014 — The Device Requirement Is a System-Administrator Switch, On by Default

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decision 9
- Representative input: Read and change `deviceRequired` in `/settings/two-factor` as `SYSTEM_ADMIN`, `UserAdmin`, a deputy; switch off with and without a reason, without recent re-auth, with a stale `version`; sign in and refresh with and without an ID while off and on; a fresh server with no stored policy
- Observable expectation: Only `SYSTEM_ADMIN` changes it; switching off needs a reason (1 to 500) and recent re-auth, switching on needs no reason; both write `settings.two_factor_update` with `deviceRequired` and `previousDeviceRequired` in the same transaction; the counts of registered and unregistered active accounts are returned; while off sign-in and refresh ignore the ID (even a malformed one) and registered devices stay; switching on does not end open sessions; the default with no stored policy is on
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/two_factor_required.rs`
- Test node: `test_2fa_014_the_requirement_switch_is_guarded_and_audited`, `test_2fa_014_the_requirement_is_on_until_an_administrator_switches_it_off`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_required`
- Evidence: Exit 0 — 8 passed with 013, 015, 016 (2026-12-18); simulator `S19` switches it off with a reason and on again

### TEST-2FA-015 — A Device Reset Is Asked by the Person and Decided by an Administrator; Release and Direct Reset End the Sessions

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decisions 5 and 6
- Representative input: From another computer ask for a reset with no, a blank and a valid reason, and again while one waits; list the request as `SYSTEM_ADMIN`; reject without and with a reason; ask again and approve with and without recent re-auth; sign in again; read the history; release the device and reset it directly while a request waits
- Observable expectation: One pending request per account (`409 device_reset_request_pending`), none without a device (`409 two_factor_device_required`); the request shows in `사용자 결재` as `DEVICE_RESET` with the reason and the device, and in the summary count; reject needs a reason, shows on the next sign-in as `details.resetRequest` with the reason, and approve needs recent re-auth, removes the device, ends waiting challenges and every app session and writes `two_factor.device_reset` (`via: request`); a closed request is `409 device_reset_request_closed`; request, decision and history rows exist in the same transaction; release and direct reset (`via: direct`) end all app sessions and withdraw the waiting request; the user's flow shows registered, released and directly reset steps (read from the audit log, in write order, with the actor and the reason, no device name or ID) and the decision-history list does not
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/two_factor_required.rs`
, `test_2fa_015_the_flow_shows_registration_release_and_direct_reset`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_required`
- Evidence: Exit 0 — 9 passed with 013, 014, 016 (2026-12-18); simulator `S18` repeats request, reject, approve and the session end

### TEST-2FA-016 — User Deputies Decide Reset Requests and Other Deputies Do Not

- State: covered
- Purpose: rule protection
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decision 5, [ADR-0009](docs/adr/0009-deputy-approvers.md)
- Representative input: List, approve and reject a device-reset request as a user-kind deputy, a skill-kind deputy and an app user; the deputy's other endpoints
- Observable expectation: A user-kind deputy lists and decides reset requests (approve after re-auth, reject with a reason) and the decisions are audited with the deputy as actor; a skill-kind deputy and an app user are refused (`403`); every other `/admin/api/*` endpoint still refuses the deputy (`delegate_approval.rs` lists the three new operations in its user-deputy table)
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/two_factor_required.rs`, `tests/contract/tests/delegate_approval.rs`
- Test node: `test_2fa_016_user_deputies_decide_reset_requests_and_other_deputies_do_not`, `TEST-DEL-002` table
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_required --test delegate_approval`
- Evidence: Exit 0 (2026-12-18)

### TEST-2FA-017 — The Console Decides Device Resets and Switches the Requirement With a Reason

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decisions 5 and 9
- Representative input: Open `사용자 결재` with a `기기 초기화` request; approve with the password and reject with no and with a reason; a request closed by someone else; open `설정 > 인증` and turn `기기 등록 필수` off (cancel, empty and valid reason) and on
- Observable expectation: The row and the detail show the kind, reason and device name as plain text, with the "verify the person elsewhere" notice; approve sends the password re-check first and the version it read; reject needs a reason; a stale request refreshes the list; the requirement row shows the counts, asks for a reason and the password when switching off and confirms (without a reason) when switching on, and keeps saying it is off; the switch changes only after the server confirms
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/DeviceReset.test.tsx`, `console/src/TwoFactorSettings.test.tsx`
- Test node: `기기 초기화 requests`, `설정 > 인증 > 기기 등록 필수`, `DecisionTimeline` device steps (`console/src/components/DecisionTimeline.test.tsx`)
- Command: `cd console && npx vitest run src/DeviceReset.test.tsx src/TwoFactorSettings.test.tsx`
- Evidence: Exit 0 (2026-12-18); the whole console suite passed (34 files, 343 tests)

### TEST-2FA-018 — The Registered Device Is Told of a Reset Request and Only It Can Withdraw It

- State: covered
- Purpose: rule protection, security invariant
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decision 10
- Representative input: Register a device, ask for a reset from another computer with a reason, read the registered device's inbox and `GET /two-factor/device`, withdraw with another computer's ID, with a malformed ID and with the right ID, withdraw again, decide the withdrawn request, ask again from the other computer
- Observable expectation: The inbox holds `device.reset_requested` (reference type `device_reset`, the request's ID) whose text never contains the reason; the device state shows `resetRequest` with the same ID; a wrong ID is `403 two_factor_device_mismatch`, a malformed one `400`, the right one `204` and the device and session stay; the request is `WITHDRAWN`, gone from the queue, `409 device_reset_request_closed` for a decision or a second withdrawal; `two_factor.device_reset_withdrawn` is audited and shows in the user's flow as `DEVICE_RESET_WITHDRAWN` (account holder as actor, no reason, not in the decision history; `test_2fa_015_the_flow_shows_registration_release_and_direct_reset`, `DecisionTimeline` device steps); the other computer's sign-in shows no `resetRequest` and may ask again (`202`). The simulator's `S18` repeats the notification and withdrawal against the built binary
- Level: contract
- Execution group: Provider contract tests
- Boundary: HTTP, SQLite
- Test file: `tests/contract/tests/two_factor_required.rs`, `tools/linked-client-sim/src/scenarios.mjs` (`S18`)
- Test node: `test_2fa_018_the_registered_device_is_told_of_a_reset_request_and_can_withdraw_it`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_required`
- Evidence: Exit 0 — 11 passed (2026-12-18); `node tools/linked-client-sim/bin/sim.mjs scenarios` 28 passed

### TEST-2FA-019 — Nobody Decides Their Own Reset, and an Administrator Account Needs a System Administrator

- State: covered
- Purpose: rule protection, security invariant
- Source: issue #94, [ADR-0050](docs/adr/0050-device-required-for-app-sign-in.md) decision 11, CLAUDE.md admin-role invariant
- Representative input: Give Alice and Bob the `UserAdmin` role; Alice registers a device and asks for a reset from another computer; Alice approves and rejects her own request, Bob (user administrator) approves it, then the system administrator approves it
- Observable expectation: The list marks `requesterIsAdmin`; Alice's own approve and reject are `403 self_action_forbidden`; Bob's approval is `403 privilege_escalation_forbidden`; the device is still registered after both; the system administrator's approval is `204` and removes the device. The console disables both buttons with the matching sentence for the own request and for a user administrator on an administrator account's request, and keeps them enabled for a system administrator (`TEST-2FA-017`)
- Level: contract, unit
- Execution group: Provider contract tests, Consumer contract tests
- Boundary: HTTP, SQLite, jsdom
- Test file: `tests/contract/tests/two_factor_required.rs`, `console/src/DeviceReset.test.tsx`
- Test node: `test_2fa_019_nobody_decides_their_own_reset_and_an_administrator_account_needs_a_system_admin`, `기기 초기화 in 사용자 결재`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_required`; `cd console && npx vitest run src/DeviceReset.test.tsx`
- Evidence: Exit 0 (2026-12-18)

### TEST-UI-049 — Every Action in an Account's Activity List Has Words

- State: covered
- Purpose: regression protection (issue #109: group requests, leader changes and scope changes read "기타 작업")
- Source: issue #109, [ADR-0030](docs/adr/0030-account-page-avatar-activity.md)
- Representative input: The audit action of every `record_audit_tx` call that names an actor, and the `account.actions` words of both console languages
- Observable expectation: Both languages have words for every such action, and no words are kept for an action the server never records
- Level: contract
- Execution group: Consumer contract tests
- Boundary: Server and console sources compared as text; actions chosen at run time through a variable are outside the first check
- Test file: `tests/contract/tests/console_activity_labels.rs`
- Test node: `test_ui_049_the_console_names_every_action_an_account_can_have_in_its_activity`
- Command: `cargo test -p synapse-lab-contract-tests --test console_activity_labels`
- Evidence: Exit 0 — failed on 11 actions before the fix, passes after it (2026-12-18)

### TEST-MAIL-001 — Only the System Administrator Reads or Changes the Mail Connection

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 1, 6
- Representative input: Read, save and test as an app user, as `UserAdmin` and as `SYSTEM_ADMIN`
- Observable expectation: An app token is `401`; `UserAdmin` is `403` on read, save and test; nothing is saved by the refused calls
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_001_only_system_administrators_read_or_change_it`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-002 — Saving Needs Re-authentication, a Reason and the Current Version

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 6
- Representative input: Save after the re-authentication window, with a blank reason, with a stale version, then correctly; save again with the old version
- Observable expectation: `403 reauth_required`, `400 validation_error`, `409 version_conflict`; the first save is version `1` with `configured:true`, `available:false` and no password; a repeat with the old version is `409`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_002_saving_needs_reauth_a_reason_and_the_current_version`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-003 — Every Field Is Checked and a Password Is Never Sent Unencrypted

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 2
- Representative input: A bad host, port, security, sender address (also with a line break), sender name (with a line break), a private key or non-certificate as the CA; an account with `NONE`; a password without a username; a username without any password
- Observable expectation: Each is `400 validation_error` naming the field in `details.field`; nothing is saved
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_003_each_field_is_checked`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-004 — The Password Is Sealed, Kept, Replaced, Dropped and Never Returned

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 5, 6
- Representative input: Save with a password, read it back, save without a password, with a new one, then without a username; read the table and the audit rows
- Observable expectation: No response contains the password; the stored value is ciphertext; leaving it out keeps the sealed value byte for byte; a new value changes it; removing the username removes it; the audit rows hold field names and reasons but no host, account, address or password
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_004_the_password_is_sealed_kept_replaced_and_never_returned`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-005 — A Test Send Marks Only the Tested Settings as Available

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 3, 4
- Representative input: Test with a bad recipient and a stale version; test against a fake SMTP server; test again at once; save a change; read the audit
- Observable expectation: `400`/`409` first; success gives `ok:true`, `available:true`, `testedAt`, and the server received `MAIL FROM` and `RCPT TO`; the second test is `429`; any save clears `testedAt` and `available`; the audit holds `SUCCESS` and no recipient
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_005_a_test_send_marks_only_the_tested_settings_as_available`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-006 — A Failed Test Reports One Fixed Code and Changes Nothing

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 3, 4
- Representative input: Test with nothing saved; against a closed port; against a server that refuses the recipient
- Observable expectation: `409 mail_not_configured`; `ok:false` with `connect_failed`, then `rejected`; `available` stays false; the audit records `FAILURE` twice; no server text is returned
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_006_a_failed_test_reports_a_fixed_code_and_changes_nothing`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-007 — Deleting Clears Everything and the Version Keeps Counting

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 5, 6
- Representative input: Delete with a stale version, a blank reason, then correctly; delete again; save with version `0` and with `2`
- Observable expectation: `409`, `400`, then `200` with `configured:false` and `version` `2`; the sealed password is gone; deleting again is `404`; a stale form with version `0` is `409` and `2` creates version `3`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_settings.rs`
- Test node: `test_mail_007_deleting_clears_everything_and_the_version_keeps_counting`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_settings`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-008 — The Integrations Screen Registers, Tests and Deletes Behind a Reason and the Password

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decisions 1–6
- Representative input: Open `설정 > 연동` as each role; register with and without every needed field; keep the saved password; choose no encryption; test with a pass and a failure; delete
- Observable expectation: Only `SYSTEM_ADMIN` sees the menu; the screen says nothing is set up and every feature still works; save needs fields, a reason and the password and sends the body shown; the password is never shown back; leaving it empty sends no `password`; `암호화 없음` removes the account fields, warns and moves the port to 25; a passed test shows `사용 가능` only after the server answers; a failed test keeps the dialog with a fixed reason; delete needs a reason and the password
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/IntegrationSettings.test.tsx`
- Test node: `설정 > 연동`
- Command: `cd console && npx vitest run src/IntegrationSettings.test.tsx`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAIL-009 — Mail Inputs Are Validated Before They Are Saved or Used

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #93, [ADR-0051](docs/adr/0051-mail-smtp-connection.md) decision 2
- Representative input: Host names and addresses, ports at and beyond the ends, sender addresses with display names, lists and line breaks, sender names, PEM text with a private key or a certificate of 20 KB, the three encryption names
- Observable expectation: Only plain hosts and addresses pass; ports are 1 to 65535; the sender is one plain address; a name holds no line break; a key or oversized or non-certificate CA is refused; an account needs encryption; the stored encryption text round-trips
- Level: unit
- Execution group: Default server tests
- Boundary: Rust unit test, no I/O
- Test file: `server/crates/api/src/mail.rs`
- Test node: `mail::tests`
- Command: `cargo test -p synapse-lab-api mail::tests`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-001 — A Pass Sends the Message and the Finished Row Keeps Only Facts

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decisions 1, 2
- Representative input: Ask for a code, look at the queue, run one pass, look again
- Observable expectation: A request returns before anything reaches the mail server; the row is `QUEUED` with a sealed message; after one pass it is `SENT`, attempts 1, the sealed message is `NULL` and `finished_at` is set; the mail server got one message with a six-digit code and the ten minutes in both languages; a second pass does nothing
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_001_a_pass_sends_the_message_and_the_finished_row_keeps_only_facts`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-002 — A Failed Try Waits Longer Each Time and a Late Message Is Dropped

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 4
- Representative input: Point the saved connection at a closed port, ask for a code, run passes while moving the clock by 29, 1, 119, 1 and 601 seconds
- Observable expectation: The row stays `QUEUED` with `connect_failed` and is not due 1 second early at 30 and 120 seconds; the fourth pass finds the code's life over and finishes the row as `FAILED` `expired` with no sealed message; nothing reached the mail server; the code itself is gone from the account screen
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_002_a_failed_try_waits_longer_each_time_and_a_late_message_is_dropped`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-003 — A Refused Recipient Fails at Once and the Account Screen Says So

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decisions 4, 7
- Representative input: Move the connection to a server that refuses every recipient, ask for a code, run passes
- Observable expectation: One pass finishes the row as `FAILED` `rejected` after one try; the account screen's `pending.delivery` is `FAILED`; later passes, even much later, try nothing
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_003_a_refused_recipient_fails_at_once_and_the_account_screen_says_so`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-004 — A Message Waits No Longer Than Its Code and Needs a Connection

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decisions 2, 4
- Representative input: Ask for a code and let 601 seconds pass; ask again and delete the mail connection before the pass
- Observable expectation: The first row is `FAILED` `expired` and nothing is sent; the second is `FAILED` `not_configured`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_004_a_message_waits_no_longer_than_its_code_and_needs_a_connection`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-005 — Sends Are Limited per Account, per Address and Overall

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 5
- Representative input: Five requests by one account a minute apart, a sixth, another account with the same address, a day later, then 500 rows of other senders
- Observable expectation: The sixth is `429 too_many_attempts` with a wait of at most a day; the other account is refused by the address limit though it asked for nothing; a day after the oldest send both may ask again; with 500 sends in the window anyone is refused
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_005_sends_are_limited_per_account_per_address_and_overall`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-006 — The Task Sends on Its Own When a Message Is Queued

- State: covered
- Purpose: rule protection, regression protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 1
- Representative input: Start the task, ask for a code, wait without running a pass
- Observable expectation: The mail server receives the message and the row becomes `SENT` without any pass being run by hand
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_006_the_task_sends_on_its_own_when_a_message_is_queued`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-007 — The Settings Screen Shows Counts and the Last Failure Only

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 8
- Representative input: Read the connection when nothing was sent, with one message waiting, after one sent and one refused, and a month later
- Observable expectation: Counts of waiting, sent and failed in 24 hours and the last fixed failure code, no address; finished rows older than 30 days are swept
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/mail_outbox.rs`
- Test node: `test_mailq_007_the_settings_screen_shows_counts_and_the_last_failure_only`
- Command: `cargo test -p synapse-lab-contract-tests --test mail_outbox`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-MAILQ-008 — The Integrations Screen Shows What the Send Queue Holds and Did

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 8
- Representative input: Open `설정 > 연동` with 2 waiting, 7 sent, 1 failed and the last failure `rejected`
- Observable expectation: `대기 2건 · 최근 24시간 성공 7건 · 실패 1건` and the last failure in words, not the code
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/IntegrationSettings.test.tsx`
- Test node: `TEST-MAILQ-008`
- Command: `cd console && npx vitest run src/IntegrationSettings.test.tsx`
- Evidence: Exit 0 — 8 passed (2026-12-18)

### TEST-MAILQ-009 — The Waits, the Retry Rule, the Limit Wait and the Mail Text Are Fixed

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decisions 3, 4, 5
- Representative input: 30, 120, 600 seconds and the last repeated; each failure kind; the wait named by a limit; the verification text; six-digit codes
- Observable expectation: Only a refused recipient is not tried again; a limit's wait is never zero and ends when the oldest counted send leaves the window; the text carries the code and the minutes in both languages; a code is always six digits
- Level: unit
- Execution group: Default server tests
- Boundary: Rust unit test, no I/O
- Test file: `server/crates/api/src/mail_outbox.rs`
- Test node: `mail_outbox::tests`
- Command: `cargo test -p synapse-lab-api mail_outbox::tests && cargo test -p synapse-lab-crypto six_digit`
- Evidence: Exit 0 — 4 passed (2026-12-18) and 1 passed (crypto)

### TEST-VERIFY-001 — Asking Needs Usable Mail, an Address and an Unproven One

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 7
- Representative input: Ask without a mail connection, as the bootstrapped administrator with no address, as a user with one, twice in a row, and a minute later
- Observable expectation: `409 mail_unavailable`, `409 email_not_registered`; `202` with a wait of 60 seconds before anything is sent, `pending.delivery` `QUEUED` then `SENT` after a pass; the second request at once is `429` and after 61 seconds `202`
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/email_verification.rs`
- Test node: `test_verify_001_asking_needs_usable_mail_an_address_and_an_unproven_one`
- Command: `cargo test -p synapse-lab-contract-tests --test email_verification`
- Evidence: Exit 0 — 6 passed (2026-12-18)

### TEST-VERIFY-002 — The Mailed Code Verifies the Address Once

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decisions 3, 6, 7
- Representative input: Enter the mailed code with spaces around it, enter it again, ask again, enter it as another account, read the audit
- Observable expectation: The account is `verified`, with no pending code; the second entry, another account's entry and a new request are refused (`verification_code_invalid`, `email_already_verified`); the audit holds the request, the verification and the two failures by name and result
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/email_verification.rs`
- Test node: `test_verify_002_the_mailed_code_verifies_the_address_once`
- Command: `cargo test -p synapse-lab-contract-tests --test email_verification`
- Evidence: Exit 0 — 6 passed (2026-12-18)

### TEST-VERIFY-003 — Five Wrong Tries Delete the Code

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 3
- Representative input: Not six digits, then four and a fifth wrong code, then the right one, then a new code after a minute
- Observable expectation: Malformed input is `400 validation_error` and not a try; the wrong tries say 4, 3, 2, 1 left and the fifth has no count; the right code no longer works; a new code verifies
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/email_verification.rs`
- Test node: `test_verify_003_five_wrong_tries_delete_the_code`
- Command: `cargo test -p synapse-lab-contract-tests --test email_verification`
- Evidence: Exit 0 — 6 passed (2026-12-18)

### TEST-VERIFY-004 — A Code Lasts Ten Minutes and a New One Replaces It

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 3
- Representative input: Two requests a minute apart, enter the first code, wait ten minutes and enter the second
- Observable expectation: Only the latest code is alive; the first is refused; the second is refused after its ten minutes and leaves nothing pending
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/email_verification.rs`
- Test node: `test_verify_004_a_code_lasts_ten_minutes_and_a_new_one_replaces_it`
- Command: `cargo test -p synapse-lab-contract-tests --test email_verification`
- Evidence: Exit 0 — 6 passed (2026-12-18)

### TEST-VERIFY-005 — Changing the Address Drops the Mark and Any Waiting Code

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 6
- Representative input: Change the address by the holder (same letters in another case, then a new address), with a message still queued, and by an administrator
- Observable expectation: Another case keeps the mark; a new address is unproven and the next code goes to it; a queued message to the old address is finished as `account_changed` and never sent; an administrator's change drops the mark the same way
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/email_verification.rs`
- Test node: `test_verify_005_changing_the_address_drops_the_mark_and_any_waiting_code`
- Command: `cargo test -p synapse-lab-contract-tests --test email_verification`
- Evidence: Exit 0 — 6 passed (2026-12-18)

### TEST-VERIFY-006 — Neither the Address nor the Code Is Kept in the Clear

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decisions 2, 3, 6
- Representative input: Queue a code, read the row, send it, verify, and read every table that holds facts
- Observable expectation: The queued message is sealed; afterwards the message is `NULL`; no queue, code, mark or audit text holds the address, its domain or the code; the mark is a 64-digit hexadecimal hash
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir, local fake SMTP server
- Test file: `tests/contract/tests/email_verification.rs`
- Test node: `test_verify_006_neither_the_address_nor_the_code_is_kept_in_the_clear`
- Command: `cargo test -p synapse-lab-contract-tests --test email_verification`
- Evidence: Exit 0 — 6 passed (2026-12-18)

### TEST-VERIFY-007 — The Account Page Shows the State of the Address and Offers the Button Only When It Can Work

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 7
- Representative input: Open the account page with the address unverified and mail usable, unverified without mail, and verified
- Observable expectation: `인증 안 됨` with `인증하기` only when mail is usable; `인증됨` with no button when verified
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/EmailVerification.test.tsx`
- Test node: `TEST-VERIFY-007`
- Command: `cd console && npx vitest run src/EmailVerification.test.tsx`
- Evidence: Exit 0 — 4 passed (2026-12-18)

### TEST-VERIFY-008 — The Dialog Asks for a Code, Tells Only What the Server Says and Closes Once It Verified

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 7
- Representative input: Open the dialog, ask for a code, type letters and too few digits, a wrong code, then the right one
- Observable expectation: No code box before a code is asked for; the status says queued, not sent; only six digits are kept; a wrong code says how many tries are left and empties the box; the dialog closes only after the server verified and the page shows `인증됨`
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/EmailVerification.test.tsx`
- Test node: `TEST-VERIFY-008`
- Command: `cd console && npx vitest run src/EmailVerification.test.tsx`
- Evidence: Exit 0 — 4 passed (2026-12-18)

### TEST-VERIFY-009 — The Dialog Follows the Delivery of the Code and Says When It Could Not Be Sent

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 7
- Representative input: The server moves the code from queued to sent, the wait of a minute passes, then the next code fails
- Observable expectation: The status follows the server's word each few seconds; sending again is possible after the wait; a failed code shows no code box
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom, fake timers
- Test file: `console/src/EmailVerification.test.tsx`
- Test node: `TEST-VERIFY-009`
- Command: `cd console && npx vitest run src/EmailVerification.test.tsx`
- Evidence: Exit 0 — 4 passed (2026-12-18)

### TEST-VERIFY-010 — A Refused Request Is Reported as a Failure and Nothing Else Is Sent

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #93, [ADR-0054](docs/adr/0054-mail-queue-and-email-verification.md) decision 7
- Representative input: The server refuses the request with `409 mail_unavailable`
- Observable expectation: A failure with the request's title and the reason is shown; no code box appears; the dialog closes without any confirm call
- Level: unit
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/EmailVerification.test.tsx`
- Test node: `TEST-VERIFY-010`
- Command: `cd console && npx vitest run src/EmailVerification.test.tsx`
- Evidence: Exit 0 — 4 passed (2026-12-18)

### TEST-ENTRY-001 — Signup Is Counted Per Address and Opens Again With Time

- State: covered
- Purpose: rule protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decisions 3, 5 and 6
- Representative input: Signups from one address up to the limit and past it, another address, the wait the answer names, the clock moved to just before and at that wait
- Observable expectation: The call past the limit is `429 too_many_attempts` with `Retry-After` between 1 second and the window; another address is not affected; one second early it is still refused and at the stated wait it is accepted
- Level: contract
- Execution group: Provider contract tests
- Boundary: In-process server over HTTP, manual clock
- Test file: `tests/contract/tests/entry_limits.rs`
- Test node: `test_entry_001_signup_is_counted_per_address_and_opens_again_with_time`
- Command: `cargo test -p synapse-lab-contract-tests --test entry_limits`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-ENTRY-002 — A Forged Forwarding Header Buys No New Allowance

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decision 1
- Representative input: Signups whose `X-Forwarded-For` changes every call, while no proxy is trusted; the chain rules (right-to-left, networks, IPv6 /64, unreadable chain, no peer) as unit cases
- Observable expectation: The one real peer is counted and the limit holds; entries a client wrote left of the trusted proxies are never used; an unreadable chain keeps the proxy's address; an IPv6 address counts as its /64
- Level: unit, contract
- Execution group: Default server tests, Provider contract tests
- Boundary: Pure functions and an in-process server
- Test file: `server/crates/api/src/client_ip.rs`, `tests/contract/tests/entry_limits.rs`
- Test node: `client_ip::tests`, `test_entry_002_a_forged_forwarding_header_does_not_buy_a_new_allowance`
- Command: `cargo test -p synapse-lab-api client_ip::tests`, `cargo test -p synapse-lab-contract-tests --test entry_limits`
- Evidence: Exit 0 — 11 unit and 7 contract passed (2026-12-18)

### TEST-ENTRY-003 — The Answer Does Not Tell Whether a Login ID Exists

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decision 5
- Representative input: Signups for an approved account's ID and for an ID that is not an account, from different addresses past the per-ID limit; the same ID in upper case with spaces
- Observable expectation: The refusal has the same status, code, message and details for both; the ID is counted trimmed and lower-cased
- Level: contract
- Execution group: Provider contract tests
- Boundary: In-process server over HTTP
- Test file: `tests/contract/tests/entry_limits.rs`
- Test node: `test_entry_003_the_answer_does_not_tell_whether_the_login_id_exists`
- Command: `cargo test -p synapse-lab-contract-tests --test entry_limits`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-ENTRY-004 — The Overall Limit Is Audited Once Per Window Without Values

- State: covered
- Purpose: rule protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decision 8
- Representative input: Signups past the overall limit from many addresses, then after the window another trip
- Observable expectation: One `entry.limit_reached` entry (`DENIED`, entrance name, scope `all`) however many calls were refused, a second one after the window; it holds no login ID and no address
- Level: contract
- Execution group: Provider contract tests
- Boundary: In-process server over HTTP, audit table
- Test file: `tests/contract/tests/entry_limits.rs`
- Test node: `test_entry_004_the_limit_over_all_callers_is_audited_once_without_values`
- Command: `cargo test -p synapse-lab-contract-tests --test entry_limits`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-ENTRY-005 — Sign-Ins Count Failures Only and Refuse Before the Password Is Checked

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decisions 4 and 5
- Representative input: Many correct sign-ins, then wrong passwords for a real and an unknown ID, then the right password, from the limited address and from another, on the app and on the console; the clock moved past the window
- Observable expectation: Correct sign-ins use nothing; wrong passwords count whether or not the ID exists; the limited address gets `429` even with the right password; another address signs in at once, so the account is not locked; the address works again after the window
- Level: contract
- Execution group: Provider contract tests
- Boundary: In-process server over HTTP, manual clock
- Test file: `tests/contract/tests/entry_limits.rs`
- Test node: `test_entry_005_sign_ins_count_failures_only_and_refuse_before_checking_the_password`
- Command: `cargo test -p synapse-lab-contract-tests --test entry_limits`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-ENTRY-006 — Resubmission Has Its Own Limits and Counts Apart From Signup

- State: covered
- Purpose: rule protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decision 3
- Representative input: Resubmissions past the per-address limit, then a signup from the same address
- Observable expectation: The call past the limit is `429`; the signup of the same address still has its own allowance
- Level: contract
- Execution group: Provider contract tests
- Boundary: In-process server over HTTP
- Test file: `tests/contract/tests/entry_limits.rs`
- Test node: `test_entry_006_resubmission_has_its_own_limits`
- Command: `cargo test -p synapse-lab-contract-tests --test entry_limits`
- Evidence: Exit 0 — 7 passed (2026-12-18)

### TEST-ENTRY-007 — Server Information Shows How Addresses Are Read

- State: covered
- Purpose: rule protection
- Source: issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md) decision 2
- Representative input: The status API with the default list, then with no trusted proxy after a request carried a forwarding header; the console page with each
- Observable expectation: The list is shown (loopback by default; "connecting address only" when empty); the note about an ignored header appears only once one was seen; the sliding window, key cap, sweep and disabled switch hold (unit)
- Level: unit, contract, unit (console)
- Execution group: Default server tests, Provider contract tests, Consumer contract tests
- Boundary: Rust unit tests, in-process server, jsdom
- Test file: `server/crates/api/src/entry_limit.rs`, `tests/contract/tests/entry_limits.rs`, `console/src/ServerInfo.test.tsx`
- Test node: `entry_limit::tests`, `test_entry_007_server_info_shows_how_addresses_are_read`, `Server information (issue #64)`
- Command: `cargo test -p synapse-lab-api entry_limit::tests`, `cargo test -p synapse-lab-contract-tests --test entry_limits`, `npm --prefix console test -- --run ServerInfo`
- Evidence: Exit 0 — 9 unit, 7 contract and 7 console passed (2026-12-18). The shipped binary's address handling (peer address, loopback proxy trusted) is also checked over real HTTP by simulator scenario `S20`: the sixth signup from one simulated PC is `429` with `Retry-After`, another PC is accepted (whole suite: 29 scenarios passed, 2026-12-18)

### TEST-ENTRY-008 — Recovery Requests Are Counted Per Address, Per ID or Name and Overall Whether or Not the Account Exists

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #97, issue #83, [ADR-0052](docs/adr/0052-open-entrance-limits.md), [ADR-0049](docs/adr/0049-app-number-matching-second-factor.md) decision 7
- Representative input: Password recovery from one address for an unknown and a real login ID until the limit; the same login ID in three spellings from other addresses; login-ID recovery by name until the per-name and the overall limit
- Observable expectation: 5 per hour per address, 3 per day per login ID (or name) and 200 per day overall; the refusal is the same `429 too_many_attempts` with the same message for an unknown and a real ID and is made before any lookup (no real challenge is made for it); another address and another ID are unaffected; case and end spaces never make a new ID; the overall limit is audited once per window as `entry.limit_reached` with `{"scope":"all"}` and no value
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, manual clock, `X-Forwarded-For` from a trusted loopback peer
- Test file: `tests/contract/tests/two_factor_recovery.rs`
- Test node: `test_entry_008_recovery_is_counted_per_address_and_per_id_whether_or_not_it_exists`, `test_entry_008_the_login_id_entrance_counts_names_and_audits_the_overall_limit_once`
- Command: `cargo test -p synapse-lab-contract-tests --test two_factor_recovery test_entry_008`
- Evidence: Exit 0 — 2 passed (2026-12-18). The confirm endpoints have no limit of their own (the secret is 256 bits and a challenge lives two minutes); the first answer is not given an `Idempotency-Key`, so a retried request is counted again

### TEST-RCV-001 — A Request to an Administrator Gets One Answer and Is Filed Only for a Usable Account

- State: covered
- Purpose: rule protection, specialized protection
- Source: issue #83, [ADR-0044](docs/adr/0044-open-account-pages-and-recovery.md) decision 6, [ADR-0053](docs/adr/0053-admin-mediated-recovery-request.md) decisions 2–4 and 7
- Representative input: Ask for a password with a real account, an unknown login ID, a wrong name, a different case of the name and an administrator's account; ask again for the same account, and for the login ID of it; ask for a login ID by a name two people share, with and without a department, with a wrong department; send an empty login ID and an unreadable body
- Observable expectation: Every well-formed request is `202 {"received": true}` and nothing else; only the real account gets one request, and a second request or one of the other kind files nothing; a login ID request needs exactly one match, and the department narrows it; the login ID matches whatever its case; malformed input is `400` with the field and an unreadable body is not echoed; the audit row `user.recovery_requested` has no actor, names the account as target and holds no typed value
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, SQLite tempdir
- Test file: `tests/contract/tests/recovery_request.rs`
- Test node: `test_rcv_001_every_input_gets_the_same_answer_and_only_a_match_files_a_request`, `test_rcv_001_one_request_waits_per_account_and_the_audit_row_holds_no_value`, `test_rcv_002_a_login_id_request_needs_exactly_one_match_and_the_department_narrows_it`
- Command: `cargo test -p synapse-lab-contract-tests --test recovery_request`
- Evidence: Exit 0 — 9 passed with the rest of this file (2026-12-18). The request is filed after the answer, so the tests wait for it; that the answer's time does not depend on a match is by construction (the lookup result is handed to a separate task) and is not measured

### TEST-RCV-003 — Approving Resets the Password or Shows the Login ID Once, to the Approver

- State: covered
- Purpose: critical path, rule protection
- Source: issue #83, [ADR-0053](docs/adr/0053-admin-mediated-recovery-request.md) decisions 6 and 7
- Representative input: Approve a password request without and with a recent re-authentication, then sign in with the old and the temporary password and read the account's own session; approve again; approve a login ID request; read the audit log
- Observable expectation: Approval needs a recent re-authentication (`403 reauth_required`); it answers `200 {kind, temporaryPassword, expiresAt}` with `Cache-Control: no-store`; the old password is `401`, the temporary one `403 password_change_required` and the account's app session ends; the request leaves the queue and a second approval is `409 recovery_request_closed`; a new request can then be filed; a login ID approval returns the ID and changes nothing; the temporary password and the login ID are in no audit row, which hold only `{kind, requestId, reason}` and `via: recovery_request` on the ordinary `user.password_reset`
- Level: contract, e2e
- Execution group: Provider contract tests, Linked-client simulator
- Boundary: Real HTTP server, linked-client simulator against the built binary
- Test file: `tests/contract/tests/recovery_request.rs`, `tools/linked-client-sim/src/scenarios.mjs` (`S22`)
- Test node: `test_rcv_003_*`, `S22`
- Command: `cargo test -p synapse-lab-contract-tests --test recovery_request`, `node tools/linked-client-sim/bin/sim.mjs scenarios --only S22`
- Evidence: Exit 0 — 2 contract tests passed and `S22` passed against the built binary (2026-12-18)

### TEST-RCV-004 — Rejecting Needs a Reason, and Only System and User Administrators Decide

- State: covered
- Purpose: rule protection
- Source: issue #83, [ADR-0053](docs/adr/0053-admin-mediated-recovery-request.md) decisions 5 and 6, [ADR-0009](docs/adr/0009-deputy-approvers.md)
- Representative input: Reject without a reason, with a stale version and with a reason; read the account's flow and the history list; read the queue, the summary and the list as an ordinary account and with an app token; make the account an administrator after it asked and approve; run the deputy probe over every administrator endpoint
- Observable expectation: No reason is `400 validation_error`; a stale version is `409 version_conflict`; a rejection changes nothing about the account; the flow shows the request (no actor) and its rejection, the history list only the rejection with its reason; the queue holds a `RECOVERY` entry and the summary `pendingRecoveryRequests` for an administrator; an ordinary account gets `403`, an app token `401`, and a user deputy is refused every recovery endpoint by the sweep of `TEST-DEL-002`; a request of an account that became an administrator leaves the queue and cannot be approved (`409 recovery_request_closed`)
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server
- Test file: `tests/contract/tests/recovery_request.rs`, `tests/contract/tests/delegate_approval.rs`
- Test node: `test_rcv_004_*`, the sweep over `admin_operations()` (`TEST-DEL-002`)
- Command: `cargo test -p synapse-lab-contract-tests --test recovery_request --test delegate_approval`
- Evidence: Exit 0 (2026-12-18). Not covered by a test: a group leader's or deputy approver's request (`accountIsProtected`) decided by a user administrator (the rule is the direct reset's `require_may_modify_tx`)

### TEST-RCV-005 — The Fallback Has Limits of Its Own and Counts Unknown IDs Too

- State: covered
- Purpose: rule protection
- Source: issue #83, issue #97, [ADR-0052](docs/adr/0052-open-entrance-limits.md), [ADR-0053](docs/adr/0053-admin-mediated-recovery-request.md) decision 1
- Representative input: Ask for a password from one address for an unknown and a real login ID until the limit, then from another address
- Observable expectation: The third request is `429 too_many_attempts` with the same message for an unknown and a real login ID, another address is unaffected, and the limit is independent of the number-match entrance's counts
- Level: contract
- Execution group: Provider contract tests
- Boundary: Real HTTP server, `X-Forwarded-For` from a trusted loopback peer
- Test file: `tests/contract/tests/recovery_request.rs`
- Test node: `test_rcv_005_the_fallback_has_its_own_limits_and_counts_unknown_ids_too`
- Command: `cargo test -p synapse-lab-contract-tests --test recovery_request test_rcv_005`
- Evidence: Exit 0 — passed (2026-12-18). The per-ID and overall scopes use the same code as `TEST-ENTRY-008` and are not repeated

### TEST-RCV-006 — The Console Shows the Request, Hands the Result Over Once, and the Open Page Only Says Received

- State: covered
- Purpose: rule protection, critical path
- Source: issue #83, [ADR-0053](docs/adr/0053-admin-mediated-recovery-request.md), [ADR-0044](docs/adr/0044-open-account-pages-and-recovery.md) decision 6
- Representative input: Open the approval queue with a password and a login ID request; approve after the password, reject with and without a reason; open the request of one's own account and of a group leader as a user administrator; on the recovery pages ask an administrator with and without the app method, and hit the limit
- Observable expectation: The row reads `찾기 요청` with what was asked for, a name with markup is plain text, the detail tells the decider to confirm the person outside the system, and the rail counts it; approving needs the password again and the temporary password or login ID appears in a dialog once, the list refreshing when it is closed; rejecting needs a reason; one's own request and a protected account's request for a user administrator are disabled with the reason; the open page sends the request, never starts the number match for it, shows only "received" without any hint of a match and offers the request beside the number match; a `429` shows the wait and stays on the form
- Level: unit (console)
- Execution group: Consumer contract tests
- Boundary: jsdom
- Test file: `console/src/RecoveryRequest.test.tsx`, `console/src/Signup.test.tsx`
- Test node: `찾기 요청 in 사용자 결재`, `Recovery pages (ADR-0044, ADR-0049)`
- Command: `npm --prefix console test -- --run RecoveryRequest Signup`
- Evidence: Exit 0 — 5 and 29 tests passed (2026-12-18); the whole console suite (364) passed, and `npm run build` and `check:csp` passed

### TEST-MIG-020 — Upgrade Replaces Only the Untouched Built-In Terms With the Default Terms

- State: covered
- Purpose: rule protection, migration safety
- Source: issue #104, `server/crates/storage/migrations/0030_default_terms.sql`, [ADR-0048](docs/adr/0048-default-terms.md)
- Representative input: A database before migration 0030 with the built-in terms in force: without agreements, with one, with a changed text, and with the name `2026-12-17-v1` already taken
- Observable expectation: Without agreements the default terms are the only version (`seq` 1, in force); with one the built-in terms are retired and the default terms take `seq` 2; a changed text stays in force; a taken name changes nothing and the server starts. The default text forbids copying and redistribution and fits 10,000 characters
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_default_terms.rs`
- Test node: `test_mig_020_upgrade_replaces_only_untouched_built_in_terms`
- Command: `cargo test -p synapse-lab-storage --test upgrade_default_terms`
- Evidence: Exit 0 — passed; full workspace passed (2026-12-17)

### TEST-MIG-021 — Upgrade Indexes the Audit Log by Target and by Actor

- State: covered
- Purpose: migration safety, regression protection (lookups that read the whole, never-deleted log)
- Source: issue #109, `server/crates/storage/migrations/0033_audit_log_indexes.sql`, [ADR-0008](docs/adr/0008-retention-and-decision-history-deletion.md)
- Representative input: A database before migration 0033 with one audit entry; the query plans of a decision flow's lookup by target and of the activity list by actor
- Observable expectation: The entry survives; both lookups search their index and need no separate sort
- Level: integration
- Execution group: Default server tests
- Boundary: Real migrations on a file SQLite database
- Test file: `server/crates/storage/tests/upgrade_audit_log_indexes.rs`
- Test node: `test_mig_021_upgrade_indexes_the_audit_log_by_target_and_actor`
- Command: `cargo test -p synapse-lab-storage --test upgrade_audit_log_indexes`
- Evidence: Exit 0 (2026-12-18)

## 5. Manual Verification Exits

Use only when automation is genuinely unavailable.

| Source | Why automation is unavailable | Manual steps | Passing evidence | Owner |
|---|---|---|---|---|
| `docs/architecture.md` §9 Stage 0 (agent session-scoped skill loading) | Requires validating real third-party agent CLIs (Claude, Codex, Gemini) against session-scoped skill directories on developer PCs | Test each target agent with a temporary session-only skill directory and verify cleanup on exit/crash | TODO: recorded validation note before Stage 2 | Linked-edition / architecture owner |
| `docs/user-approval.md` §12 #3, #4, #10, #11 | Server-linked desktop edition does not exist yet in this repo | Execute integrated acceptance tests once linked edition implements `/v1/synapse-lab/*` gate & decryption | TODO: linked-edition Stage 5 integration report | Linked-edition owner |
| `docs/architecture.md` §9 Stage 5 (clean-host install and restore) | The automated rehearsals (`TEST-BAK-001`, `TEST-PKG-003`) run the binary, not `install.sh`, systemd hardening, nginx, or the container image | On a clean Linux host: `./install.sh`, create admin, start, `backup`; on a second clean host `./install.sh --no-init`, bring back the key, `restore`, start, sign in, open a skill; build and run the `Dockerfile` image the same way | TODO: Stage 5 rehearsal log | Server owner |

## 6. Current Gaps and Actions

| Priority | TEST-ID or asset | Gap | Next action | State |
|---|---|---|---|---|
| P1 | Request body rejections | Malformed JSON returns the `axum` plain-text rejection instead of `{code, message}` | Add a shared JSON extractor mapped to `ApiError` | missing |
| P1 | Master key rotation | The key file format holds several `kid`s, but no command re-wraps stored keys or registers a new active key | Add a rotation command before first key change | missing |
| P1 | App number-match second factor (issue #94, ADR-0049) | Device, challenge core, client API, administrator switch and reset, device required for sign-in with its reset request and switch (ADR-0050), console screens and simulator are done (`TEST-2FA-001`–`005`, `009`, `011`–`017` covered; `008` and `010` in progress). Open recovery (`TEST-2FA-006`, `007`) waits for issue #97, `profile_change` for issue #82, and the real client is separate | Implement the open recovery endpoints with issue #97 and the `profile_change` issue with issue #82, writing each test first | in progress |
| P1 | Mail and SMS connections (issue #93, ADR-0051, ADR-0054) | The SMTP connection screen and API (`TEST-MAIL-001`–`009`), the send queue and task (`TEST-MAILQ-001`–`009`) and the email proof (`TEST-VERIFY-001`–`010`) are covered against a plain local fake server only; TLS and STARTTLS handshakes, a private CA and a real account have not been run against a real server. The recovery code step and the SMS connection are not built | Rehearse one real server of each encryption kind in the release rehearsal; build the recovery code step on the verified mark, and SMS in its own ADR | in progress |
| P1 | Open-entrance limits (issue #97, ADR-0052) | The counts are covered with the manual clock and over real HTTP for signup (`S20`). The recovery request limits are set and tested (`TEST-ENTRY-008`); there is no per-account console lock by decision, so a distributed guess against one administrator is slowed only by Argon2id and the password policy; nginx/Docker with `SYNAPSE_LAB_TRUSTED_PROXIES` set has not been run on a real host | Check a real proxy in the release rehearsal | in progress |
| P2 | Deleted skill ciphertext | Skill deletion (owner, admin, user disposal) marks rows deleted but keeps ciphertext until the background cleanup in `docs/architecture.md` §5 exists | Implement the cleanup job, or remove blobs on skill deletion as artifacts do | missing |
| P2 | Admin console artifact management | `docs/architecture.md` §8 defers artifact list/delete/retention screens to a later release | Plan with the console roadmap | missing |
| P1 | `packaging/install.sh`, `synapse-lab-console.service`, `packaging/Dockerfile` | Written and syntax-checked only; never executed (no Linux/systemd or Docker on the development machine) | Run the clean-host rehearsal in §5 and record the log | missing |
| P2 | `TEST-UI-001` | Server-side embedding, CSP header and cache headers are tested; only the sign-in, user approval and decision history screens have been loaded in headless Chrome against a debug build (2026-12-03, no console errors), not the packaged binary or the other screens | Open `/console/` from the packaged binary in a browser and confirm no CSP violations in the console log | in progress |
| P2 | Client IP behind the proxy | `X-Forwarded-For` is not read, so audit logs have no client IP; the packaged nginx example sets the header already | Implement trusted-proxy handling from `docs/architecture.md` §5 | missing |
| P2 | Per-user download view | Downloads are audited (`skill.download`, `artifact.download`) but the console shows no per-user summary, so spotting a user to block means reading the audit log | Add a per-user download count and recent list to the user detail | missing |
| P2 | Background cleanup (GC) | Only rejected and unprocessed signups, rejected or withdrawn skill versions and deletion requests, and expired notifications are cleaned up (`TEST-RET-002`, `TEST-RET-005`, `TEST-RET-007`, `TEST-NTF-006`). Expired uploads, idempotency keys, tokens, and unreferenced ciphertext are never removed; backups skip ciphertext already gone only for deleted records | Implement the jobs listed in `docs/architecture.md` §5 | missing |
| P2 | Admin console system menu | `docs/architecture.md` §8 lists backup status; `/admin/api/system/status` has none | Record the last backup in the database and expose it through the contract | missing |

## 7. Maintenance Triggers

- Test directories, configuration, CI, or standard entry points change: rescan the affected area.
- A requirement, business rule, risk, or bug is added: create or link a TEST-ID.
- A major feature, interface, or security boundary changes: rescan the affected critical path.
- `contract/openapi.json` or Orca bundle fixtures change: revalidate the contract, regenerate console TS types, and rerun consumer, provider, and integration tests.
- Before each stage (0–6) delivery: reconcile TEST-IDs and evidence touched by the stage.
