---
description: "Task list for 007-qr-validation"
---

# Tasks: QR Ticket Validation (API)

**Input**: Design documents from `/specs/007-qr-validation/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires ticket validity to be tested under concurrent access
(FR-04) and concurrency, duplicate, timeout and recovery tests for anything crossing a persistence
boundary; SC-001 to SC-007 are test criteria. Write each test before the code it covers and see it
fail.

**Organization**: grouped by user story (spec.md). IDs: US1 a passenger's ticket is validated on a
bus, US2 retries and rescans are safe, US3 exactly one winner under concurrency, US4 staff read
validation history and counts.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- Requirement IDs (`QRV-nnn`, from spec.md) are cited so every task traces to an FR or NFR
- Constraint text in quotes is copied from [data-model.md](data-model.md) or the contracts and
  must not be altered

## Path conventions

Existing Rust workspace: `crates/contracts`, `services/core-api` (`src`, `migrations`, `tests`
with `#[sqlx::test]`), `scripts/`, `compose.yaml`, `README.md`. The new migration is
`services/core-api/migrations/0011_ticket_validation.sql`; renumber it before merging if another
feature's migration has taken `0009` (plan, decision 9). Test file names are those listed in
[quickstart.md](quickstart.md).

## Working rules for every task

- Version control through GitButler (`but`) only: spec, plan and tasks on branch
  `007-qr-validation`, code on branches stacked above it (AGENTS.md). Never invent timings or
  checks in `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- Before a PR: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`,
  and the container checks from the README. Report anything blocked by the environment as
  unverified.
- No task may put the signing secret, a full token, an account id or card data into a stored
  field, a log line or a test failure message (QRV-015, constitution V).
- Time-dependent tests backdate rows in SQL; they never sleep (research R8).

---

## Phase 1: Setup

- [ ] T001 Confirm branch `007-qr-validation` holds `specs/007-qr-validation/` and is stacked above `013-team-plan-tick` with `but status`; create the code branches `007-qr-validation-contract`, `-registry`, `-validate`, `-read` above it as the plan's delivery order says (AGENTS.md: stack dependent work). Do not use raw Git writes.
- [ ] T002 **GATE (Plan approval)**: before `crates/contracts` changes from T004 to T006 are merged, obtain approval of `specs/007-qr-validation/contracts/` and the nine decisions in plan.md from Luís (validation API, `validator_not_linked`, `503`), André (QR route) and Simão (`TicketValidated`, migration, `core-api` changes). Record who approved and when in the PR description. Also obtain the `review-spec` approval of `spec.md`. Drafting T003 onward may proceed meanwhile.

---

## Phase 2: Foundational (blocks every story)

**Purpose**: contract types, the migration, the signing secret, the token and the pure decision
function that every story uses.

- [x] T003 [P] Create `crates/contracts/src/validation.rs` and add `pub mod validation;` to `crates/contracts/src/lib.rs`, implementing [validation-api.md](contracts/validation-api.md): `QrResponse { ticket_id, token, issued_at }`, `ValidationRequest { token }`, `ValidationResponse` as an enum on `result` with `kind` (`first`, `transfer`, `rescan`) and `reason` (`expired`, `used`, `invalid`, `unknown`) as serde `snake_case` enums, `ValidationItem`, `ValidationPage { items, next_cursor }`, `ValidationStats`. Optional fields omitted when absent. Constants `TOKEN_MAX_BYTES = 256`, `TOKEN_VERSION = "v1"`, `VALIDITY_MINUTES = 60`, `RESCAN_SECONDS = 120`, `VALIDATION_PAGE_DEFAULT_LIMIT = 50`, `VALIDATION_PAGE_MAX_LIMIT = 200`, `STATS_MAX_DAYS = 31`. Error codes `VALIDATOR_NOT_LINKED = "validator_not_linked"`; reuse `IDEMPOTENCY_CONFLICT` and `IDEMPOTENCY_KEY_HEADER` from `api.rs`. Contract tests in `crates/contracts/tests/validation_contract.rs`, written both as producer and as consumer tests (constitution III): the JSON examples copied from [validation-api.md](contracts/validation-api.md) deserialise into the types and serialise back to the same JSON, as a client reading the contract would; a test fails when a field in an example is renamed or dropped; accepted and rejected shapes; `ticket_id` absent for `invalid` and `unknown`; `next_cursor` omitted on the last page.
- [x] T004 Add `TicketValidated { validation_id: i64, ticket_id: Uuid, kind, bus_id: String, validated_at, valid_until }` to `crates/contracts/src/core_events.rs` with `TYPE = "core.ticket_validated"`, `VERSION = 1` and subject `core.v1.ticket.validated`, as in [validation-events.md](contracts/validation-events.md); `kind` is limited to `first` and `transfer`. Producer and consumer-style tests in `crates/contracts/tests/validation_contract.rs`, using the JSON example from [validation-events.md](contracts/validation-events.md): round trip inside `Envelope`, the subject, and that no field named `account_id` or `token` exists in the serialised JSON.
- [x] T005 [P] Add an optional `bus_id: Option<String>` to `RegisterDeviceRequest` and `DeviceItem` in `crates/contracts/src/auth.rs`, each `#[serde(default, skip_serializing_if = "Option::is_none")]`, keeping `AUTH_CONTRACT_VERSION = 1` (research R10; the 013 `SecurityEvent` change is the precedent). Tests in `crates/contracts/tests/auth_contract.rs`: a request and a view from before this feature (no `bus_id`) still deserialise; an absent `bus_id` is omitted on serialisation; the constant is still `1`.
- [x] T006 [P] Create `services/core-api/migrations/0011_ticket_validation.sql` exactly as in [data-model.md](data-model.md). On `devices`: `bus_device_id text NULL REFERENCES devices (id)` with `CHECK (bus_device_id IS NULL OR device_type = 'validator')`. On `tickets`: `first_validated_at timestamptz NULL` and `voided_at timestamptz NULL`. New table `validations` with `id bigint GENERATED ALWAYS AS IDENTITY` primary key; `idempotency_key uuid NOT NULL`; `validator_id text NOT NULL REFERENCES devices (id)`; `bus_id text NOT NULL REFERENCES devices (id)`; `token_fingerprint bytea NOT NULL`; `ticket_id uuid NULL REFERENCES tickets (id)`; `kind text NOT NULL` limited to `first`, `transfer`, `rescan`, `rejected`; `outcome text NOT NULL` limited to `accepted`, `rejected`; `reason text NULL` limited to `expired`, `used`, `invalid`, `unknown`; `of_validation_id bigint NULL REFERENCES validations (id)`; `occurred_at timestamptz NOT NULL`; `valid_until timestamptz NULL`. Checks: `(outcome = 'rejected') = (reason IS NOT NULL)`; `(kind = 'rejected') = (outcome = 'rejected')`; `(kind = 'rescan') = (of_validation_id IS NOT NULL)`; `kind IN ('first','transfer','rescan') => ticket_id IS NOT NULL AND valid_until IS NOT NULL`; `reason IN ('invalid','unknown') => ticket_id IS NULL`; `reason IN ('expired','used') => ticket_id IS NOT NULL` (write the implications as `NOT (...) OR (...)` checks). `UNIQUE (validator_id, idempotency_key)`. Indexes `(ticket_id, bus_id, occurred_at DESC) WHERE kind IN ('first','transfer')`, `(occurred_at)`, `(outcome, reason, occurred_at)`. Triggers `validations_no_update_delete` (`BEFORE UPDATE OR DELETE`, per row) and `validations_no_truncate` (`BEFORE TRUNCATE`, per statement) calling one function whose exception message contains `QRV-005`. Comment header naming QRV-005, 008, 009, 011 as the 0006 migration does for AUD. Check the number against `main` before merging. **Done 2026-11-16:** it applies on a clean database and after 0001 to 0006, and all 543 workspace tests ran on it; the number is still to be checked against `main` before the merge.
- [x] T007 [P] (QRV-016) Add `QR_SIGNING_SECRET` to `services/core-api/src/bootstrap.rs` next to `AUDIT_FINGERPRINT_SECRET`: a `DEV_QR_SIGNING_SECRET` development default (at least 32 bytes), minimum length 32 bytes with an error naming the variable, refusal of the default when `APP_ENV=production`, held in the same config struct. Give `core-api` `QR_SIGNING_SECRET: ${QR_SIGNING_SECRET:-<development default>}` in `compose.yaml` as the other secrets are given; no real secret is committed. Unit tests beside the existing secret tests: default accepted outside production, refused in production, "too-short" rejected with the variable named; the secret never appears in a `Debug` print of the config. **Done 2026-11-16, with one change:** `AuthConfig` does not implement `Debug` (it holds secrets), so there is no print to test and that check was not added.
- [x] T008 Create `services/core-api/src/qr.rs` (declare `pub mod qr;` in `lib.rs`) implementing research R2: `sign(secret, ticket_id, issued_at_unix) -> String` producing `v1.<ticket_id>.<issued_at>.<signature>` with the unpadded base64url of `HMAC-SHA256(secret, "v1." + ticket_id + "." + issued_at)` (use `URL_SAFE_NO_PAD` as `audit.rs` does), `parse_and_verify(secret, token) -> Result<(Uuid, i64), InvalidToken>` with a constant-time comparison (`Mac::verify_slice`), and `fingerprint(secret, token) -> [u8; 32]` (`HMAC-SHA256(secret, token)`). `InvalidToken` carries no detail about which check failed (QRV-015). Unit tests in the same file: round trip; altered id, altered time, altered version, altered signature and wrong secret each `InvalidToken`; more than `TOKEN_MAX_BYTES` bytes, wrong number of parts, non-UUID id, non-numeric time each `InvalidToken` before any HMAC work; at least 20 single-character mutations of a valid token are all rejected (SC-004); **Done 2026-11-16:** the length limit cannot change an answer (an oversize token is invalid anyway), so a test cannot show it working; a mutation run that removed it still passed, and the test says so; `fingerprint` differs for different tokens and secrets and its output never contains the token.
- [x] T009 Create `services/core-api/src/validation/decide.rs` (and `validation/mod.rs` declaring it; add `pub mod validation;` to `lib.rs`) with the pure decision function of research R5: inputs the ticket state (`issued_at`, `first_validated_at`, `voided_at`), the latest accepted `first` or `transfer` record on this bus (`occurred_at`, `id`), the validator's bus and `now`; output `Decision::{First, Transfer, Rescan { of }, Rejected(Reason::Used | Reason::Expired)}`. Order: voided is `used`; `first_validated_at` is `NULL` is `First`; a record on this bus less than `RESCAN_SECONDS` seconds old is `Rescan`; `now` at or after `first_validated_at` plus `VALIDITY_MINUTES` minutes is `Expired`; otherwise `Transfer`. Unit tests: each branch; exact boundaries at 119.999 s and 120 s, and at 59 min 59.999 s and 60 min 0 s; a rescan 30 s after a transfer at minute 59 is `Rescan` although the window ended (plan decision 3); a transfer on the same bus 120 s or more after the last record is `Transfer`; a voided ticket that was never validated is `used`; the window is real elapsed time in UTC, so a first validation at 23:59:30 and one across the Europe/Lisbon daylight saving change on 2026-03-29 (01:00 UTC) both expire exactly 3600 s later, never at a calendar boundary (spec edge case, NFR-11).
- [x] T010 Link a validator to a bus in `services/core-api/src/devices.rs`: `POST /api/v1/admin/devices` accepts the optional `bus_id` of T005 only when `device_type` is `validator` and the target is an existing, not disabled device of type `bus`, otherwise `422 invalid_request` (the status this codebase gives every invalid request) and nothing is registered; store it in `bus_device_id` and show it in `DeviceItem`. In `services/core-api/src/bootstrap.rs` make the development seed link `validator-01` to `bus-01`, and update an existing `validator-01` row whose link is `NULL`. Extend `services/core-api/tests/devices.rs`: `bus_id` accepted for a validator with a bus target; refused for a bus device, for a validator target, for a disabled or unknown target and for a non-validator request; shown in the device view; the seed link exists and is repaired when missing. Run `tests/access_matrix.rs` and `tests/verify.rs` unchanged to show the registry change broke neither.

**Checkpoint**: contracts compile and their tests pass; migration applies on a clean database and on one that already has 0001 to 0006 and a seeded `validator-01`.

---

## Phase 3: User Story 1 - Validate a ticket on a bus (Priority: P1) MVP

**Goal**: a passenger fetches the QR token, the validator submits it, the answer is accepted or
rejected with a reason, and every decided request is recorded.

**Independent Test**: seeded passenger, an issued single ride, `validator-01`: fetch the token,
validate it, read the row in the database (quickstart scenarios 1, 2, 6, 9, 10).

### Tests for User Story 1 (write first, see them fail)

- [x] T011 [P] [US1] `services/core-api/tests/qr_token.rs`: the QR route returns `200` with `ticket_id`, `token`, `issued_at` and `Cache-Control: no-store` for the owner; the same token twice for one ticket; `404 not_found` for another account's ticket, a missing ticket and a malformed id; `401` without a session; `403` for operator, admin and device callers; the token contains no account id, email or card data (QRV-001, QRV-002, FR-43).
- [x] T012 [P] [US1] `services/core-api/tests/validation_basic.rs`: a first validation by `validator-01` is `accepted`, `kind: first`, `valid_until` 60 minutes after `validated_at`, `bus_id: bus-01`, and one `validations` row exists with the ticket, validator, bus and time; `tickets.first_validated_at` is set; an altered token, `not-a-token` and an over-long token are `rejected` `invalid` with `ticket_id` absent and a row whose `ticket_id` is `NULL`; a correctly signed token for a random ticket id is `rejected` `unknown`; a token whose time differs from the ticket's is `invalid`; a validator with no linked bus is `403 validator_not_linked` and records nothing; `422 invalid_request` for a missing, non-UUID `Idempotency-Key` and for a body without a string `token`; no response or captured log line contains the secret or a full token on rejection (QRV-003 to 008, 015, SC-001, SC-004).
- [x] T013 [P] [US1] `services/core-api/tests/validation_window.rs`: with `first_validated_at` backdated in SQL by 59 minutes 59 seconds the ticket is accepted as a `transfer`; backdated by 60 minutes 1 second it is `rejected` `expired` and records no journey; a transfer by a second validator linked to another bus is `accepted`, `kind: transfer`, `valid_until` unchanged; a ticket with `voided_at` set directly in SQL is `rejected` `used`; a ticket never validated whose `issued_at` is backdated by 400 days (token fetched after the backdating) is still accepted as `first`, which states the spec's assumption that an unused single ride does not expire (QRV-004, 006, 009, SC-002).

### Implementation for User Story 1

- [x] T014 [US1] Implement the QR route handler in `services/core-api/src/validation/mod.rs` and replace the `501` stub for `GET /api/v1/tickets/{id}/qr` in `services/core-api/src/access.rs` keeping access `Pa`: load the ticket for the calling account only (another account's, a missing and a malformed id are all `404`), return `QrResponse` built with `qr::sign` and the ticket's `issued_at` truncated to whole seconds, and set `Cache-Control: no-store`. Make T011 pass.
- [x] T015 [US1] Create `services/core-api/src/validation/store.rs` with the transaction of research R5 for the paths of this story: parse and verify the token (T008) and on failure insert a `rejected` row with `reason = 'invalid'`; begin a transaction; `SELECT ... FOR UPDATE` the ticket; no row is `unknown`; a stored `issued_at` that differs from the token's is `invalid`; read `clock_timestamp()` after the lock; call the pure function of T009; for `First` run `UPDATE tickets SET first_validated_at = $now WHERE id = $1 AND first_validated_at IS NULL`; insert the `validations` row with `valid_until`; commit. The validator's bus comes from `devices.bus_device_id` of the authenticated device, never from the request. Database failure maps to a result the handler turns into `503 database_unavailable` with nothing recorded.
- [x] T016 [US1] Implement the validation handler in `services/core-api/src/validation/mod.rs` and replace the `501` stub for `POST /api/v1/validations` in `services/core-api/src/access.rs` keeping access `Dv(validator)`: read the `Idempotency-Key` header with the same helper `purchase` uses, parse `ValidationRequest`, resolve the caller's bus (`403 validator_not_linked` when `NULL`), call `store`, and map to the responses of [validation-api.md](contracts/validation-api.md) (`200` for accepted and rejected, `422`, `503`). Never log the token or the secret. Make T012 and T013 pass.
- [x] T017 [US1] Enqueue `TicketValidated` through `outbox::enqueue` inside the same transaction in `store.rs` for `First` and `Transfer` only, never for `Rescan` or a rejection (QRV-014). Test in `services/core-api/tests/validation_basic.rs`: one outbox row per accepted journey with the subject `core.v1.ticket.validated` and no `account_id` or `token` in the payload; none for a rejection.

**Checkpoint**: US1 works end to end; quickstart scenarios 1, 2, 6, 9 and 10 pass against Compose.

---

## Phase 4: User Story 2 - Retry and rescan safely (Priority: P1)

**Goal**: a repeated request, a lost response or an accidental second scan returns the first answer
and never records a second journey.

**Independent Test**: repeat one request with one key, rescan on the same bus before and after 2
minutes, stop the database mid-request (quickstart scenarios 3, 4, 7).

### Tests for User Story 2 (write first, see them fail)

- [x] T018 [P] [US2] `services/core-api/tests/validation_idempotency.rs`: the same key and token repeated at least 20 times returns the identical answer and one row; the same key with a different token is `409 idempotency_conflict` and changes nothing; two validators using the same UUID do not collide and cannot read each other's result; a replay after the test harness drops and rebuilds the application state returns the stored answer; a second scan of a ticket on the same bus under a new key less than 120 s after the last record is `accepted`, `kind: rescan`, with the `validation_id` and `validated_at` of the repeated validation and an `of_validation_id` row; a retry of that rescan key after the 120 s edge (backdated) still returns the first answer; at 120 s the same ticket under a fresh key is a `transfer`; a rescan 30 s after a transfer at minute 59, checked at minute 60 and 20 s (backdated), is `accepted` as a `rescan` (QRV-010, QRV-011, SC-003, FR-25, FR-26).
- [x] T019 [P] [US2] `services/core-api/tests/validation_outage.rs`: with the database unavailable (pool closed, as `purchase_timeouts.rs` does) a validation answers `503 database_unavailable`, records nothing and never implies a result; the next call after recovery with the same key returns one result and one row; with the event stream unreachable a validation still succeeds and the outbox row publishes after the stream returns **(done 2026-11-16 for the first half only: no NATS runs in these tests, so the test shows the event waiting unpublished and the validation unaffected; publishing after the stream returns is not tested here and stays for the Compose scenario, unverified)**; a transaction rolled back after the insert publishes nothing (QRV-007, 014, SC-005, NFR-10).

### Implementation for User Story 2

- [x] T020 [US2] In `services/core-api/src/validation/store.rs` add the idempotency of research R6: before taking the ticket lock look up `(validator_id, idempotency_key)`; on a hit compare `token_fingerprint` (constant time) and replay the stored answer or return the conflict; insert with `ON CONFLICT (validator_id, idempotency_key) DO NOTHING RETURNING`, and when no row returns, roll back (undoing the ticket update) and answer with the stored row; store every decided request including rejections. Fingerprint comes from `qr::fingerprint`; the token string is never stored. Make the same-key repeat, conflict, two-validator and replay checks of T018 pass; the rescan checks wait for T021.
- [x] T021 [US2] In `store.rs` add the rescan lookup of R5 step 4 using the partial index of T006: the latest accepted `first` or `transfer` record for this ticket on this bus; pass it to the decision function; store a `rescan` row with `of_validation_id` and answer with the repeated validation's `validation_id`, `validated_at` and `valid_until`. Make the rescan checks of T018 and the checks of T019 pass.

**Checkpoint**: US1 and US2 pass together; a retry or rescan never changes state.

---

## Phase 5: User Story 3 - Exactly one winner under concurrency (Priority: P1)

**Goal**: of any number of concurrent first validations of one unused ticket, exactly one is the
first validation and the rest are answered by the ordinary rules.

**Independent Test**: fire at least 20 simultaneous validations of one unused ticket from several
validators on different buses and count `first` rows (quickstart, SC-003).

- [x] T022 [P] [US3] `services/core-api/tests/validation_concurrency.rs`: at least 20 concurrent submissions of one unused single ride with different keys from at least 3 validators linked to different buses: exactly one `first` row and one `TicketValidated` for it, every other answer `accepted` as `transfer` or `rescan` as the rules say, and `first_validated_at` set once and unchanged; concurrent submissions sharing one key give one row and identical answers (QRV-012); a rollback hook that aborts after the decision and before the response, followed by a same-key retry, returns the original accepted result with the window unchanged (SC-005); concurrent submissions of different tickets do not block each other (a bounded elapsed-time check, not a performance claim). Run each case at least 10 times in a loop to expose ordering luck. **Done 2026-11-16:** ten rounds per case; with the ticket row lock removed three of the cases fail, and with it five repeated runs of the file passed.
- [x] T023 [US3] Run T022. If any case fails, fix `store.rs` (lock order, the claim insert, the rollback path) rather than the test, and record the defect and its correction in the evidence row. Confirm with a test that two `core-api` pools against one database (two application states) also produce exactly one `first`, because the guarantee must not depend on one process (plan Constraints). **Done 2026-11-16:** no defect was found in `store.rs`; the only fix was a wrong count in the test itself (the outbox accumulates across rounds). Three existing test files (`access_matrix.rs`, `revocation.rs`, `verify.rs`) used the validation routes as a `501` scaffold and now expect `422` or another scaffold.

**Checkpoint**: SC-003 holds with the race exercised, not assumed.

---

## Phase 6: User Story 4 - Staff read validation history (Priority: P2)

**Goal**: operators and administrators list validations and read counts for a period.

**Independent Test**: record accepted and rejected validations, list and count as an operator and
refuse a passenger (quickstart scenario 8).

### Tests for User Story 4 (write first, see them fail)

- [x] T024 [P] [US4] `services/core-api/tests/validation_read.rs`: newest first by `id`; filters `outcome`, `reason`, `kind`, `ticket_id`, `bus_id`, `from`, `to` alone and combined; `reason` implies `rejected`; `limit` default 50, maximum 200, `422 invalid_request` naming the parameter for a value outside 1 to 200, an unknown or repeated parameter, a bad or foreign cursor, `to` not later than `from`; a cursor stays correct while rows are inserted between pages; a `rescan` item carries `of_validation_id`; no item contains an account id, an email or a token; stats count `journeys` as `first + transfer`, rescans apart and each rejection reason, reject a period over 31 days and a missing `from` or `to` (QRV-013, FR-39).
- [x] T025 [P] [US4] `services/core-api/tests/validation_append_only.rs`: `UPDATE`, `DELETE` and `TRUNCATE` on `validations` each fail with a message containing `QRV-005` and leave every row unchanged, as `audit_append_only.rs` does for `audit_log` (QRV-005). **Done 2026-11-16:** these passed as soon as they were written, because the migration of T006 already holds the guard; they are not seen failing.

### Implementation for User Story 4

- [x] T026 [US4] Implement `GET /api/v1/admin/validations` in `services/core-api/src/validation/mod.rs` with the keyset cursor on `id` (base64url like the audit cursor), the filters and the Europe/Lisbon `occurred_at_local` pair used by `audit.rs`, and replace the `501` stub in `access.rs` keeping access `Op`. Make T024's list checks pass.
- [x] T027 [US4] Implement `GET /api/v1/admin/validations/stats` and add its row `entry("GET", "/api/v1/admin/validations/stats", STAFF, ...)` to `TABLE` in `services/core-api/src/access.rs`; add the row to `specs/002-auth-roles-devices/contracts/access-matrix.md` as `Op` with the note "007, FR-39", and to the expected list in `services/core-api/tests/access_matrix.rs`. Make T024's stats checks pass.

**Checkpoint**: staff can read history and counts; no personal data is exposed.

---

## Phase 7: Polish and cross-cutting

- [x] T028 [P] `services/core-api/tests/validation_access.rs`: the four routes and the changed device route against every role and device type (anonymous, passenger, operator, admin, bus device, validator device, revoked and disabled validator) with the status the access matrix gives; a revoked validator key is refused on its next call; a bus device never reaches `POST /api/v1/validations` (QRV-003, FR-43, SC-006).
- [x] T029 [P] Add a privacy scan test in `services/core-api/tests/validation_privacy.rs` (a file of its own, like `purchase_privacy.rs`; **done 2026-11-16**, it needed one log line without personal data in the handler so the capture sees validation logs) that runs a representative set of validations with a captured tracing subscriber, then asserts no log line, response body or stored column contains the signing secret, a full submitted token on a rejection or an account id (QRV-015, SC-004).
- [x] T030 [P] Create `scripts/validation_e2e.py` in the style of `scripts/purchase_e2e.py`: quickstart scenarios 1 to 8 against the built `core-api`, printing what each actually showed; scenario 7 stops the database and is reported unverified if it cannot be run. **Done 2026-11-16:** the script covers scenarios 1 to 6 (not the third case of 6), 8 and 10 and ran with 26 checks passing; scenarios 7 and 9 and the stream outage were run by hand and are not in the script.
- [x] T031 [P] Update `README.md`: a row for `QR_SIGNING_SECRET` in the environment table (what it protects, development default refused in production, a changed secret makes every old token `invalid`), the seed link `validator-01` to `bus-01`, and the new routes in the route list; replace "validations 007" in the list of unbuilt producers.
- [x] T032 Run the full set from "Working rules" locally where the toolchain allows (WSL Docker `rust:1.93.0-bookworm` as for 013, see the local toolchain note) and the container checks from the README: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`, `docker compose config`. Record every command that ran and every one that did not. **Done 2026-11-16:** in the rust:1.93.0-bookworm container with PostgreSQL 17, `cargo test --workspace --locked --no-fail-fast` passed (65 suites, 604 tests); on the Windows host `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` were clean, `python -m unittest tests.test_services` ran 12 tests with 1 skipped and `docker compose config` validated from WSL. Not run: GitHub Actions.
- [x] T033 Walk [quickstart.md](quickstart.md) manual scenarios 1 to 10 against Compose and record what each actually showed. Scenario 7 (database outage) is reported as unverified if it cannot be run; scenarios 6 (third case) and 9 are marked as needing a test build or database access. **Done 2026-11-16:** against an isolated Compose project (core-api, payment-mock, postgres, nats built from this branch): the script passed 26 checks; by hand, scenario 9 (a ticket backdated 61 minutes is rejected as expired and recorded as a rejection, not a journey) and scenario 7 (database stopped: `503` and no result, ready again without a restart, the same key then gives one accepted first validation and a repeat gives the identical answer) passed, and with NATS stopped a validation was still accepted, its event waited unpublished and was published once after NATS returned. Scenario 6's third case (a signed token for an unknown ticket) was not run against the stack; the database tests cover it. The stack was removed afterwards.
- [x] T034 Update the `docs/evidence/ai-log.csv` row from the plan step (or add one per PR) with the checks actually run, failures found and corrections made, and any human review. **Done 2026-11-16:** one row per branch (contract, registry, validate, read) and one for this last stage. The `docs/team-plan.md` boxes are not ticked: no PR is merged, T002's approvals are not recorded and no development deployment exists. State QRV-017 and SC-007 (95% of validations within 1 s) as `not measured` unless feature 015 has produced a real result. Do not tick `docs/team-plan.md` boxes on intent: tick Spec when `spec.md` is approved at the `review-spec` gate, Plan when T002's approvals are recorded, API Built only when the implementation is merged to `main` with tests and CI green and the evidence row exists; Dev only after the development deployment exists. The validator UI Built box is Luís's and is not ticked here.
- [ ] T035 Publish the authorised stack with `but pr new <top-branch> --draft -t` after `but pull --check`; do not use raw Git writes or `gh pr create`. Cite CI only from a real run.

## Phase 8: A passenger's own validations (QRV-018, FR-46; added 2026-12-09)

**Why**: feature 013's visibility check (AUD-010) found that FR-46 lets a passenger see their own
validations and that no route offered them. 007 owns the route; 013 owns the cross-role check.

- [x] T036 [US5] `services/core-api/tests/validation_own.rs` (QRV-018, AUTH-009): own list newest first, two passengers, foreign, missing and malformed ids all `404` with one body, an empty own list, rejections with a reason, paging and cursor scope, bad parameters `422`, only a passenger reaches the route, no device, account or token in the answer. Mutation check: with the ownership check removed the foreign-ticket test fails.
- [x] T037 [US5] `OwnValidationItem` and `OwnValidationPage` in `crates/contracts/src/validation.rs`; `own_ticket_validations` in `services/core-api/src/validation/read.rs`; the `Pa` row in `access.rs` and its copy in `EXPECTED`.
- [x] T038 [US5] The row in `specs/002-auth-roles-devices/contracts/access-matrix.md` and the section in `contracts/validation-api.md`; the matrix owners' review is still to do.
- [x] T039 [US5] `history_visibility.rs` lists the route as a producer, and a test in `services/notifications/tests/server.rs` checks all notification routes against every kind of caller (FR-46, AUD-010).

---

## Dependencies and execution order

### Phase dependencies

- **Setup (Phase 1)**: none. T002 is a review gate, not a coding step.
- **Foundational (Phase 2)**: needs T001. T003 comes first because T004 (same test file), T008 and T009 use its
  constants and enums; T005 and T006 are independent of T003 and of each other; T007 is independent;
  T008 and T009 are independent of each other once T003 is done; T010 needs T005 and T006.
- **US1 (Phase 3)**: needs Phase 2. It is the MVP.
- **US2 (Phase 4)**: needs US1's `store.rs` (T015, T016).
- **US3 (Phase 5)**: needs US2's idempotency claim (T020) and rescan (T021), because the concurrent
  cases include both.
- **US4 (Phase 6)**: needs Phase 2 and rows to read, so its tests seed rows directly and do not
  need US1 code; it is demonstrated end to end only after US1.
- **Polish (Phase 7)**: after the stories being delivered.

### Within each story

Tests first and failing, then contract types, then the store, then the handler, then integration.
T015, T017, T020 and T021 all edit `store.rs`, so do them in order. T014, T016, T026 and T027 edit
`validation/mod.rs` and `access.rs`; do them in task order.

### Parallel opportunities

- T003, T005, T006, T007 together; then T004, T008, T009 together (they need T003).
- T011, T012, T013 together (separate test files).
- T018 and T019 together.
- T024 and T025 together.
- T028, T029, T030, T031 together.
- US4 (T024 to T027) beside US2 and US3 once Phase 2 has merged.

### Stack and review order

1. `007-qr-validation` (spec, plan, tasks) for the `review-spec` and Plan gates.
2. `007-qr-validation-contract`: T003 to T005, mergeable alone and unblocking Luís and André.
3. `007-qr-validation-registry`: T006 to T010 (migration, secret, token, decision function, bus link).
4. `007-qr-validation-validate`: T011 to T023 (US1 to US3).
5. `007-qr-validation-read`: T024 to T027 (US4).
6. Verification and Phase 7 on the top branch.

## Implementation strategy

**MVP first**: Phase 1, Phase 2, then US1 (T011 to T017). Stop and validate with the US1 tests and
quickstart scenarios 1, 2, 6, 9 and 10: at that point a passenger's ticket can be validated and
recorded, which is what the validator application needs to start integrating, even though retries,
the race guarantee and staff history are not done.

**Incremental delivery**: add US2 so retries and rescans are safe, then US3 to prove the race, then
US4 for staff history, then polish. Each story is independently testable. US1 alone must not be
deployed to a bus: without US2 a lost response would record a second journey, and without US3 the
first-validation guarantee is untested.

## Notes

- A task is done only when its check ran and passed; a blocked check is reported as unverified.
- Proposed architecture is not a stakeholder decision; the Plan gate in T002 decides.
- Feature 010 sets `tickets.voided_at` and feature 012 never reads validations; no task here edits
  either.
- Open decisions that tasks depend on: plan decisions 3 (rescan after the window), 5 (unused ticket
  lifetime) and 7 (retention of rejected rows). Implement the plan as written; change the task text
  if the Plan gate overrules one.
