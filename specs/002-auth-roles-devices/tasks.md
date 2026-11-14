---
description: "Task list for 002-auth-roles-devices"
---

# Tasks: Auth, Roles and Device Keys

**Input**: Design documents from `/specs/002-auth-roles-devices/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout and recovery
tests for anything crossing a process or persistence boundary, and the spec's SC-002 to SC-007
are test criteria. Write each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). IDs: US1 sign-up and sign-in, US2 access
enforcement, US3 device registration and keys, US4 key revocation, US5 staff accounts, US6
seeded identities and bootstrap.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- Requirement IDs (`AUTH-nnn`, from spec.md) are cited so every task traces to FR-42, 43, 40 or 17
- Constraint text in quotes is copied from [data-model.md](data-model.md) and must not be altered

## Path conventions

Existing Rust workspace: `crates/contracts`, `crates/platform`, `services/core-api`,
`tests/` (Python process tests), `compose.yaml`, `web/nginx.conf`. Shared verification code
is the module directory `crates/platform/src/auth/` (same public API as the single
`auth.rs` named in plan.md).

## Working rules for every task

- Version control through GitButler (`but`) only; docs and contract on branch
  `002-auth-roles-devices`, code stacked above it (AGENTS.md). Never invent timings or checks
  in `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- Before a PR: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`,
  and the container checks from the README. Report anything blocked as unverified. This laptop has
  no Rust toolchain or Docker, so CI (a draft PR opened early) is the verification source for the
  Rust, Python and container checks, and its run URL is what the evidence row cites.

---

## Phase 1: Setup

- [X] T001 Create the GitButler branches with `but`: `002-auth-roles-devices` holding `specs/002-auth-roles-devices/` and `.specify/feature.json`, and a branch stacked above it for code (for example `002-auth-roles-devices-impl`) so the contract can be reviewed before the implementation. Keep the H1 clean-up changes (`AGENTS.md`, `crates/service-health/`, `web/`, docs, constitution) on their own branch.
- [X] T002 Add workspace dependencies in `Cargo.toml` `[workspace.dependencies]`: an Argon2id implementation, a JWT implementation with HS256 support, `sha2`, `rand` (OS random source) and `base64` (URL-safe, no padding). Add them with `cargo add` (in CI or on a machine with the pinned toolchain; the author's laptop has none) so real current versions are pinned, reference them from `crates/platform/Cargo.toml` and `services/core-api/Cargo.toml` only (never `crates/contracts/Cargo.toml`), and commit `Cargo.lock`. Verify with `cargo build --workspace --locked`.
- [x] T003 **GATE (Plan approval)**: before `crates/contracts/src/auth.rs` is merged, obtain approval of `specs/002-auth-roles-devices/contracts/` from Simão, Luís, Ivo and André (plan.md "Approvals needed") and record who approved and when in the PR description. Settle the open items there (rate-limit numbers, CI database, internal token). Drafting T004 onward may proceed meanwhile. **Recorded 2026-11-09:** approval reported by Miguel as given by the team in the Discord chat; there is no comment in the PR, so who approved and when is not recorded here. The contract was merged (PR #37) before this approval was recorded.

---

## Phase 2: Foundational (blocks every user story)

**Purpose**: the contract (U2), shared verification, schema and the access framework.

- [X] T004 [P] Create `crates/contracts/src/auth.rs` and add `pub mod auth;` to `crates/contracts/src/lib.rs` implementing [identity-contract.md](contracts/identity-contract.md) exactly: `AUTH_CONTRACT_VERSION: u16 = 1`; `Role` (`passenger`, `operator`, `admin`, serialized lower case) and `DeviceType` (`bus`, `validator`); `SessionClaims { iss, sub: Uuid, role: Role, iat, exp, ver }`; `Principal` (`Anonymous`, `Account { id, role }`, `Device { id, device_type }`); `Access` (`Public`, `Account`, `Roles`, `Device`, `Service`); constants `AUTHORIZATION_SCHEME = "Bearer"`, `DEVICE_KEY_HEADER = "x-device-key"`, `SERVICE_TOKEN_HEADER = "x-service-token"`, `SESSION_ISSUER = "metro-core"`, `SESSION_LIFETIME_SECONDS = 3600`, `DEVICE_KEY_CACHE_SECONDS = 120`; error-code constants for every `error` value in the contract table; the request and response DTOs from [http-api.md](contracts/http-api.md) (`RegisterRequest`, `LoginRequest`, `LoginResponse`, `MeResponse`, `ChangePasswordRequest`, `CreateStaffRequest`, `SetStaffPasswordRequest`, `StaffItem`, `RegisterDeviceRequest`, `DeviceItem`, `DeviceKeyItem`, `IssueKeyResponse`, `VerifyKeyRequest`, `VerifyKeyResponse` with outcome `valid`/`invalid`/`revoked`); and `SecurityEvent` with kinds `sign_in`, `sign_in_failed`, `password_changed`, `account_created`, `account_disabled`, `staff_password_set`, `device_registered`, `device_disabled`, `device_key_issued`, `device_key_revoked`. New fields must be optional; no crypto dependencies (AUTH-017).
- [X] T005 [P] Write contract tests in `crates/contracts/tests/auth_contract.rs`: exact serialized role and device-type names; `SessionClaims` round trip; a claims JSON with `role: "device"` or an unknown role fails to deserialize; every `error` constant is unique and matches the table; header constants are lower case; `VerifyKeyResponse` JSON shapes equal the examples in the contract (AUTH-017).
- [X] T006 Create `crates/platform/src/auth/mod.rs` and `crates/platform/src/auth/session.rs` (declare `pub mod auth;` in `crates/platform/src/lib.rs`): `issue_session(secret, account_id, role, now)` and `SessionVerifier::verify(token, now)` using HS256 only, issuer `metro-core`, lifetime 3600 s, leeway 30 s; reject missing claims, unknown roles (including `device`), wrong issuer, any other algorithm and `none`; reject secrets shorter than 32 bytes at construction (AUTH-003, AUTH-017). Unit tests in the same file with an injected clock: valid, expired, 29 s past expiry accepted, 31 s rejected, tampered payload, wrong secret, `alg: none`, wrong issuer.
- [X] T007 [P] Create `crates/platform/src/auth/device_cache.rs`: a `DeviceKeyCache` with injected clock that remembers the last `valid` outcome per key, never remembers `invalid` or `revoked`, is never consulted while the core is reachable (every request calls the core), and exposes `lookup_when_core_unreachable(key)` returning only entries whose last `valid` outcome is at most `DEVICE_KEY_CACHE_SECONDS` (120) old (stale-if-error). Add `DeviceKeyVerifier` (HTTP client for `POST /internal/v1/device-keys/verify` with `X-Service-Token`, 2 s timeout) that uses the cache. Unit tests: entry at 119 s accepted and at 121 s refused during an outage, a revoked outcome evicts the entry, an unknown key is refused during an outage, a key revoked while the core is reachable is refused on the next request even inside the 120 s window, and the client parses the exact request and response JSON examples from the contract (AUTH-013, AUTH-015, spec Q2, constitution III).
- [X] T008 Create `crates/platform/src/auth/layer.rs`: an axum layer `authorize(access)` that reads `Authorization: Bearer` or `X-Device-Key`, rejects both being present (`invalid_request`), resolves a `Principal` through a pluggable resolver trait (core resolves accounts and devices from the database, other services resolve sessions by signature), and answers `401 unauthenticated` (with `WWW-Authenticate: Bearer`, one message for every cause) or `403 forbidden` using `contracts::api::ApiError` (AUTH-008, AUTH-010). Provide a `Principal` extractor for handlers. Tests: no credential, malformed, expired, wrong role, wrong device type, both credentials, oversized `Authorization` and `X-Device-Key` headers, non-UTF-8 header bytes and a malformed JSON body, all refused without panicking.
- [X] T009 Create `services/core-api/migrations/0003_accounts_and_devices.sql` exactly per [data-model.md](data-model.md): table `accounts` (`id uuid` primary key, `email text NOT NULL`, `email_key text NOT NULL UNIQUE`, `password_hash text NOT NULL`, `role text NOT NULL CHECK (role IN ('passenger','operator','admin'))`, `disabled_at timestamptz NULL`, `created_at timestamptz NOT NULL DEFAULT now()`, `created_by uuid NULL` referencing `accounts(id)`, `password_changed_at timestamptz NOT NULL DEFAULT now()`); table `devices` (`id text` primary key with `CHECK (id ~ '^[a-z0-9][a-z0-9-]{1,62}$')`, `device_type text NOT NULL CHECK (device_type IN ('bus','validator'))`, `name text NOT NULL`, `disabled_at timestamptz NULL`, `created_at`, `created_by uuid NULL`); table `device_keys` (`id uuid` primary key, `device_id text NOT NULL` referencing `devices(id)` with an index, `key_hash bytea NOT NULL UNIQUE`, `key_hint text NOT NULL`, `created_at`, `created_by uuid NULL`, `revoked_at timestamptz NULL`, `revoked_by uuid NULL`); an index supporting "active admins". Do not edit `0001` or `0002` (AUTH-005, 011, 012).
- [X] T010 [P] Create `services/core-api/src/security_events.rs` and `mod security_events;` in `services/core-api/src/main.rs`: a `SecurityEventSink` trait whose method takes `&mut sqlx::PgConnection` (usable inside a caller's transaction) and a `contracts::auth::SecurityEvent`, and a `LogSink` that writes one structured `tracing` line per event with ids only (attempted emails hashed or omitted). Test that the formatted line never contains a password, token, key or plaintext email (AUTH-019, SC-007).
- [X] T011 [P] Create `services/core-api/src/ratelimit.rs`: in-memory sliding-window limiter keyed by string, injected clock, configurable window and limit; defaults 5 failures per normalized email and 30 per client address per 15 minutes; `check` returns `Retry-After` seconds when blocked; a success clears the email counter. Unit tests for boundaries (5th failure allowed, 6th blocked, window expiry, reset on success) (AUTH-004).
- [X] T012 [P] Create `services/core-api/src/passwords.rs`: Argon2id hashing (memory 19 MiB, 2 iterations, 1 lane, PHC string) run in `spawn_blocking` behind a semaphore of 4; `verify` against a fixed dummy hash when the account does not exist; rules "10 to 128 characters", not equal to the email or its local part, not in an embedded list of very common passwords, no composition rules, each failure naming its rule. Table-driven unit tests for each rule and for the two hash paths taking comparable time order of magnitude (AUTH-002, AUTH-004).
- [X] T013 Create `services/core-api/src/access.rs`: the single static route table (method, path, `Access`, handler) built from [access-matrix.md](contracts/access-matrix.md), and a router builder that wraps every entry in the T008 layer and serves nothing outside the table (fallback returns `404`, or `401` for unauthenticated callers, never a handler). Move all routes from `services/core-api/src/routes.rs` into the table keeping their current handlers and `501` stubs (`list_lines`, `list_vehicles`, `todo_route!`), assigning the full access value from the matrix to every route including scaffolds, so protected scaffolds answer `401` without credentials from this task on. Replace `routes::router` in `services/core-api/src/main.rs`. Add the unit test that every table entry has a rule, no `(method, path)` is duplicated, and the table matches an in-code expected list copied from the matrix (AUTH-008).
- [X] T014 Create `services/core-api/src/bootstrap.rs` (config part) and wire it in `services/core-api/src/main.rs`: `AuthConfig::from_env()` reading `AUTH_SESSION_SECRET`, `AUTH_SERVICE_TOKEN`, `APP_ENV`, `SEED_DEV_IDENTITIES`, `INITIAL_ADMIN_EMAIL`, `INITIAL_ADMIN_PASSWORD`; the production guard that exits at startup when `APP_ENV=production` and (`SEED_DEV_IDENTITIES=true` or the secret or token equals its dev default); a loud warning when a dev default is in use otherwise. Add the new fields (session verifier, rate limiter, config, event sink) to `AppState`. Unit tests for the guard matrix (AUTH-016).
- [X] T015 [P] Add a PostgreSQL service container and `DATABASE_URL` to the `checks` job in `.github/workflows/ci.yml` so database-backed tests run in `cargo test` (reviewer decision R11, Luís; if not approved, run those tests in the `containers` job against Compose with `scripts/auth_e2e.py` and note it in the PR). Database-backed tests use `#[sqlx::test]` with `sqlx::migrate!("./migrations")`.

**Checkpoint**: contract, verifier, schema and access framework exist; public routes answer as before and protected scaffold routes answer `401` without credentials (their `501` is asserted with a valid identity in T024).

---

## Phase 3: User Story 1 - Passenger creates an account and signs in (P1)

**Goal**: register, sign in, `me`, change own password. **Independent test**: quickstart
scenarios 1 and 2.

### Tests for US1 (write first, see them fail)

- [X] T016 [P] [US1] Database-backed test in `services/core-api/tests/accounts.rs`: register then sign in then `GET /auth/me` returns role `passenger`; registering the same email in another letter case or with spaces returns `409 email_taken` and leaves the account unchanged; `role: "admin"` in the body is ignored and the account is `passenger`; weak password returns `422 weak_password` naming the rule (AUTH-001, 005).
- [X] T017 [P] [US1] Database-backed test in `services/core-api/tests/accounts.rs`: wrong password and unknown email return `401 invalid_credentials` with identical bodies; the 6th failure for one email returns `429 rate_limited` with `Retry-After`; success clears the counter (AUTH-004).
- [X] T018 [P] [US1] Database-backed concurrency test in `services/core-api/tests/accounts_concurrency.rs`: 100 simultaneous registrations for one email produce exactly one `201` and 99 `409`, and one row (SC-004, AUTH-005).
- [X] T019 [P] [US1] Database-backed test in `services/core-api/tests/accounts.rs`: change password with the right current password, then the old one fails and the new one signs in; a wrong current password returns `401 invalid_credentials`, changes nothing and counts toward the rate limit; the new password must satisfy the same rules (AUTH-020).

### Implementation for US1

- [X] T020 [US1] Create `services/core-api/src/accounts.rs`: email normalization (trim, lower-case into `email_key`, `email` as entered), `register` (insert only, rely on the `email_key` unique violation for `email_taken`, no check-then-insert), `login` (rate limit by email and client address, dummy-hash path, `issue_session`, `LoginResponse { access_token, token_type: "Bearer", expires_in: 3600 }`), `me`, `change_password` (current password required, same rules, rate-limited like login, updates `password_changed_at`). Emit `sign_in`, `sign_in_failed`, `account_created`, `password_changed` through the sink; sign-in paths open a short transaction of their own so the event and any counter update share one. Never log or return passwords, hashes or tokens (AUTH-001..005, 020).
- [X] T021 [US1] Add the account resolver used by the access layer in `services/core-api/src/accounts.rs`: on every authenticated request read the account by primary key and refuse disabled accounts; a database error refuses the request (`503 database_unavailable`, fail closed). Register `register`, `login`, `me`, `password` in the table in `services/core-api/src/access.rs` with the access values from the matrix (AUTH-003, AUTH-018, Clarification Q1).
- [X] T022 [US1] Compose and proxy wiring: add `AUTH_SESSION_SECRET` (clearly labelled dev-only default) to `core-api` and `notifications` in `compose.yaml`, and make `web/nginx.conf` overwrite `X-Forwarded-For` with `$remote_addr` for `/api/` (not append) so the address-based limit cannot be spoofed (R7).

**Checkpoint**: a passenger can register, sign in, view their identity and change their password.

---

## Phase 4: User Story 2 - Every endpoint enforces who may call it (P1)

**Goal**: the access matrix is enforced and tested for all five caller kinds. **Independent
test**: quickstart scenario 3; SC-002.

### Tests for US2

- [X] T023 [P] [US2] Update `tests/test_services.py`: change `test_scaffolded_routes_name_their_requirement` to expect `401` without credentials for `POST /api/v1/orders` (the `501`/FR-19 assertion moves into the matrix test T024 with a valid passenger identity) and keep `test_core_starts_without_dependencies_and_reports_not_ready` passing (see T046). Add a process test: with PostgreSQL unreachable, every non-public route in the matrix answers `401` without credentials and never `200`; with a valid-looking but unverifiable token it answers `401`; public routes (`/healthz`, `/api/v1/lines` behaviour as today) are unchanged (AUTH-008, AUTH-018).
- [X] T024 [P] [US2] Database-backed matrix test in `services/core-api/tests/access_matrix.rs`: for every table entry call as anonymous, passenger, operator, admin, bus device and validator device (tokens signed with the test secret, devices inserted directly) and assert exactly the matrix outcome (`401`, `403` or the route's own response, `501` for stubs) (SC-002, AUTH-007, 008).
- [X] T025 [P] [US2] Database-backed test in `services/core-api/tests/access_matrix.rs`: a route absent from the table is not served; an expired token, a token signed with another secret and a token for a disabled account are all `401`; a bearer token on a device-only route and a device key on a passenger route are `403`; a request with both credentials is `422 invalid_request`; an oversized or malformed credential header or body is refused without crashing the service (AUTH-003, 010, 014).
- [X] T026 [P] [US2] Database-backed test in `services/core-api/tests/own_data.rs` using a test-only route that returns data for an account id: account A cannot read account B's data and the handler obtains the id only from the verified `Principal` (AUTH-009).

### Implementation for US2

- [X] T027 [US2] Check that the table in `services/core-api/src/access.rs` matches [access-matrix.md](contracts/access-matrix.md) for every route (rules were assigned in T013), make the layer pass the verified `Principal` to handlers, and add a helper `Principal::require_account_id()` in `crates/platform/src/auth/layer.rs` for own-data checks (AUTH-007..010).
- [X] T028 [US2] Make the 401 and 403 bodies and headers exactly those in [identity-contract.md](contracts/identity-contract.md) (`WWW-Authenticate: Bearer`, single message for every cause) in `crates/platform/src/auth/layer.rs`, and add the generic test-only own-data route behind `#[cfg(test)]` in `services/core-api/src/access.rs` used by T026 (AUTH-010).

**Checkpoint**: unauthenticated and unauthorized calls are refused on every route, by table, in tests.

---

## Phase 5: User Story 3 - Administrator registers a device and issues a key (P1)

**Goal**: admin registers a bus or validator, issues a key shown once, and the key
authenticates only as that device. **Independent test**: quickstart scenario 4.

### Tests for US3

- [X] T029 [P] [US3] Database-backed test in `services/core-api/tests/devices.rs`: register `bus-09` (type bus) and list it; a duplicate id returns `409`; an id outside `^[a-z0-9][a-z0-9-]{1,62}$` or a type other than `bus`/`validator` returns `422 invalid_request`; operators and passengers get `403` (AUTH-011).
- [X] T030 [P] [US3] Database-backed test in `services/core-api/tests/devices.rs`: issuing a key returns the full key once; the list shows only `key_hint` and never the key; the database row holds only the hash (compare against `sha256(key)`), and the key matches `mk_` plus 43 base64url characters; two issues create two active keys (AUTH-012).
- [X] T031 [P] [US3] Database-backed test in `services/core-api/tests/verify.rs`: `POST /internal/v1/device-keys/verify` returns `valid` with `device_id` and `device_type`, `invalid` for an unknown or malformed key, `revoked` for a disabled device; a missing or wrong `X-Service-Token` returns `401`; many wrong keys in a row do not stop later valid verifications; a bus key on the validator route `POST /api/v1/validations` is `403` and on a passenger route `403` (AUTH-014, 015, R5).
- [X] T032 [P] [US3] Process test in `tests/test_services.py`: `/internal/` is not served through the nginx config in `web/nginx.conf` (assert the config only proxies `/api/` and `/api/v1/(notifications|subscriptions)`), documenting that the verify endpoint is internal (R5).

### Implementation for US3

- [X] T033 [US3] Create `services/core-api/src/devices.rs`: register, list (with key hints, states, no key material), disable, issue key (32 random bytes from the OS source, `mk_` plus base64url without padding, store SHA-256 in `key_hash`, first 8 characters in `key_hint`, return the key once, `201 IssueKeyResponse`), each emitting its `SecurityEvent` inside the transaction (AUTH-011, 012).
- [X] T034 [US3] Add the device resolver to the access layer in `services/core-api/src/devices.rs` and `services/core-api/src/access.rs`: look up `X-Device-Key` by SHA-256 hash, require an active key on an active device, produce `Principal::Device { id, device_type }`, and let the table's `Device(&[...])` rule decide (AUTH-014).
- [X] T035 [US3] Implement `POST /internal/v1/device-keys/verify` in `services/core-api/src/devices.rs` with the `Service` rule checking `X-Service-Token` in constant time, the outcome mapping from the contract (disabled device gives `revoked`), no per-address rate limit (research R5), and registration of all admin device routes in `services/core-api/src/access.rs` (AUTH-015). Add `AUTH_SERVICE_TOKEN` (dev-only default) for `core-api` in `compose.yaml`.

**Checkpoint**: devices exist, keys work only as that device on device routes, and other services can verify them.

---

## Phase 6: User Story 4 - Administrator revokes a device key (P2)

**Goal**: revoked keys are refused from the next request; no inconsistent state. **Independent
test**: quickstart scenario 5.

### Tests for US4

- [X] T036 [P] [US4] Database-backed test in `services/core-api/tests/revocation.rs`: use a key, revoke it, verify returns `revoked` and device routes return `401`; other keys of the same device and other devices are unaffected; issuing a new key after a revoke works and the old key stays refused; revoking twice and disabling twice return `204` (AUTH-013).
- [X] T037 [P] [US4] Database-backed race test in `services/core-api/tests/revocation.rs`: run many concurrent verifications while one revoke executes; every result is `valid` or `revoked`, none is `valid` after the revoke call has returned, and no request errors (spec Story 4 scenario 2, SC-003, AUTH-018).

### Implementation for US4

- [X] T038 [US4] Add revoke to `services/core-api/src/devices.rs`: one statement `UPDATE device_keys SET revoked_at = now(), revoked_by = $admin WHERE id = $key AND revoked_at IS NULL`, idempotent `204`, `404 not_found` for an unknown key id, `device_key_revoked` event emitted inside the same transaction; register `POST /api/v1/admin/device-keys/{key_id}/revoke` in `services/core-api/src/access.rs` (AUTH-013).

**Checkpoint**: revocation is immediate on the core and race-safe.

---

## Phase 7: User Story 5 - Administrator creates staff accounts (P2)

**Goal**: admin creates, lists, disables and resets passwords of staff; last admin protected.
**Independent test**: quickstart scenario 6 and 7.

### Tests for US5

- [X] T039 [P] [US5] Database-backed test in `services/core-api/tests/staff.rs`: admin creates an operator who signs in and reaches an operator route but gets `403` on `GET /admin/staff`; a passenger or operator creating staff gets `403`; creating staff with an existing email (any case) returns `409`; role other than operator or admin returns `422` (AUTH-006, 007).
- [X] T040 [P] [US5] Database-backed test in `services/core-api/tests/staff.rs`: disabling a staff account makes sign-in fail and an existing token return `401` from the next request; an admin sets a new password for a staff account whose holder forgot it and the old one stops working (AUTH-006, Clarification Q1).
- [X] T041 [P] [US5] Database-backed concurrency test in `services/core-api/tests/last_admin.rs`: with exactly two active admins, two concurrent disables of each other leave exactly one active admin (one gets `409 last_admin`); with one admin the disable returns `409` and the account stays active (AUTH-021, SC-003).

### Implementation for US5

- [X] T042 [US5] Add staff handlers to `services/core-api/src/accounts.rs`: create (initial password checked by the same rules, `created_by` set), list, disable (transaction that first takes `pg_advisory_xact_lock`, counts active admins, refuses with `last_admin`, then updates; idempotent for an already disabled account), set password; emit `account_created`, `account_disabled`, `staff_password_set` inside the transaction; register the four `/api/v1/admin/staff` routes in `services/core-api/src/access.rs` with the `Ad` rule (AUTH-006, 021).

**Checkpoint**: staff lifecycle works; the system cannot lock itself out.

---

## Phase 8: User Story 6 - Seeded identities, bootstrap and contract hand-over (P2)

**Goal**: other teams get known dev identities (U5) and the contract (U2); production gets
a safe first admin. **Independent test**: quickstart scenarios 4, 11 and 12; SC-005.

### Tests for US6

- [X] T043 [P] [US6] Database-backed test in `services/core-api/tests/bootstrap.rs`: with `SEED_DEV_IDENTITIES=true` the passenger, operator and admin `@metro.test` accounts, devices `bus-01..03` with keys `dev-key-01..03`, and `validator-01` with `dev-validator-key-01` exist and verify as `valid` with the right type; running the seed twice changes nothing (AUTH-016).
- [X] T044 [P] [US6] Database-backed test in `services/core-api/tests/bootstrap.rs`: empty database with `INITIAL_ADMIN_EMAIL` and `INITIAL_ADMIN_PASSWORD` creates exactly one admin; a second start (and a concurrent start of two instances) creates, changes and overwrites nothing; with an admin already present the secrets are ignored; with neither seed nor secrets nothing is created and the readiness check reports not ready with a reason (AUTH-016, Clarification Q4).
- [X] T045 [P] [US6] Add `scripts/auth_e2e.py` (standard library only) that, using only the published contract (no core source), signs in as each seeded account, calls one route per role and device type and checks it is allowed on its own routes and refused with `403` elsewhere, then checks the bus key is refused on the validator route (SC-005). Run it in the `containers` job of `.github/workflows/ci.yml` after `scripts/smoke.py`.

### Implementation for US6

- [X] T046 [US6] Extend `Readiness` in `crates/platform/src/lib.rs` with an optional named extra check (name, status, reason) shown in `/readyz`, without changing existing behaviour of `db` and `nats`: the extra check is reported only once the database is reachable, so `/readyz` with the database unreachable still shows exactly `database` and `nats` and the existing process test keeps passing; add a unit test (AUTH-016).
- [X] T047 [US6] Complete `services/core-api/src/bootstrap.rs`: after migrations (background task in `services/core-api/src/main.rs`) take the same advisory lock as the last-admin check, then (1) if `SEED_DEV_IDENTITIES=true` insert the dev identities with `ON CONFLICT DO NOTHING`, hashing passwords and keys like production data and using exactly the accounts, passwords, devices and keys in the contract's "Development identities" section, devices `bus-01`, `bus-02`, `bus-03` (type bus, keys `dev-key-01..03` to match the `DEVICE_KEYS` default in `compose.yaml`) and `validator-01` (type validator, key `dev-validator-key-01`); (2) otherwise if no active admin exists and the initial-admin secrets are set, create that admin; (3) otherwise log an error and set the extra readiness check to not ready. Seeding is runtime code, never a migration (AUTH-016, R9).
- [X] T048 [US6] Set `SEED_DEV_IDENTITIES: "true"` and the dev-only values for local runs in `compose.yaml` for `core-api`, and add a "Development credentials" section to `README.md` listing the seeded accounts, devices and keys as dev-only fixtures that are not a statement about production (constitution II).

**Checkpoint**: Compose starts with usable identities; production-marked config refuses dev defaults.

---

## Phase 9: Polish and cross-cutting

- [X] T049 [P] Write `docs/adr/0003-authentication.md` recording HS256 shared secret and its residual risk (any holder of `AUTH_SESSION_SECRET` can forge sessions), bearer transport, the verify endpoint with the 120 s cache, the internal token, and rejected alternatives (EdDSA, cookies, event projection) from [research.md](research.md); status "proposed" until the owners approve. Also record, as a deliberate deviation from "Secrets MUST NOT be committed" (constitution, Delivery constraints), the committed dev-default secrets and seeded credentials, with their guard (`APP_ENV=production` exits at startup) and rationale.
- [X] T050 [P] Add a log and data scan test in `tests/test_services.py` (or `scripts/auth_e2e.py`) that, after the scenarios, greps service logs and the `accounts` and `device_keys` tables for the test passwords and keys and finds none except in the one issue response (SC-007, AUTH-002, 012).
- [X] T051 Measure sign-in and device-verify latency under the NFR-12 load shape only if the load tooling of feature 015 exists; otherwise record `not measured` in `docs/evidence/ai-log.csv` rather than claiming SC-006; SC-006 is formally verified by feature 015's load test.
- [X] T052 Run every scenario in [quickstart.md](quickstart.md) against the Compose stack and record real outputs; scenario 9 (gateway outage window) belongs to feature 003 and is recorded there.
- [x] T053 Through CI on a draft PR (cite the run URL; the same checks were also run locally on a laptop with Rust and Docker Engine in WSL, which does not replace CI), run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`, the web checks and `docker compose up --build -d --wait` with `scripts/smoke.py` and `scripts/auth_e2e.py`; record each result honestly, listing anything not run as unverified. **Recorded 2026-11-09:** Miguel reports CI passed; the run URL is not yet recorded here.
- [x] T054 Add the `docs/evidence/ai-log.csv` row(s) for this work with the real checks, failures, corrections and human review (never invented), state the dev-secrets deviation (T049) in the PR description, and in the same PR tick the boxes in `docs/team-plan.md` that match the definitions there: U2 once `crates/contracts/src/auth.rs` is merged, U5 once seeds are merged, Plan after T003, Built only with green CI and an evidence row.
- [x] T055 Hand over: tell Luís (gateway uses the verify endpoint and the 120 s cache; validator and admin UI), Ivo (`AUTH_SESSION_SECRET` and the session layer from `crates/platform/src/auth/` for notifications), and André (bearer token, error values, route shapes for `web/src/api/types.ts`) that the contract is merged, and link the PR. Also add to the `docs/team-plan.md` entries of 003 and 008 that their specs must enforce this access matrix on the gateway and notifications routes (FR-43).

---

## Dependencies and execution order

### Phase dependencies

- Setup (T001-T003) first; T003 gates merging the contract, not drafting.
- Foundational (T004-T015) blocks every story. Inside it: T004 before T005, T006 to T008, T013; T006 before T008 and T014; T009 before any database test; T010 to T012 independent of each other; T013 needs T004, T008 and T010 to T012 for the router wiring.
- Stories after Foundational: US1 and US2 first (both P1), US3 after US2 (the device resolver extends the layer), US4 after US3, US5 after US1, US6 after US1, US3 and US5.
- Polish last.

### User story dependencies

| Story | Needs | Can run alongside |
| --- | --- | --- |
| US1 | Foundational | US2 (different tests; both touch `access.rs` table registration, coordinate) |
| US2 | Foundational, US1 account resolver (T021) | US3 tests |
| US3 | US2 layer | US5 |
| US4 | US3 | US5 |
| US5 | US1 | US3, US4 |
| US6 | US1, US3, US5 (needs devices and staff tables in use) | US4 |

### Parallel opportunities

- Foundational: T004 with T007; T005 after T004; T010, T011, T012 and T015 together.
- Within each story, the test tasks marked [P] touch different files or independent test functions and can be written together.
- Stories US3, US4 and US5 can be split between two people once US2 is done.

### Parallel example: Foundational

```text
Task: "T010 security_events.rs sink and log sink"
Task: "T011 ratelimit.rs sliding window limiter"
Task: "T012 passwords.rs Argon2id and rules"
Task: "T015 CI PostgreSQL service for the checks job"
```

---

## Implementation strategy

### Contract first (U2) then MVP

1. Phase 1 and the contract part of Phase 2 (T004 to T008): this alone delivers U2 so the
   other teams can build against types and the verifier. Open that PR first.
2. Rest of Foundational, then US1 and US2: sign-in and enforced access, the MVP of the
   feature and the point where 006 and 009b can start real work.
3. US3 then US6 seeds: delivers U5 (known users and the static bus and validator keys) and
   unblocks Luís and André's integration work.
4. US4, US5 and Polish complete the feature (the plan's Nov 5-9 window).

### Stop points

Stop and validate at each checkpoint, run the checks in "Working rules", and do not tick Built
until CI is green and the evidence row exists.

## Notes

- The seeded passwords and keys are dev-only fixtures; production safety comes from the T014
  guard and T047 seeding rules, not from secrecy.
- Admin audit persistence is feature 013; this feature only emits events through the sink.
- Open items still owned by reviewers: rate-limit numbers (T011), CI database (T015),
  internal token (T035).
