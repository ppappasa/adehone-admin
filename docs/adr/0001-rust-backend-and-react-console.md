# ADR-0001: Use Rust (axum + SQLite WAL) backend and embedded React + Vite admin console

**Date**: 2026-12-01
**Status**: accepted
**Deciders**: adehone-admin design (`docs/architecture.md` §4.1–§4.4, D13)

## Context

`adehone-admin` is deployed on customer intranets as an on-premises server for a single organization. It requires low operational overhead (ideally a single binary without external runtimes), safe handling of cryptographic keys in memory, strict intranet CSP without external CDNs, and an internal-only admin web console.

## Decision

We build the backend in Rust (`axum` + `tokio` + `sqlx`) with SQLite (WAL mode) as the Phase 1 database behind a repository abstraction for future PostgreSQL support. We build the admin console with React 19 + TypeScript + Vite + Tailwind CSS 4 and embed the static build directly inside the Rust binary.

## Alternatives Considered

### Alternative 1: Java (Spring Boot) backend
- **Pros**: Mature Spring Security (auth/session/CSRF/RBAC), SAML/LDAP ecosystem, strong Oracle/Tibero support, native UTF-16 string ordering.
- **Cons**: Requires JVM runtime or bundled JRE, higher memory footprint, GC makes deterministic secret key zeroization difficult.
- **Why not**: Rust satisfies all Phase 1 requirements as the first-choice candidate. Revisit Java before Stage 1 only if D13 triggers (customer JVM standard, Oracle/Tibero, SAML, or lack of Rust maintainers).

### Alternative 2: Next.js frontend
- **Pros**: Full-stack framework conventions and built-in routing/SSR.
- **Cons**: Requires a separate Node.js server for full features; `output: 'export'` breaks dynamic routes like `/users/{id}`, lacks header/redirect controls, and complicates strict CSP without experimental SRI.
- **Why not**: The admin console is an authenticated internal SPA with no SEO or SSR need; static React + Vite served by Rust avoids all static-export limitations.

## Consequences

### Positive
- Single-binary deployment with minimal memory footprint and no JVM/Node.js runtime dependency.
- Explicit key zeroization (`zeroize`) and compile-time safety across domain/crypto/archive crates.
- Rust directly enforces response headers, CSP (`script-src 'self'`), and SPA routing.

### Negative
- Authentication, session rotation, CSRF, and RBAC must be implemented and tested manually rather than inherited from Spring Security.
- SQLite single-writer semantics require careful write discipline (e.g., throttling `devices.last_seen_at` updates on 1-minute heartbeats).
- UTF-16 file path sorting for Orca skill bundles must be implemented explicitly in Rust.

### Risks
- Security regressions in hand-built auth/RBAC/CSRF — mitigated via `.claude/skills/be-security-custom/SKILL.md`, comprehensive negative tests in `TESTS.md`, and `cargo audit`.
- Phase 1 to PostgreSQL migration friction — mitigated by keeping SQL portable inside `crates/storage`.
