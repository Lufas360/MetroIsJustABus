# Implementation Plan: Auth, Roles and Device Keys

**Branch**: `002-auth-roles-devices` | **Date**: 2026-11-04 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/002-auth-roles-devices/spec.md`

**Status**: Draft. Not approved. The Plan box in `docs/team-plan.md` is ticked only after
every affected owner (below) approves, and U2 is delivered when
`crates/contracts/src/auth.rs` matching [identity-contract.md](contracts/identity-contract.md)
is merged.

## Summary

Accounts with Argon2id passwords and short-lived HS256 session tokens, four roles, and
per-device API keys, all owned by `core-api`. Every route is declared in one access table, and
the router is built only from it, so an endpoint without a rule cannot exist (AUTH-008). Other
services verify sessions by signature alone and device keys through an internal core endpoint
with a 120 s cache. The contract (roles, claims, headers, errors, verify endpoint,
security events) is published in `crates/contracts`; verification code in `crates/platform`
so notifications and the gateway reuse it. Decisions and alternatives are in
[research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024; TypeScript for the
web mirror of the types (done in 009b)

**Primary Dependencies**: existing `axum`, `sqlx`, `tokio`, `serde`, `uuid`, `chrono`,
`tracing`. New, versions pinned when added and checked by `cargo build --locked` in CI:
an Argon2 implementation, a JWT implementation with HS256, `sha2` (SHA-256), and `rand`
(OS randomness). Crypto crates go in `platform` and `core-api`, never in `contracts`.

**Storage**: PostgreSQL, `core` database, migration `0003_accounts_and_devices.sql`
([data-model.md](data-model.md)); no new store

**Testing**: `cargo test` for pure logic; `tests/test_services.py` for process-level
401 and fail-closed checks; database-backed tests for races and the access matrix (CI
approach is a reviewer decision, research R11); contract tests on both sides of the identity
contract

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend plus web SPA (existing workspace)

**Performance Goals**: sign-in and verification must not push validations past NFR-12
(95% within 1 s). Per-request account lookup is a primary-key read; device verification is
one indexed read on the hash. Not measured yet.

**Constraints**: services start without the database (NFR-10); protected routes fail closed;
no secret in logs or responses; contract changes need every affected owner (constitution III)

**Scale/Scope**: 100 passengers, 35 buses plus validators (NFR-12); one `core-api` instance
(the in-memory rate limiter relies on it)

## Constitution Check (constitution 1.1.1)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Notifications and the gateway verify locally (signature) or via an HTTP endpoint with a bounded cache; none needs the core to start or any shared schema | Pass |
| II. Traceability, honest status | Every AUTH requirement cites FR-42, 43, 40 or 17; seeded identities are labelled dev-only; nothing is claimed as production-ready | Pass |
| III. Contract-first | Contract written before code in `contracts/`; will be published in `crates/contracts` with tests on both sides; services use `crates/platform`; unimplemented routes keep `501` | Pass |
| IV. Failure-aware correctness | Concurrency (registration, last admin, revoke race), duplicates (idempotent revoke and disable), timeouts and core outage (cache window), recovery and fail-closed are specified with tests | Pass |
| V. Verified AI development | `ai-log.csv` row with real checks per PR; no secrets in logs by design (SC-007) | Pass |
| Delivery: secrets not committed | **Tension**: dev default secrets and seeded passwords are committed in Compose and in code | Justified below |

*Re-check after design (this section, 2026-11-04)*: no new violations. The one tension is
in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/002-auth-roles-devices/
├── spec.md
├── plan.md                      # this file
├── research.md                  # decisions R1..R11
├── data-model.md                # accounts, devices, device_keys
├── quickstart.md                # validation scenarios
├── checklists/requirements.md
└── contracts/
    ├── identity-contract.md     # roles, token, device key, errors, verify, events
    ├── access-matrix.md         # allowed callers per route (AUTH-008)
    └── http-api.md              # request and response bodies
```

`tasks.md` is produced by `/speckit-tasks`.

### Source code (repository root)

```text
crates/contracts/src/auth.rs          # NEW: Role, DeviceType, SessionClaims, Access,
                                      #   Principal, DTOs, error codes, header constants,
                                      #   SecurityEvent; AUTH_CONTRACT_VERSION = 1
crates/contracts/src/lib.rs           # add `pub mod auth;`
crates/platform/src/auth/             # NEW (module dir): SessionVerifier, device-key client with 120 s
                                      #   cache, Principal extractor, authorization layer
services/core-api/migrations/0003_accounts_and_devices.sql   # NEW
services/core-api/src/access.rs       # NEW: route table (single source) and router builder
services/core-api/src/accounts.rs     # NEW: register, login, me, password, staff admin
services/core-api/src/devices.rs      # NEW: devices, keys, verify endpoint
services/core-api/src/passwords.rs    # NEW: Argon2id, rules, dummy-hash path
services/core-api/src/ratelimit.rs    # NEW: sliding window limiter
services/core-api/src/bootstrap.rs    # NEW: seed, first admin, production guard
services/core-api/src/security_events.rs # NEW: SecurityEventSink (log sink for now)
services/core-api/src/routes.rs       # CHANGE: replaced by access.rs table; handlers move
compose.yaml                          # CHANGE: AUTH_* and SEED_DEV_IDENTITIES for core-api,
                                      #   AUTH_SESSION_SECRET for notifications
web/nginx.conf                        # CHANGE: overwrite X-Forwarded-For with $remote_addr
docs/adr/0003-authentication.md       # NEW: records R1, R4, R5 (token, verification model)
docs/evidence/ai-log.csv              # ROW per PR
tests/test_services.py                # CHANGE: 401 and fail-closed process tests
```

**Not changed by 002** (done by the owners of those features, against this contract):
`telemetry-gateway` switches from `DEVICE_KEYS` to the verify endpoint (003, Luís);
notifications adds the session layer (008, Ivo); web login, token storage and types
(009b, André); validator and admin pages (007 UI and 010, Luís).

**Structure Decision**: add modules to the existing `core-api`, shared verification to the
existing `platform`, types to the existing `contracts`. No new crate or service.

## Delivery order

1. **Contract first** (unblocks everyone): `crates/contracts/src/auth.rs` plus its tests, and
   the access matrix. This is U2. It needs no database and is reviewable on its own.
2. `crates/platform/src/auth/` verifier and layer (consumers can build against it).
3. Migration, passwords, accounts, rate limiting, access table, devices and verify, bootstrap
   and seeds. This is U5 when seeds land.
4. ADR 0003, Compose and nginx changes, tests, evidence row.

Items 1 and 2 may be reviewed and merged before 3, as stacked branches.

## Approvals needed (Plan gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Simão | whole contract, access matrix for network and telemetry routes | co-owns `core-api`, consumes sessions |
| Luís | verify endpoint, device key header, 120 s cache, dev seeds | gateway (003), validator UI, admin console, CI/Compose changes |
| Ivo | session verification in `platform`, `AUTH_SESSION_SECRET` for notifications | notifications (008), payment-mock exposure |
| André | token transport and storage, error values, route shapes | passenger web (009b) |

Decided by the feature owner: HS256 shared secret (R1; reviewers may still object, and the
residual risk goes in ADR 0003). Still open for them: rate-limit numbers (R7); CI database
service (R11); internal-token approach (R5).

## Complexity Tracking

| Violation | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| Dev default `AUTH_SESSION_SECRET`, `AUTH_SERVICE_TOKEN`, seeded passwords and keys are committed (Compose, code) although the constitution says secrets MUST NOT be committed | Local runs and CI must start with `docker compose up` and no setup, and the other teams need known credentials (U5). The repo already does this for the database password (`${POSTGRES_PASSWORD:-metro}`) | Generating random secrets per run would stop other services from knowing them; requiring every developer to create a secrets file blocks U5. Mitigated by: values clearly named dev-only, seeds only when `SEED_DEV_IDENTITIES=true`, and `APP_ENV=production` exits at startup if dev defaults or seeds are present (research R9). The deviation is recorded in the PR description and in ADR 0003, as constitution Governance requires |
