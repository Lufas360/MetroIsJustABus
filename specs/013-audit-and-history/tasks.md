---
description: "Task list for 013-audit-and-history"
---

# Tasks: Audit Log and History Views

**Input**: Design documents from `/specs/013-audit-and-history/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout and recovery tests
for anything crossing a persistence boundary, and SC-001 to SC-006 are test criteria. Write each
test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). IDs: US1 every change and security event is
recorded, US2 administrator reviews the log, US3 the log cannot be altered, US4 history
visibility follows the role.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- Requirement IDs (`AUD-nnn`, from spec.md) are cited so every task traces to FR-41 or FR-46
- Constraint text in quotes is copied from [data-model.md](data-model.md) or the contracts and
  must not be altered

## Path conventions

Existing Rust workspace: `crates/contracts`, `services/core-api` (`src`, `migrations`, `tests`
with `#[sqlx::test]`), `tests/` (Python process tests), `compose.yaml`, `README.md`.
The new migration is `services/core-api/migrations/0006_audit_log.sql`; renumber it before
merging if the 006 stack's `0005` has not merged first (plan, decision 7).

## Working rules for every task

- Version control through GitButler (`but`) only: spec, plan and tasks on branch
  `013-audit-and-history`, code on branches stacked above it (AGENTS.md). Never invent timings or
  checks in `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- Before a PR: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`,
  and the container checks from the README. Report anything blocked by the environment as
  unverified.
- No task may put a password, hash, session token, device key or typed email into an audit
  field, a log line or a test failure message (AUD-006, constitution V).

---

## Phase 1: Setup

- [x] T001 Create the GitButler branch `013-audit-and-history` with `but branch new` (done 2026-11-12) and commit `specs/013-audit-and-history/` on it (`.specify/feature.json` is git-ignored). Stack the code branches above it, for example `013-audit-and-history-contract`, `-write`, `-read`, so the contract can be reviewed and merged first (plan, delivery order).
- [x] T002 Append a `docs/evidence/ai-log.csv` row for the specify, clarify, plan and tasks work: the AI task, requirement IDs `FR-41;FR-46`, the tool and model, and what the human did (answered the two specify questions and the two clarify questions). Record only checks that actually ran; for this documentation-only step that is the spec quality checklist, and elapsed time is `not measured`. Row added after #45 merged; checks recorded are the spec quality checklist only.
- [x] T003 **GATE (Plan approval)**: before `crates/contracts` changes from T004 and T006 are merged, obtain approval of `specs/013-audit-and-history/contracts/` from Simão (event additions, migration, `core-api` changes) and Luís (audit read API shape) and record who approved and when in the PR description. Settle the six "Decisions for the Plan gate" in plan.md there. Drafting T004 onward may proceed meanwhile. **Closed 2026-11-16:** the owner confirmed the merge of #68 makes this tickable; individual approvals by Simão and Luís are not recorded here.

---

## Phase 2: Foundational (blocks every user story)

**Purpose**: the contract additions, the secret, the table and the sink.

- [x] T004 [P] Extend `SecurityEvent` in `crates/contracts/src/auth.rs` as in [audit-events.md](contracts/audit-events.md): add optional `before: Option<serde_json::Value>`, `after: Option<serde_json::Value>` and `address: Option<String>`, each `#[serde(default, skip_serializing_if = "Option::is_none")]`; add the kind `SignInThrottled` serialised `sign_in_throttled`; add one constructor per kind (`sign_in`, `sign_in_failed`, `sign_in_throttled`, `password_changed`, `staff_password_set`, `account_created`, `account_disabled`, `device_registered`, `device_disabled`, `device_key_issued`, `device_key_revoked`) that fixes `before` and `after` to exactly the shapes in the contract table and takes no free-form JSON; add `SecurityEvent::with_address(role, address)` that keeps the address only for `Role::Operator` and `Role::Admin` and drops `"unknown"`. Keep `AUTH_CONTRACT_VERSION = 1` (research R2). Mark `SecurityEvent` `#[non_exhaustive]` so code outside `contracts` must use the constructors and cannot build a value, or put a free-form `before` or `after`, by hand; fields stay public for reading.
- [x] T005 [P] Update `crates/contracts/tests/auth_contract.rs`: the kind-name table at the existing `SecurityEventKind::SignIn ... "sign_in"` list gains `(SignInThrottled, "sign_in_throttled")`; an event JSON from before this feature (no `before`, `after` or `address`) still deserialises; absent new fields are omitted on serialisation; each constructor produces exactly its contract shape; `with_address` keeps an address for operator and admin and drops it for passenger and for `"unknown"` (AUD-015); `AUTH_CONTRACT_VERSION` is still `1`. **Done 2026-11-12:** the kind-name table is updated in `auth_contract.rs`; the new checks are in `crates/contracts/tests/audit_events_contract.rs`.
- [x] T006 [P] Create `crates/contracts/src/audit.rs` and add `pub mod audit;` to `crates/contracts/src/lib.rs` implementing [audit-api.md](contracts/audit-api.md): `AuditEntryItem { id: i64, occurred_at, occurred_at_local: String, kind, actor: AuditActor, subject: Option<AuditSubject>, before, after, address }`, `AuditActor { kind, id: Option<String>, role: Option<Role>, label: Option<String> }`, `AuditSubject { kind, id, label: Option<String> }` and `AuditPage { items, next_cursor: Option<String> }`, with optional fields omitted when absent. Constants `AUDIT_PAGE_DEFAULT_LIMIT = 50` and `AUDIT_PAGE_MAX_LIMIT = 200`. Contract tests in `crates/contracts/tests/audit_contract.rs`: the JSON example in the contract round-trips; `next_cursor` omitted on the last page.
- [x] T007 Add `AUDIT_FINGERPRINT_SECRET` to `services/core-api/src/bootstrap.rs` next to `PURCHASE_FINGERPRINT_SECRET`: a `DEV_AUDIT_FINGERPRINT_SECRET` development default (at least 32 bytes), minimum length 32 bytes with an error naming the variable, refusal of the default when `APP_ENV=production`, held in `AuthConfig`. Unit tests beside the existing fingerprint-secret tests: default accepted outside production, default refused in production, "too-short" rejected with the variable named in the message.
- [x] T008 Create `services/core-api/migrations/0006_audit_log.sql` exactly as in [data-model.md](data-model.md): table `audit_log` with `id bigint GENERATED ALWAYS AS IDENTITY` primary key; `occurred_at timestamptz NOT NULL`; `kind text NOT NULL` with `CHECK (kind ~ '^[a-z][a-z_]{2,63}$')`; `actor_kind text NOT NULL` with `CHECK (actor_kind IN ('account','device','email_fingerprint','system'))`; `actor_id text NULL` (NULL only when `actor_kind = 'system'`, as a `CHECK`); `actor_role text NULL`; `subject_kind text NULL` with `CHECK` against `account`, `device`, `device_key`; `subject_id text NULL` (both subject columns set or both NULL, as a `CHECK`); `before jsonb NULL` and `after jsonb NULL` each with `CHECK (octet_length(before::text) <= 4096)` and the same for `after`; `address text NULL` with `CHECK (address IS NULL OR actor_role IN ('operator','admin'))` and `CHECK (char_length(address) <= 64)`; `dedupe_key text NULL UNIQUE`. Indexes `(actor_id, id DESC)`, `(subject_id, id DESC)`, `(kind, id DESC)`, `(occurred_at)`. Triggers `audit_log_no_update_delete` (`BEFORE UPDATE OR DELETE`, per row) and `audit_log_no_truncate` (`BEFORE TRUNCATE`, per statement) calling one function that raises an exception whose message contains `AUD-005`. No foreign keys. Write the comment header as the 002 migration does, naming AUD-001 to AUD-005. **Done 2026-11-12:** two constraints beyond the text above were added after tests found gaps: `address` uses `coalesce(actor_role IN ('operator', 'admin'), false)` (a NULL role made the plain `IN` test pass), and an `account` actor or subject must be a uuid (`audit_log_account_ids_are_uuids`) so the read route can join it.
- [x] T009 [P] Create `services/core-api/src/audit.rs` (declare `pub mod audit;` in `services/core-api/src/lib.rs`) with `pub fn email_fingerprint(secret: &[u8], limiter_key: &str) -> String` returning `email#` plus the first 16 bytes (32 hex characters) of `HMAC-SHA256(secret, limiter_key)`. Unit tests in the same file: same value for `A@B.C` and ` a@b.c ` after the existing `limiter_key` normalisation, different values for different emails, different values under different secrets, output never contains any part of the input, length is `6 + 32`.
- [x] T010 Add `PgAuditSink` to `services/core-api/src/audit.rs` implementing `SecurityEventSink`: derive `actor_kind`, `actor_role`, `subject_kind` and `dedupe_key` from the event kind and fields as in the "Rows by kind" table, `INSERT` into `audit_log` on the `&mut PgConnection` it is given (never a pool connection), use `ON CONFLICT (dedupe_key) DO NOTHING` only for `sign_in_throttled`, then write the existing `tracing` line. Add `emit_event(sink, conn, event)` to `services/core-api/src/security_events.rs` next to the legacy `emit`; the legacy function is removed in T021.
- [x] T011 Make `PgAuditSink` the default in `AppState::new` (`services/core-api/src/lib.rs`, replacing `security_events::LogSink`), and add to `services/core-api/tests/common/mod.rs` a helper `audit_rows(&PgPool) -> Vec<AuditRow>` (all columns, ordered by `id`) and a `FailingSink` implementing `SecurityEventSink` that always returns an error. Keep `Recorder` for the existing tests.

**Checkpoint**: the contract compiles with its tests, the migration applies, and `cargo test --workspace --locked` still passes with the new default sink (existing emit sites still use the legacy `emit`, which must keep working until T021).

---

## Phase 3: User Story 1 - Every staff change and security event is recorded (Priority: P1) 🎯 MVP

**Goal**: each audited action leaves exactly one entry in the same transaction; a rolled-back or
refused change leaves none; failed and throttled sign-ins store only a fingerprint; no secret is
ever stored.

**Independent Test**: [quickstart.md](quickstart.md) manual scenarios 1 to 3, and
`tests/audit_write.rs`, `tests/audit_privacy.rs`, `tests/audit_throttle.rs`.

### Tests for User Story 1 (write first, see them fail)

- [x] T012 [P] [US1] `services/core-api/tests/audit_write.rs` (AUD-001 to AUD-004, AUD-012, SC-001, SC-006): for each of the eleven kinds, perform the action through the router and assert exactly one row with the actor, subject, `before` and `after` of the data-model table; a request that fails midway (duplicate device id, last-administrator disable, wrong current password) leaves no row for the change; with `FailingSink` as `state.events` each audited action returns `503` `database_unavailable` and the change itself is absent (read the table the action would have changed); disabling twice and revoking twice writes one row; the sign-in success row exists after login; 20 concurrent staff actions give exactly 20 rows with no duplicate; a row exists for `account_created` by the first-administrator bootstrap with actor kind `system` (after T020). **Done 2026-11-12:** the first-administrator case is covered in `tests/bootstrap.rs` (T020).
- [x] T013 [P] [US1] `services/core-api/tests/audit_privacy.rs` (AUD-006, AUD-013, AUD-015, SC-003): after running every audited action with the development passwords and keys, serialise every stored row and assert none contains any development password, device key, `mk_` prefixed key, password hash prefix, session token, or the typed email; assert a failed sign-in's `actor_id` starts with `email#`; assert rows made by an operator or administrator carry an `address` and rows made by a passenger, by failed sign-ins and by throttled sign-ins do not; assert inserting a passenger row with an address directly through SQL is refused by the table `CHECK`; assert a before or after value over 4096 bytes is refused by the table.
- [x] T014 [P] [US1] `services/core-api/tests/audit_throttle.rs` (AUD-013, AUD-014): six wrong-password logins for one email give five `sign_in_failed` rows and one `sign_in_throttled` row (the limiter's `DEFAULT_EMAIL_LIMIT` is 5); ten more give no further row in the same bucket; a clock moved into the next bucket gives a second throttled row; two concurrent throttled requests in one bucket give one row; the same email in different letter case or with spaces gives the same actor; a password pasted into the email field is not stored in any column; an unknown email still gets a row and the response bytes are identical to those for a known email; with `FailingSink` a throttled request still returns `429`; restarting the in-memory gate (new `AppState`) does not create a second throttled row in the same bucket.

### Implementation for User Story 1

- [x] T015 [US1] Move the emit sites in `services/core-api/src/accounts.rs` for account creation (self-registration and staff creation), `account_disabled`, `staff_password_set` and `password_changed` to `emit_event` with the matching constructor, with `before` and `after` exactly as the contract table says. Self-registration records the new account as both actor and subject. Pass the staff caller's role to `with_address` so operator and administrator actions carry `client_address(&headers)`; admin handlers that lack a `HeaderMap` gain one. Disable and password changes stay conditional on the row having changed.
- [x] T016 [US1] In the login path of `services/core-api/src/accounts.rs`, move `sign_in` to `emit_event` and attach the address when the account's role is operator or admin (the role is known from the row). Change `sign_in_failed` to compute `email_fingerprint(state.config.audit_secret, key)` and pass it as the actor and the account id, when the email has an account, as the subject, so no typed text reaches the sink. The account is already loaded on this path; do not add a query for the unknown-email path (AUTH-004 timing). Do the same for the wrong-current-password branch of the password-change handler.
- [x] T017 [US1] Add `ThrottleGate` to `services/core-api/src/audit.rs`: a bounded in-memory map from fingerprint to the last bucket seen, `bucket = floor(unix_seconds / DEFAULT_WINDOW_SECONDS)` using the limiter's constant, with the clock injected so tests control it; `fn first_in_bucket(&self, fingerprint: &str) -> Option<i64>` returns the bucket only the first time. Unit tests: first call returns the bucket, second in the same bucket returns `None`, next bucket returns again, the map never exceeds its bound (use the limiter's `MAX_KEYS` idea). Hold it in `AppState`.
- [x] T018 [US1] In `services/core-api/src/accounts.rs`, in the two places that return `rate_limited(retry_after)`, call the gate and, on first sight, record `sign_in_throttled` with `dedupe_key = "throttled:{fingerprint}:{bucket}"` in a short transaction. Never let a failure to store change the response: log it at error level and return `429` (research R7). The refusal must not do extra work when the gate says "not first".
- [x] T019 [US1] Move the four emit sites in `services/core-api/src/devices.rs` (`device_registered`, `device_disabled`, `device_key_issued`, `device_key_revoked`) to `emit_event` with their constructors; the issued-key event carries `key_hint` only, never the key. Add `HeaderMap` to the handlers that need the address. Emission stays inside the existing transactions and conditional on a changed row where it is today.
- [x] T020 [US1] In `services/core-api/src/bootstrap.rs`, make the first-administrator creation emit `account_created` with actor kind `system` (no `actor`, `subject` the new account, `after` `{"role": "admin"}`) inside the same transaction as the insert. Seeded development identities (`SEED_DEV_IDENTITIES`) stay unaudited (plan, decision 1). Extend `services/core-api/tests/bootstrap.rs`: one audit row for a created first administrator, none when an administrator already exists, none for seeds.
- [x] T021 [US1] In `services/core-api/src/security_events.rs`, remove the legacy `emit` once no call site uses it, make `format_line` use the keyed fingerprint already in the actor (delete the unkeyed `redact` hash), and update its unit tests so a fingerprint is printed as given and a raw email can no longer reach the line. Update `services/core-api/tests/accounts.rs`, `devices.rs` and `staff.rs`, which assert recorded events through `Recorder`, to the new constructor shapes. **Done 2026-11-12:** the unkeyed `redact` hash and the legacy `emit` are gone; `tests/accounts.rs`, `devices.rs` and `staff.rs` needed no change because they assert event kinds only.
- [x] T022 [US1] Run T012 to T014 and the existing core-api tests; fix failures at the cause. Record the commands and results for the evidence row.

**Checkpoint**: User Story 1 works on its own: every audited action leaves one row, nothing else does, and no secret or typed email is stored.

---

## Phase 4: User Story 2 - Administrator reviews the audit log (Priority: P2)

**Goal**: `GET /api/v1/admin/audit` lists entries newest first with filters and stable paging, for
administrators only.

**Independent Test**: [quickstart.md](quickstart.md) manual scenarios 4 and 5, and
`tests/audit_read.rs`, `tests/audit_access.rs`.

### Tests for User Story 2 (write first, see them fail)

- [x] T023 [P] [US2] `services/core-api/tests/audit_read.rs` (AUD-007, AUD-009, SC-002): seeded rows from three actors, several kinds and times; each filter alone (`actor`, `subject`, `kind`, `from` inclusive, `to` exclusive) and in combination returns exactly the expected ids newest first; a filter that matches nothing is `200` with an empty `items`; `limit=20` paging until `next_cursor` is absent returns each id once with no gap while another task inserts rows throughout (assert on the rows committed before the traversal began); `to` not later than `from`, an unknown `kind`, `limit=0`, `limit=201`, a malformed `from` and a cursor not issued by the server each give `422 invalid_request` whose message names the parameter; `occurred_at_local` carries `+00:00` in winter and `+01:00` in summer and is correct on both sides of the last Sunday of March and October (NFR-11); labels are the email for staff accounts, the device name for devices and absent for passengers, fingerprints and `system`; a disabled account and a disabled device still show their entries and labels; with 100,000 rows inserted by one `INSERT ... SELECT generate_series`, the first page returns in under 500 ms at the 95th percentile over 200 requests (report the measured figure, do not assert a looser number).
- [x] T024 [P] [US2] `services/core-api/tests/audit_access.rs` (AUD-008, FR-43, SC-005): an administrator gets `200`; an operator, a passenger, a bus device key and a validator device key get `403 forbidden`; no token and an expired or tampered token get `401 unauthenticated`; the refusal bodies are identical regardless of whether the log has rows (empty database versus populated); a bearer token used with a device header and a device key sent as a bearer follow 002 rule 3.

### Implementation for User Story 2

- [x] T025 [US2] Implement the list handler and cursor in `services/core-api/src/audit.rs` per [audit-api.md](contracts/audit-api.md): parse and validate every query parameter (`actor` and `subject` at most 64 characters, `kind` against the known kind names, `from` and `to` as RFC 3339 with an offset, `limit` 1 to 200 default 50), build one parameterised query ordered by `id DESC` with keyset `id < cursor`, fetch `limit + 1` rows to decide `next_cursor`, LEFT JOIN `accounts` and `devices` for labels (email only when the account role is operator or admin; device name for devices), convert `occurred_at` to `occurred_at_local` with `chrono_tz::Europe::Lisbon`, and encode the cursor as unpadded URL-safe base64 of the last id. Never build SQL by string concatenation of request values. Unit tests: cursor round trip, tampered or non-numeric cursor rejected, every invalid filter names its parameter, `to <= from` rejected. **Done 2026-11-12:** an unknown or repeated parameter is also refused (a typo must not look like an unfiltered answer); unit tests are in `audit.rs` `read_tests`.
- [x] T026 [US2] In `services/core-api/src/access.rs` replace the `todo_route!(get, "FR-41")` stub on `GET /api/v1/admin/audit` with the real handler, keeping access `ADMIN`; the mirror of `access-matrix.md` at the end of the file keeps its `("GET", "/api/v1/admin/audit", "Ad")` row, and `tests/access_matrix.rs` must still pass unchanged.
- [x] T027 [US2] Extend `tests/test_services.py` with one process-level check that an anonymous `GET /api/v1/admin/audit` is `401` (and not `501`), in the style of the existing 401 checks. **Done 2026-11-12:** the audit route was already in the anonymous-401 list of the process tests, so the new check is the database-down fail-closed case (`GET /api/v1/admin/audit` with a valid administrator session answers 503); 12 process tests ran, 1 skipped, all passed.
- [x] T028 [US2] Run T023 to T024 and `tests/access_matrix.rs`; fix failures at the cause.

**Checkpoint**: User Stories 1 and 2 both work: entries written by US1 can be listed, filtered and paged.

---

## Phase 5: User Story 3 - The log cannot be altered (Priority: P2)

**Goal**: no statement the application can send changes or removes an entry.

**Independent Test**: [quickstart.md](quickstart.md) manual scenario 6 and `tests/audit_append_only.rs`.

- [x] T029 [US3] `services/core-api/tests/audit_append_only.rs` (AUD-005, SC-004): with rows present, `UPDATE audit_log SET kind = 'x'`, `UPDATE` of a single row by id, `DELETE FROM audit_log`, `DELETE` of one row and `TRUNCATE audit_log` each fail with a message containing `AUD-005` and leave every row byte-identical (compare a full dump before and after); `INSERT` still works afterwards; and a grep-style test over `services/core-api/src` asserts no source file contains `UPDATE audit_log` or `DELETE FROM audit_log` outside the migration, so a future change cannot add a route that would be refused only at run time. Add to the test file's header the honest limit from research R4: the table owner can drop the trigger.
- [x] T030 [US3] Run T029. If any statement succeeds, fix the migration from T008 rather than the test.

**Checkpoint**: Stories 1 to 3 hold; the limit of the guard is written in the test and in the README (T034).

---

## Phase 6: User Story 4 - History visibility follows the role (Priority: P3)

**Goal**: a repeatable check that operators and passengers see only what FR-46 allows, honest
about features that are not built.

**Independent Test**: `tests/history_visibility.rs`.

- [x] T031 [US4] `services/core-api/tests/history_visibility.rs` (AUD-010, FR-46): read `access::TABLE` and, for each history producer, assert its access class: `GET /api/v1/tickets` and `GET /api/v1/orders/{id}` are `Pa`; `GET /api/v1/admin/validations` is `Op`; `GET /api/v1/admin/audit` is `Ad`; the notifications inbox routes are `Pa` where they appear in the access matrix document; disruptions and occupancy admin routes are `Op`. A row whose route still returns `501` is reported as `pending` in the test output with its owning feature (007, 008, 004, 005) and counted separately from `checked`; the test fails if a route that is implemented has the wrong class and never prints a pending row as passed. Reference, by name and without copying, the existing two-passenger isolation tests in `tests/own_data.rs` and `tests/purchase_access.rs` and run them as part of this file's documented command. Add `pending` counts to the test's final `println!` so a later feature's PR visibly moves a row from pending to checked. **Done 2026-11-12:** reported 3 checked, 3 pending, 1 outside core-api.
- [x] T032 [US4] Add a comment block at the top of `tests/history_visibility.rs` naming who flips each pending row (007 owner for validations, 008 owner for notifications, 004 and 005 owner for delays and disruptions) so the check is completed as those features land, and note this in the 013 section of the README (T034).

**Checkpoint**: Story 4's check exists and reports truthfully; it is complete only when 007, 008, 004 and 005 are built.

---

## Phase 7: Polish and cross-cutting

- [x] T033 [P] Update `compose.yaml` to give `core-api` `AUDIT_FINGERPRINT_SECRET: ${AUDIT_FINGERPRINT_SECRET:-<development default from T007>}`, as `PURCHASE_FINGERPRINT_SECRET` is given; no real secret is committed.
- [x] T034 [P] Update `README.md`: a row for `AUDIT_FINGERPRINT_SECRET` in the environment table (what it protects, development default refused in production, rotation splits fingerprint grouping), and a short "Audit log" section covering what is recorded, who can read it, that seeded development identities are not audited, that append-only is enforced by triggers and not by database privileges, and that Story 4's check is pending for 007, 008, 004 and 005. Do not describe the log as tamper-proof.
- [x] T035 [P] Update `specs/002-auth-roles-devices/contracts/identity-contract.md` so its `SecurityEvent` section points to `specs/013-audit-and-history/contracts/audit-events.md` for the new fields and kind, and confirm `specs/002-auth-roles-devices/contracts/access-matrix.md` still lists `GET /api/v1/admin/audit` as `Ad` for 013 (FR-46), adding nothing else.
- [x] T036 Run the full set from "Working rules" locally where the toolchain allows, and the container checks from the README: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`. Anything the environment blocks is recorded as unverified, not as passed. **Done 2026-11-12 in the rust:1.93.0-bookworm container against a throwaway PostgreSQL 17, not on the laptop toolchain and not CI:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked` (492 passed, 0 failed) all clean; `python3 -m unittest discover -s tests -p test_services.py` 12 ran, 1 skipped, OK. NOT run: the Compose image build and `docker compose up` stack (the README container checks), `scripts/smoke.py`, `scripts/auth_e2e.py`, GitHub Actions.
- [x] T037 Walk [quickstart.md](quickstart.md) manual scenarios 1 to 7 against Compose and record what each actually showed. Scenario 7 (database outage) is reported as unverified if it cannot be run. **Done 2026-11-12 against the real core-api binary (not a Compose stack) on port 18081 with a throwaway PostgreSQL:** `scripts/audit_e2e.py` scenarios 1 to 5 all passed (36 checks); scenario 6 by psql refused UPDATE, DELETE and TRUNCATE with the AUD-005 message and left 38 entries unchanged; scenario 7 with the database stopped answered 503 to the staff change, recorded nothing, and after the database returned the change succeeded with exactly one entry. Public schedule routes also answered 503 while the database was down; that is feature 001 behaviour, not changed here.
- [x] T038 Update the `docs/evidence/ai-log.csv` row from T002 (or add one per PR) with the checks actually run, failures found and corrections made, and any human review. Do not tick `docs/team-plan.md` boxes on intent: tick Spec when `spec.md` is approved at the `review-spec` gate, Plan when T003's approvals are recorded, and Built only when the implementation is merged to `main` with tests and CI green and the evidence row exists; Dev only after the development deployment exists. **Status 2026-11-12:** two rows (the documentation work and this implementation, with the checks that actually ran) are drafted but not committed, for the same reason as T002; commit them together after #45 merges. **Update 2026-11-16:** the implementation row is committed and PR #68 is merged to `main`; the owner confirmed the merge makes Plan and Built tickable, so `docs/team-plan.md` ticks them. Spec is ticked too: the owner confirmed that `spec.md` merged to `main` with #68 counts as approved by the team. CI for #68 was not inspected in this session.
- [ ] T039 Publish the authorised stack with `but pr new <top-branch> --draft -t` after `but pull --check`; do not use raw Git writes or `gh pr create`. Cite CI only from a real run. **Status 2026-11-12:** not done; publishing needs the user's go-ahead.

---

## Dependencies and execution order

### Phase dependencies

- **Setup (Phase 1)**: none. T003 is a review gate, not a coding step.
- **Foundational (Phase 2)**: needs T001. T004, T005 and T006 are independent of each other; T007
  and T009 are independent; T008 is independent of the Rust edits; T010 needs T004, T008 and T009;
  T011 needs T010.
- **US1 (Phase 3)**: needs Phase 2. It is the MVP.
- **US2 (Phase 4)**: needs Phase 2 and rows to read, so it is tested with seeded rows and does not
  need US1 code, but it is demonstrated end to end only after US1.
- **US3 (Phase 5)**: needs T008 only; it can run beside US1.
- **US4 (Phase 6)**: needs nothing from US1 to US3 but is finished last because it depends on
  other features.
- **Polish (Phase 7)**: after the stories being delivered.

### Within each story

Tests first and failing, then contract types, then the sink and emit sites, then the handler,
then integration. T015 to T020 touch `accounts.rs`, `devices.rs` and `bootstrap.rs`; T015, T016
and T018 all edit `accounts.rs`, so do them in order. T021 comes after every emit site has moved.

### Parallel opportunities

- T004, T005, T006, T007, T008, T009 together.
- T012, T013, T014 together (separate test files).
- T023 and T024 together.
- T033, T034, T035 together.
- US3 (T029) beside US1 once T008 has merged.

### Stack and review order

1. `013-audit-and-history` (spec, plan, tasks) for the `review-spec` and Plan gates.
2. `013-audit-and-history-contract`: T004 to T006, mergeable alone.
3. `013-audit-and-history-write`: T007 to T011, T012 to T022, T029 to T030.
4. `013-audit-and-history-read`: T023 to T028.
5. `013-audit-and-history-verify`: T031 to T032 and Phase 7.

## Implementation strategy

**MVP first**: Phase 1, Phase 2, then US1 (T012 to T022). Stop and validate with the US1 tests and
manual scenarios 1 to 3: at that point every audited change is recorded and the 002 hand-over is
complete, even though nothing can read the log yet.

**Incremental delivery**: add US2 so administrators can use the log, then US3's tests (the
migration already has the guard), then US4's check, then polish. Each story is independently
testable.

## Notes

- A task is done only when its check ran and passed; a blocked check is reported as unverified.
- Proposed architecture is not a stakeholder decision; the Plan gate in T003 decides.
- Later features (001, 005, 006, 010) add their own audit kinds by the rule at the end of
  `contracts/audit-events.md`; no task here edits them.
