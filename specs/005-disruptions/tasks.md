---

description: "Task list for 005-disruptions"
---

# Tasks: Disruptions and Network Editing

**Input**: Design documents from `/specs/005-disruptions/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout, outage and recovery
tests for anything crossing the persistence or messaging boundary, and SC-001 to SC-011 are test
criteria. Write each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). US1 automatic disruptions (P1), US2 passenger
view (P1), US3 staff disruptions and precedence (P2), US4 network editing (P3).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- `DIS-nnn`, `NED-nnn`, `SC-nnn` and `ASM-nn` are from spec.md, `Rn` from research.md
- Constraint text in quotes is copied from [data-model.md](data-model.md) or
  [contracts/](contracts/) and must not be altered

## Path conventions

Existing workspace (plan.md): `crates/contracts/src/`, `services/core-api/src/disruptions/` (new),
`services/core-api/src/network/`, `services/core-api/migrations/`, integration tests in
`services/core-api/tests/*.rs` with helpers in `services/core-api/tests/common/`, end-to-end scripts
in `scripts/`.

## Working rules for every task

- Version control through GitButler (`but`) only (AGENTS.md). Commit or push only when the owner
  asks.
- Branch layout, as 004 did with #65 (documents) and #66 (code): one stack
  `004-live-tracking-delays-impl` → `005-disruptions` (spec, plan, tasks, contracts) →
  `005-disruptions-impl` (code). The 005 documents PR has the 004 branch as its base, and the code
  PR sits above it. The implementation needs `live::store::delay_log_after` and `trip_delay_log`,
  and keeping the documents in the stack keeps `specs/005-disruptions/` in the workspace while
  coding. The restacking is done at T002. This starts before 004 is Built, a deviation recorded in
  plan.md Complexity Tracking; if 004 changes before merging, rebase 005 onto it, and 005 never
  merges before 004. US4 also needs 001b's arrivals (#89): start it after #89 merges and the stack
  is updated with `but pull --check` then `but pull`.
- Before building or running checks, confirm with `but status` that the 005 implementation stack and
  what it sits on are the only applied branches, so checks test this stack alone. Stop and tell the
  owner otherwise.
- All times are UTC in storage and answers carry `*_local` in Europe/Lisbon (NFR-11).
- Never parse a dated trip id; the planned trip id comes from `live_trips.planned_trip_id` (R4).
- The 5-minute threshold is a constant: delay above 300 seconds (D-07, ASM-03).

---

## Phase 1: Setup

**Purpose**: gate, branch and module skeleton

- [ ] T001 Plan-gate approvals (R17): before any PR of this feature merges, obtain one approving review (team plan H4, #88) and record who approved and when in the PR description. The owners named here are still asked to check their parts: Miguel the 23 new rows of `specs/002-auth-roles-devices/contracts/access-matrix.md`, the widening of `audit_log.subject_kind` and the seven audit kinds; Ivo `starts_at` and `ends_at` in `specs/005-disruptions/contracts/events.md`; André `specs/005-disruptions/contracts/http-api.md` (passenger list), ASM-07 and ASM-08; Luís the staff routes in `specs/005-disruptions/contracts/http-api.md` and `contracts/network-editing.md`. Their own approvals are not required. Implementation may proceed on the branch meanwhile; nothing merges until the approving review is in. If it is missing when implementation starts, keep the constitution III row of plan.md Complexity Tracking and name in the PR description which of these checks are still open; if it is in, delete that row
- [X] T002 Restack and create the implementation branch, in this order: (1) only when the owner asks, commit the 005 documents on `005-disruptions` with `but commit -b 005-disruptions`, so nothing is left uncommitted before branches leave the workspace; (2) `but unapply 001b-arrival-departure` (and any other applied branch outside the 004 stack, keeping them for later); (3) `but apply 004-live-tracking-delays-impl`; (4) `but move 005-disruptions --above 004-live-tracking-delays-impl`; (5) `but branch new 005-disruptions-impl --above 005-disruptions`; check with `but status` that the stack is `004-live-tracking-delays-impl` → `005-disruptions` → `005-disruptions-impl` and nothing else is applied, and that `specs/005-disruptions/` is in the workspace; when the documents PR is opened, its base is the 004 branch (`but pr new` from the stack); and re-check that `0009` and `0010` are still free on every remote branch (`git ls-tree --name-only <branch> services/core-api/migrations/` for each `origin/*` branch) and that 004's `live_tracking` migration is numbered below them (R15); record the result in the PR description
- [X] T003 Create `services/core-api/src/disruptions/mod.rs` declaring `rules`, `store`, `worker`, `handlers`, with a `Config` read from `DISRUPTIONS_CLOSE_HOLD_SECONDS` (default `300`) and `DISRUPTIONS_LAG_THRESHOLD_SECONDS` (default `60`), positive integers only, an invalid value stopping `core-api` at startup with a message naming the variable (R16); declare the module in `services/core-api/src/lib.rs` and add the config to `AppState`

---

## Phase 2: Foundational (blocking prerequisites)

**Purpose**: contracts, migration 0009, outbox ordering, audit kinds and route stubs shared by US1
to US3

- [X] T004 [P] Add to `DisruptionChanged` in `crates/contracts/src/core_events.rs` the fields `starts_at: Option<DateTime<Utc>>` and `ends_at: Option<DateTime<Utc>>`, each `#[serde(default, skip_serializing_if = "Option::is_none")]`, keeping `VERSION = 1` (R7); add tests in the same file: round trip with and without both fields, and a version 1 payload without them deserializes with `None`
- [X] T005 [P] Create `crates/contracts/src/disruptions.rs` with the bodies of `specs/005-disruptions/contracts/http-api.md` (`Scope`, `Disruption`, `DisruptionList`, `StaffDisruption`, `StaffList`, `StaffDetail`, `Change`, `DisruptionInput`, `EditInput` with optional `status: "active"`), the limits "1..20" scopes and "1..500 chars" description as constants, and error-code constants `version_conflict`, `dismissed_is_final`, `automatic_already_open`, `already_exists`, `in_use`, `validation_failed`, `invalid_query`; declare it in `crates/contracts/src/lib.rs`; serde tests for every body
- [X] T006 [P] Add to `SecurityEventKind` in `crates/contracts/src/auth.rs` the variants `DisruptionCreated`, `DisruptionEdited`, `DisruptionClosed`, `DisruptionDismissed`, `NetworkItemCreated`, `NetworkItemEdited`, `NetworkItemRetired`, each with a constructor fixing its `before` and `after` shape (R8: disruption values "kind, scopes, period, description, status"; network items a summary `{"edit_id", "fields", "sha256"}`); update the subject-kind list in the doc comment of `AuditSubject` in `crates/contracts/src/audit.rs`; add one row per kind to the table in `specs/013-audit-and-history/contracts/audit-events.md` (013 rule "Adding a kind later"); tests that no constructor can exceed the 4096-byte cap with the maximum input (20 scopes, 500 characters)
- [X] T007 Write `services/core-api/migrations/0009_disruptions.sql` exactly as [data-model.md](data-model.md) "0009": tables `disruptions` (including `CHECK (ends_at IS NULL OR ends_at > starts_at)`, `CHECK ((origin = 'automatic') = (dated_trip_id IS NOT NULL))`, `UNIQUE (created_by, idempotency_key)`, the partial unique index "`UNIQUE (dated_trip_id) WHERE origin = 'automatic' AND status = 'active'`" and the timer indexes), `disruption_scopes` (`PRIMARY KEY (disruption_id, kind, target_id)`, index `(kind, target_id)`), `disruption_changes` with the append-only trigger copied from `0006_audit_log.sql`, `disruption_feed_cursors`, `disruption_feed_pending` with index on `(first_pending_at)`, `disruption_processing` (one row, `CHECK (singleton)`); the trigger `trip_delay_log_marks_pending` (`AFTER INSERT ON trip_delay_log FOR EACH ROW`; new row `latest_seq = NEW.seq`, `first_pending_at = NEW.created_at`; on conflict `latest_seq = greatest(latest_seq, EXCLUDED.latest_seq)`, `first_pending_at` kept); the backfill as a SQL function `disruption_feed_backfill()` (one row per trip in `trip_delay_log` with `max(seq)` and `min(created_at)`, `INSERT ... ON CONFLICT DO NOTHING`) that the migration calls; and the widening of the `audit_log.subject_kind` `CHECK` to add `disruption`. A header comment states that it must be numbered after 004's `live_tracking` migration (R15) and that its trigger runs inside 004's transaction (R2)
- [X] T008 Add `enqueue_now` to `services/core-api/src/outbox.rs`: same as `enqueue` but the row's `created_at` is `clock_timestamp()`, to be called after the disruption row lock is held (R7, DIS-018); unit-level test in `services/core-api/tests/disruptions_events.rs` that two transactions on one disruption, the first started later but locking first, publish in lock order
- [X] T009 Map the seven new kinds to their subject kinds (`disruption`; `line`, `stop`, `variant`, `timetable`, `trip`) in `subject_kind` of `services/core-api/src/audit.rs`; test in `services/core-api/tests/audit_write.rs` that each of the four disruption kinds is stored and read back by `GET /api/v1/admin/audit`; the three network kinds need the `subject_kind` values added by `0010` (T033) and are tested in T030
- [X] T010 Create `services/core-api/src/disruptions/store.rs` with: row types for `disruptions`, `disruption_scopes`, `disruption_changes`; `lock_disruption` (`SELECT ... FOR UPDATE`); `record_change` (history row); `publish_if_changed`, which compares status, period and scopes with the `published_*` columns, builds `DisruptionChanged` from the stored row (`delay_minutes` = `ceil(delay_seconds / 60)` for `origin = automatic`, taken over or not, absent for `origin = operator`) and calls `outbox::enqueue_now` only when they differ, then updates `published_*` (DIS-007, DIS-015, DIS-016); for an automatic disruption never published (`published_status` null) it enqueues nothing unless the disruption is active with no close pending, and never enqueues its close (R3 "Never published yet"), so every caller (T017, T018, T026, T028) follows the same rule
- [X] T011 Add the four new disruption rows of `specs/005-disruptions/contracts/http-api.md` to `services/core-api/src/access.rs` as `Op` stubs returning `501` naming FR-37 (import `put`), update its inline expectations table, and add the rows to `specs/002-auth-roles-devices/contracts/access-matrix.md`; `services/core-api/tests/access_matrix.rs` passes with the new rows for anonymous, passenger, device, operator and admin callers

**Checkpoint**: migration applies on top of 004, contracts compile,
`cargo test -p core-api --test live --locked` still passes (R2 coupling)

---

## Phase 3: User Story 1 - A late trip becomes a disruption on its own (Priority: P1) 🎯 MVP

**Goal**: automatic disruptions open above 5 minutes, close after the 5-minute hold or at the last
stop, and publish only passenger-visible changes

**Independent Test**: drive a dated trip's delay through 240, 301, 420, 300 with redelivered copies,
end the trip, and check disruptions, history and outbox rows (spec Story 1)

### Tests for User Story 1

- [X] T012 [P] [US1] Unit tests in `services/core-api/src/disruptions/rules.rs` (`#[cfg(test)]`) for the pure state machine: a crossing is "a delay change that takes the trip's current delay from 300 seconds or less, or unknown, to more than 300 seconds" (DIS-003); 299, 300, 301; unknown and negative delays; hold started by a delay at or below 300 and by `trip_ended` with `silence` or `vehicle_moved_on`, cancelled by a crossing, completed when entry times pass the hold; `last_stop` closes at once; reopen of the same id after a telemetry close (hold end, last stop) and a new disruption after an operator close, a closed takeover or `replaced_by`; no open after a dismissal; DIS-026 blocks only for an operator `cancellation` or `delay` with the trip's planned trip id and a period covering the entry time; net result of a batch (SC-001, SC-010)
- [X] T013 [P] [US1] Feed tests in `services/core-api/tests/disruptions_feed.rs`: an insert into `trip_delay_log` marks the trip in the same transaction and a rolled-back insert leaves no mark; the seq-11 race on two connections (005 has read to 10, 004 commits 11 before the conditional delete): the mark stays with `latest_seq` 11 and `first_pending_at` moves to 11's `created_at`; a worker stopped while entries for an open automatic disruption commit with `created_at` days in the past, then restarted: they are applied and it closes; 150 unread entries applied in one transaction; two workers in parallel apply each entry once (`SKIP LOCKED`); a crash before commit leaves cursor and mark unchanged; backfill: insert entries, delete their marks, call `disruption_feed_backfill()` and expect one mark per trip with `max(seq)` and `min(created_at)` (R2; no partial migration run, since `sqlx::migrate::Migrator`'s fields are `#[doc(hidden)]` and semver-exempt in sqlx-core 0.8.6)
- [X] T014 [P] [US1] Scenario tests in `services/core-api/tests/disruptions_auto.rs` for every row of quickstart section 2 (Story 1 scenarios 1 to 11): one disruption and one `active` outbox row on 240 to 301 with scope the planned trip id and `source` telemetry; 20 changes above 300 add no outbox row (SC-005); dip within the hold publishes nothing; completed hold publishes one `closed` and a later 305 reopens the same id; `silence` then `trip_activated` at 320 within the hold publishes nothing; a backlog that opens and closes publishes nothing (DIS-007); a backlog 301 then 250 read in one batch, never published, publishes nothing while the hold runs, nothing when it completes, and `active` if a later 320 cancels it (R3 "Never published yet"); without any backlog, 301 then 250 applied in the same worker pass also publishes nothing, which is intentional (DIS-007) and fixed by this test; a reopen after a completed hold keeps the id, sets `starts_at` to the reopen time and clears `ends_at`, with the earlier period in `disruption_changes`; the generated description is "Trip delayed by more than 5 minutes." and `delay_minutes` is rounded up
- [X] T015 [P] [US1] Event tests in `services/core-api/tests/disruptions_events.rs`: outbox payloads deserialize as `DisruptionChanged` version 1 with `starts_at` set and `ends_at` set on the closed event; with NATS stopped, disruptions are still created and every event is published after NATS returns (count before and after, SC-009, NFR-13)

### Implementation for User Story 1

- [X] T016 [US1] Implement `services/core-api/src/disruptions/rules.rs`: input the stored disruption state, the trip's last known delay, the blocking facts (dismissed, operator cancellation or delay covering a time, taken over) and the ordered feed entries; output the new state, the history changes and whether a close is pending, with no I/O (R3, R4); a reopen sets `starts_at` to the reopening entry's `created_at` and clears `ends_at` (owner decision at analysis)
- [X] T017 [US1] Implement the per-trip transaction in `services/core-api/src/disruptions/store.rs`: insert the cursor row if missing and lock it `FOR UPDATE SKIP LOCKED`; read with `live::store::delay_log_after` from the cursor until no entry is left; read `live_trips.planned_trip_id`; run `rules`; write the disruption (relying on the partial unique index; `version` bumped only when the status changes, never for a change of only `delay_seconds` or `close_pending_since`, R5), its scope `trip`, history, `publish_if_changed` (T010, including the never-published rule); update `disruption_feed_cursors` (`last_seq`, `last_delay_seconds`); as the last statement `DELETE FROM disruption_feed_pending WHERE dated_trip_id = $1 AND latest_seq <= $cursor`, and when it deletes nothing set `first_pending_at` to the `created_at` of the first entry above the cursor; never lock the pending row earlier (R2)
- [X] T018 [US1] Implement `services/core-api/src/disruptions/worker.rs`: a pass about every second that reads `disruption_feed_pending` ordered by `first_pending_at` and runs T017 per trip, then the hold timer (close active automatic disruptions not taken over whose `close_pending_since` is older than `DISRUPTIONS_CLOSE_HOLD_SECONDS` by `now()`, cause `hold_end`, published through `publish_if_changed`, so a disruption never published closes with no event), then writes `disruption_processing.last_pass_at` and `last_entry_at`; log each failure with `tracing::warn!` and the reason, and retry next pass; start it in `services/core-api/src/main.rs` next to the outbox relay
- [X] T019 [US1] Run `cargo test -p core-api --test live --locked` with `0009` applied and record the result in the PR description (R2: the trigger runs inside 004's transaction)

**Checkpoint**: US1 complete; automatic disruptions exist and are published

---

## Phase 4: User Story 2 - Passengers see what is disrupted (Priority: P1)

**Goal**: a public list of current and upcoming disruptions with widened filters and the out-of-date
flag

**Independent Test**: insert one automatic and three operator disruptions (current, upcoming,
closed) and read the list with each filter (spec Story 2)

### Tests for User Story 2

- [X] T020 [P] [US2] Tests in `services/core-api/tests/disruptions_read.rs`: Story 2 scenario 2 exactly (U1 diversion, cancellation of a U1 trip calling at P, closure of P, S1 delay, filtered by P, by U1 and by the trip); each disruption listed once; two filters and unknown parameters answer `400 invalid_query`; unknown or retired line, stop or trip answers `404`; closed and dismissed not listed, upcoming listed; an automatic disruption never published (`published_status` null, for example while its first hold runs) is not listed to passengers but is listed by `GET /api/v1/admin/disruptions` (DIS-019); no delay figure in the passenger body (DIS-020); a description with markup returned unchanged; database stopped answers `503 database_unavailable`, never an empty list (DIS-024); `automatic_may_be_out_of_date` false with an empty pending table, true with the worker stopped past the threshold or with a mark whose `first_pending_at` is older than the threshold, while `/readyz` stays ready (DIS-027, SC-011); a failing worker does not affect `GET /api/v1/lines`

### Implementation for User Story 2

- [X] T021 [US2] Implement the passenger query in `services/core-api/src/disruptions/store.rs`: one `REPEATABLE READ, READ ONLY` transaction; `status = 'active'` and `ends_at` null or in the future; automatic disruptions only when `published_status IS NOT NULL` (DIS-019); filter widening over in-service `route_variants`, `variant_stops`, `planned_trips` and `stop_times` as in contracts/http-api.md; newest `starts_at` first; opaque cursor; `limit` 1..100, default 50
- [X] T022 [US2] Implement the processing status in `services/core-api/src/disruptions/store.rs`: behind or stopped when `last_pass_at` is null, or `now() - last_pass_at` or `now() - min(disruption_feed_pending.first_pending_at)` is above `DISRUPTIONS_LAG_THRESHOLD_SECONDS` (R10); not used by `/readyz`
- [X] T023 [US2] Implement `list_public` in `services/core-api/src/disruptions/handlers.rs` answering `DisruptionList` with `starts_local`/`ends_local` (reuse the Europe/Lisbon formatting of `services/core-api/src/network/time.rs`), and replace the `GET /api/v1/disruptions` stub in `services/core-api/src/access.rs` (access `P`)

**Checkpoint**: US1 and US2 together are the MVP: automatic disruptions are visible and notified

**Implementation notes (Phases 1 to 4, 2026-11-29)**:

- The integration tests are one binary, `services/core-api/tests/disruptions/` (`main.rs` with the
  modules `feed`, `auto`, `events`, `read` and `support`), not the separate
  `tests/disruptions_*.rs` files named above. Reason: 004 merged its tests into one binary because
  separate binaries filled the CI runner's disk on #66 (`tests/live/main.rs`).
- T015's NATS-outage half (every event published after NATS returns) needs a running relay and
  stream. As in the purchase tests, the outbox is only a table here; the case is checked by the
  Compose scenario (T040, done 2026-11-30, see Phase 7 notes). What runs here: payloads, period
  fields, event ids, and events waiting in the outbox with no relay.
- `0009` allows `ends_at = starts_at` for automatic disruptions only: 004 logs `delay_changed` and
  `trip_ended` for a last stop in one transaction with one `created_at`, so a disruption can open
  and close at the same instant. Staff input keeps `ends_at > starts_at` (DIS-008).
- Scope ids are limited to 64 characters (`MAX_SCOPE_ID_CHARS`, `disruption_scopes` `CHECK`) so a
  disruption's audit values stay under the 4096-byte cap at 20 scopes and 500 characters; the
  contract test checks the largest case. Refusing control characters in descriptions (other than a
  newline) belongs to the staff create and edit validation, T025 and T026.
- History rows are written when the status or the period changes, not for a delay-only change
  (one per stop otherwise); the delay is in 004's stop events.
- The hold timer skips a trip that still has unread feed entries recorded within the hold, so a
  backlog that would cancel the close is applied first.
- Owner decision after Phase 4 (2026-11-29): a trip ended by silence or by its vehicle moving on
  counts as having an unknown delay for DIS-003, so a reactivation above 300 seconds after the
  close reopens the disruption; the dismissal block and DIS-026 still apply. Covered by three rule
  tests in `rules.rs` and two scenario tests in `tests/disruptions/auto.rs`.

---

## Phase 5: User Story 3 - Staff create, edit, extend, close and dismiss disruptions (Priority: P2)

**Goal**: operator disruptions, operator precedence over telemetry, audit, timers for periods

**Independent Test**: spec Story 3 independent test, plus quickstart section 3

### Tests for User Story 3

- [X] T024 [P] [US3] Tests in `services/core-api/tests/disruptions_operator.rs` for every item of quickstart section 3: takeover stays active and blocks new automatic ones until closed (DIS-003, DIS-010); operator close then a new crossing opens a new id (Story 3 scenario 13); dismissal is final (`409 dismissed_is_final` on `PUT`, close and reactivation) and blocks the dated trip; an operator cancellation or delay on the trip blocks crossings and closes an open automatic one with cause `replaced_by` at creation and when its `starts_at` is reached (DIS-026, DIS-028, Story 3 scenarios 14 to 16); upcoming or ended cancellation and diversion or `other` do not block; editing a never-published automatic disruption during its hold clears the hold and publishes `active`, while closing or dismissing a never-published one publishes nothing (DIS-007, DIS-010); a telemetry change of status between read and save (for example a telemetry close) gives `409 version_conflict` with the current body, while a telemetry change of only the delay or the pending hold does not, and the save applies (DIS-011); two saves of one version give one `200` and one `409`; a repeat of an applied edit gives `200` and writes nothing; repeated create with one `Idempotency-Key` gives one disruption, one audit entry, one event, and a different body `409 idempotency_conflict`; period end closes with one event; each applied staff change has one audit entry with before and after, refused ones none (DIS-014, SC-003, SC-004); operator closes automatic A, a crossing opens B, reactivating A answers `409 automatic_already_open` with B's id and changes nothing (DIS-009); no route deletes a disruption, and `UPDATE` or `DELETE` on `disruption_changes` is refused by its guard (DIS-023); a trip cancellation closes the active automatic disruption of the planned trip's dated trip also when that trip has ended and is in its hold (R4, DIS-028)

### Implementation for User Story 3

- [X] T025 [US3] Implement `create` in `services/core-api/src/disruptions/handlers.rs`: required `Idempotency-Key` (UUID, `contracts::api::IDEMPOTENCY_KEY_HEADER`) with `request_sha256` of the canonical body (R6); validation "1..20" scopes naming in-service items, "1..500 chars" description, `ends_at > starts_at`; insert with `origin` operator, `source` operator, `operator_controlled` true, `start_applied = (starts_at <= now())`; audit `disruption_created` through the sink on the same connection; `publish_if_changed`; when it is a `cancellation` or `delay` with a `trip` scope and has started, close, in the same transaction, every active automatic disruption not taken over of a dated trip of that planned trip, running or ended and in its hold, with cause `replaced_by` (DIS-028, R4)
- [X] T026 [US3] Implement `edit` (`PUT`), `close` and `dismiss` in `services/core-api/src/disruptions/handlers.rs`: lock the row; `dismissed` answers `409 dismissed_is_final`; values equal to the stored ones answer `200` with nothing written; otherwise check `expected_version` (`409 version_conflict` with the current `StaffDisruption`), apply, set `operator_controlled` and `source = operator`, clear `close_pending_since` (DIS-010), bump `version` (R5: staff changes always bump it), history, audit (`disruption_edited`, `disruption_closed`, `disruption_dismissed`), `publish_if_changed`; reactivation of a closed one through `"status": "active"`, refused with `409 automatic_already_open` and `newer_id` while a newer automatic disruption of the same dated trip is active (checked before the write, R5); an edit that makes a trip cancellation or delay active applies DIS-028
- [X] T027 [US3] Implement `list_staff` and `get_staff` in `services/core-api/src/disruptions/handlers.rs` with the filters of contracts/http-api.md (`status`, `origin`, `source`, `scope_kind` with `scope_id`, `from`, `to`, `limit`, `cursor`), the `processing` object (`last_pass_at`, `last_entry_at`, `oldest_pending_at` = `min(first_pending_at)`) and the history
- [X] T028 [US3] Add the period timers to `services/core-api/src/disruptions/worker.rs`: close active disruptions with `ends_at <= now()` (cause `period_end`, DIS-012); for operator cancellations or delays with `start_applied = false` and `starts_at <= now()`, apply DIS-028 and set `start_applied`; respect the takeover and dismissal rules of R4
- [X] T029 [US3] Replace the `501` stubs of `GET`, `POST /api/v1/admin/disruptions`, `GET`, `PUT /api/v1/admin/disruptions/{id}`, `POST .../{id}/close` and `.../{id}/dismiss` in `services/core-api/src/access.rs` with the handlers (access `Op`); `services/core-api/tests/access_matrix.rs` still passes

**Checkpoint**: US1 to US3 complete; FR-14 and FR-37 delivered

**Implementation notes (Phase 5, 2026-11-29)**:

- T024's tests are the `operator` module of `services/core-api/tests/disruptions/`. They were
  written before the handlers: 19 of the 20 failed first (the routes answered `501`), and the 20th
  (passenger and anonymous refusals) passed because the access layer already existed. One test
  (`upcoming_or_ended_cancellations_and_diversions_do_not_block`) first passed vacuously, since no
  create succeeded; it now checks each create's `201` and was seen failing.
- The staff operations are in a new `services/core-api/src/disruptions/staff.rs` (create, edit,
  close, dismiss, the replacement of DIS-028, the period timers and the staff list); the routes are
  in `handlers.rs`.
- A test found that an edit changing only the description published nothing (`publish_if_changed`
  compares status, period and scopes). DIS-015 publishes every operator edit, so an applied staff
  edit now always publishes (`store::publish(.., staff_edit: true)`).
- Two tests were added after the code, for Story 3 scenario 7 (extending a closed automatic
  disruption) and the device half of scenario 10; the first was checked against a mutation that
  refuses reactivation, which three tests caught.

---

## Phase 6: User Story 4 - Staff maintain the network (Priority: P3)

**Goal**: staff create, edit and retire network items, validated, audited and kept across snapshot
loads

**Independent Test**: spec Story 4 independent test, plus quickstart section 6. Starts after #89
merges (Working rules)

### Tests for User Story 4

- [X] T030 [P] [US4] Tests in `services/core-api/tests/network_edit.rs` for every item of quickstart section 6: create a stop and a variant through it; a sixth line accepted; retire one of the five lines with no in-service variant; edit a trip's times and see them in consultation while stored stop events keep their scheduled times (SC-008; that later stop events compare with the new times is 004's behaviour, covered by 004's test `a_schedule_edit_never_changes_stored_events` in `services/core-api/tests/live/delay.rs`); a stop time above 36:00:00 is refused with `422`; each 001 and 001b check refuses a bad edit with `422 validation_failed` and its problem list and no audit entry (SC-007); `409 in_use` listing users; `409 version_conflict`; repeat of an applied edit `200` with nothing written; create with an existing id and identical values `200`, other values `409 already_exists`; a reader during an edit sees all or nothing; each applied edit writes one audit entry and one `network_edits` row with full before and after, and each of `network_item_created`, `network_item_edited` and `network_item_retired` is read back by `GET /api/v1/admin/audit` (moved from T009); `GET /api/v1/network/sources` shows `staff_edits` after the first edit and `null` before
- [X] T031 [P] [US4] Load tests in `services/core-api/tests/network_load.rs`: after staff edits, a changed snapshot overwrites the items it contains and keeps staff-created items in service; a snapshot that would retire a stop used by an in-service staff variant is refused naming both, and previous data stays; loading the same snapshot again changes nothing (NED-009, R12); a staff edit read before a load that changed the item and saved after it answers `409 version_conflict` (NED-008)
- [X] T032 [P] [US4] Extend `services/core-api/tests/access_matrix.rs` for the 19 network routes of contracts/network-editing.md and the removed `POST /api/v1/admin/schedules`

### Implementation for User Story 4

- [X] T033 [US4] Write `services/core-api/migrations/0010_network_editing.sql` as [data-model.md](data-model.md) "0010": `lines.in_service boolean NOT NULL DEFAULT true` and `timetables.in_service boolean NOT NULL DEFAULT true`; on `lines`, `stops`, `route_variants`, `timetables`, `planned_trips` the columns "`origin text NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff'))`" and "`version integer NOT NULL DEFAULT 1`"; `network_edits` with the append-only trigger; the `source_records` row `staff-edits`; widening of `audit_log.subject_kind` to add `line`, `stop`, `variant`, `timetable`, `trip`
- [X] T034 [P] [US4] Create `crates/contracts/src/network_edit.rs` with the bodies of contracts/network-editing.md (`LineInput`, `StopInput`, `VariantInput`, `TimetableInput`, `TripInput` with `departure_local_time` and nullable `arrival_local_time` as "HH:MM:SS" elapsed from the service date's midnight, "00:00:00 to 36:00:00" (the 001 storage limit, `elapsed_seconds` 0..129600), `Item`, `Edit`, `Problem` reused from the 001 load); declare it in `crates/contracts/src/lib.rs`; serde tests
- [X] T035 [US4] Add a rules flag to `services/core-api/src/network/validate.rs` (`staff_edit: bool`) that skips `check_lines` and nothing else (R11, Clarifications 2026-11-29); unit tests that a sixth line passes with the flag and fails without it, and that every other check still applies
- [X] T036 [US4] Implement `services/core-api/src/network/edit.rs`: one transaction per request taking `pg_advisory_xact_lock(network::load::LOCK_KEY)`; read the stored network into a `Snapshot`; apply the create, edit or retire; validate with `staff_edit = true` (`422 validation_failed` with the problems); identifiers per the 001 rules, unique across retired items; create idempotent by id; `expected_version` check; retire refused with `409 in_use` and `used_by`; write only the touched rows with `origin = 'staff'` on create and `version + 1`; one `network_edits` row and one audit entry per applied change (NED-001 to NED-008)
- [X] T037 [US4] Change `services/core-api/src/network/load.rs`: upserts set `origin = 'snapshot'` and bump `version` on rows whose values change (NED-008, R12); retire only absent rows with `origin = 'snapshot'` (lines included, using `lines.in_service`); delete and rewrite `variant_stops` and `stop_times` only for snapshot rows; refuse the snapshot with a problem naming both items when it would retire an item an in-service staff item uses (R12)
- [X] T038 [US4] Change `services/core-api/src/network/query.rs`: passenger queries exclude lines and timetables with `in_service = false` (a retired line answers `404`; trips of a retired timetable are not listed); `GET /api/v1/network/sources` gains `staff_edits { count, last_edited_at, last_edited_local, note }` or `null`, with note "Staff have edited the network after the snapshot was loaded; the audit log records each change." (R14); record the additive field in `specs/001-network-and-schedules/contracts/http-api.md`
- [X] T039 [US4] Add the network routes to `services/core-api/src/access.rs` (`POST /api/v1/admin/lines` replaces its stub; 19 new `Op` rows; remove `POST /api/v1/admin/schedules`) with handlers calling `network::edit`, and the same rows in `specs/002-auth-roles-devices/contracts/access-matrix.md`

**Implementation notes (Phase 6, 2026-11-30)**:

- Started before #89 merged, by the owner's decision: 001b's branch was restacked below the 005
  stack, so the arrivals are in the workspace (Working rules).
- T030 to T032 were written before the code. All 19 new tests failed first: the routes answered
  `404` or the `501` scaffold, `network_edits` did not exist, and `staff_edits` was missing. T034's
  and T035's tests were seen failing to compile before their code. Two tests were added after the
  code (`a_variant_edit_moves_its_trips_to_the_new_stops`,
  `a_staff_trip_follows_a_stop_the_snapshot_replaces_on_its_variant`), each checked against a
  mutation that skips the stop update, which it caught.
- Owner decisions of 2026-11-30, recorded in data-model.md and contracts/network-editing.md:
  `variant_stops.position_relation` is nullable for staff variants only (trigger), and the
  staff-edit rules accept a position without a relation, which widens T035's flag beyond
  `check_lines`; the `staff-edits` source record is created by the first staff timetable, not by
  `0010` (T033 said the migration), so the upgrade changes no answer; the timetables `UNIQUE`
  becomes a unique index `WHERE in_service`, and a snapshot that would put a timetable in service
  where an in-service staff timetable holds the combination is refused naming both.
- Choices made here, for review: a line's `in_use` lists its in-service timetables as well as its
  variants; an edit may not move a trip to another variant or timetable, nor change the line, day
  type or kind of a timetable with trips (NET-021: those trips would change identity), nor change
  a retired item (`422 invalid_request`); a variant loaded from the snapshot may not get a stop
  position no source supports (`422 validation_failed`); a line code is unique across retired
  lines too; identifiers are 1 to 64 characters.
- The load also validates the merged network (snapshot and staff items) with the staff-edit rules
  after writing, so a snapshot that breaks a staff trip on one of its variants (a stop count
  change) is refused; absent snapshot timetables are retired before the upsert, so the snapshot
  can rename a timetable. A variant edit, and a load, move the in-service trips of a variant to its
  new stops at the same positions.
- The first load after `0010` raises the five seeded lines to version 2, because the snapshot
  changes their values; rows inserted by a load start at version 1.
- The disruption scope checks for a line (`staff.rs`, `store.rs`) now require it in service, so a
  retired line answers as unknown there too.

**Checkpoint**: all four stories complete

---

## Phase 7: Polish and cross-cutting concerns

- [X] T040 [P] Write `scripts/disruptions_e2e.py`: on Compose, delay a bus by more than 5 minutes through the simulator control API, then check the passenger list, the staff list and, with notifications running, the inbox entry (008); record the time from the stop event to the list entry for SC-002, or print `not measured` when a step cannot run
- [X] T041 [P] Document `DISRUPTIONS_CLOSE_HOLD_SECONDS` and `DISRUPTIONS_LAG_THRESHOLD_SECONDS` with their defaults and meaning in `README.md`
- [X] T042 [P] Prepare the 004 contract line for the 004 branch's final rebase: "each insert into `trip_delay_log` also marks its dated trip pending for 005, in the same transaction (005 migration `0009`)", to be added to `specs/004-live-tracking-delays/contracts/delay-feed.md` on `004-live-tracking-delays` (plan.md), and list it in the PR description; do not edit it from this branch
- [X] T043 [P] Write the 008 notice for the PR description: `starts_at` and `ends_at` added to `DisruptionChanged`, version 1, and the publication rules of `specs/005-disruptions/contracts/events.md` (ASM-06); record in the PR whether 008 (Ivo) has a consumer test deserializing payloads with and without `starts_at` and `ends_at` (constitution III, consumer side), and if not, the date it was asked for
- [X] T044 Run every check of quickstart sections 1 to 7 (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo build --workspace --locked`, `cargo test -p core-api --test live --locked`, `docker compose up --build -d --wait` with a distinct `-p` and `IMAGE_TAG`, `python3 scripts/smoke.py`, `python3 scripts/disruptions_e2e.py`) and record each result; anything blocked by the environment is reported as unverified
- [X] T045 Append one row to `docs/evidence/ai-log.csv` with the real checks, failures, corrections and the owner's review; elapsed times `not measured` unless measured
- [X] T046 Before merging, re-check the migration numbers (R15): if `0009` or `0010` is taken on `main`, or 004's migration was renumbered above them, renumber 005's files so they stay after 004's, never after merging

**Implementation notes (Phase 7, 2026-11-30)**:

- Started after `but pull` put the stack on `main` with 004 merged (#65, #66): the two 004 branches
  were integrated, and the 005 commits rebased with identical patches.
- T040: `scripts/disruptions_e2e.py`. The simulator's fault route still answers `501` on `main` (its
  control API is in #56), so the bus is delayed by posting a stop event through the gateway, as
  `scripts/live_e2e.py` does (owner's instruction). Notifications on `main` answers `501` for its
  inbox and does not consume disruption events (FR-33, FR-34), so the inbox check prints "not
  verified" and the script exits 2. Two runs on Compose (`-p metro-005`, `IMAGE_TAG=005`): 0
  failed, 1 not verified each; SC-002 measured 1.1 s and 0.8 s from the stop event to the list entry
  (illustrative target 10 s); with NATS and notifications stopped, an operator disruption was
  created, listed and closed, its two events waited in the outbox and were published after NATS
  returned. This closes T015's NATS half.
- T041: a "Disruptions" section in `README.md` with both settings and the script.
- T042: 004 is on `main`, so the line is guarantee 6 of
  `specs/004-live-tracking-delays/contracts/delay-feed.md`, edited on this branch (owner's
  instruction, replacing "do not edit it from this branch"). The PR-description line is drafted for
  the owner, not posted.
- T043: the 008 notice is already in the #90 description. #83 (008) holds documents only and has no
  consumer test for `starts_at` and `ends_at`, and `specs/008-notifications-inbox/contracts/events.md`
  does not list them; the request to Ivo is drafted as a #83 comment for the owner, not sent, so no
  date asked is recorded yet.
- T044: `cargo fmt --check` and Clippy `-D warnings` clean; `cargo test --workspace --locked
  --no-fail-fast` 57 suites, 749 passed, 0 failed (live binary 62, disruptions 85); `cargo build`;
  Compose up with migrations 1 to 10, `smoke.py` passed, `disruptions_e2e.py` as in T040.
- T046: on `main` (`81d5161`) the migrations are `0001` to `0008`, so `0009` and `0010` are free.
  Of the open PRs only #77 adds one (`0007_ticket_validation.sql`, which clashes with `main`'s
  `0007` and renumbers when it merges). Repeat before merging if `main` moves.
- Mutation testing with cargo-mutants 27.1.0 (owner-authorised) on
  `services/core-api/src/disruptions/`, 295 mutants. First run with 3 jobs and only the
  `disruptions` binary: 176 caught, 59 missed, 18 timeouts, 42 unviable, in 1 h 35 min. sqlx 0.8
  names test databases after the test, so parallel jobs running one test drop each other's
  database: a 3-job "caught" can be a collision, not a failing assertion (two such were found). A
  1-job run was stopped by the owner at 150 of 295 (122 caught, 12 missed, 16 unviable, 1 h 56 min);
  it found the two collisions (the `telemetry` and `line` arms of the staff query). Across the runs
  63 distinct mutants survived: 10 are caught by the library unit tests (`mod.rs`, `rules.rs`, one
  `||` in `parse_passenger_query`; re-checked with the library tests, which use no database); 47 are
  caught by 19 tests added to `tests/disruptions/` (`operator`, `auto`, `read`), each shown by
  re-running only the survivors with 1 job (48 of 49 caught in 22 min); 6 are equivalent:
  `unauthenticated` (the access layer guarantees an account and role on staff routes), and five
  `||` to `&&` in `publish`, `apply_trip` and `update_automatic`, because an automatic
  disruption's period only changes together with its status (rules: close sets status and end,
  reopen sets status, start and end), timers never change an operator disruption's period, and only
  staff edits (which always publish) change scopes. One test added while checking, a period that
  ends on its own, covers a case the existing period test bypassed by moving `ends_at` in SQL.
- [ ] T047 When the reviews of T001 are in, tick 005 Spec and Plan in `docs/team-plan.md` in the PR that delivers them, and Built only after the implementation merges with CI green and the evidence row (team plan, Progress tracker)

---

## Dependencies and execution order

```text
Phase 1: T001 (gate, runs alongside) ; T002 → T003
  └─ Phase 2: T004, T005, T006 in parallel ; T007 → T008, T009, T010 ; T011
       ├─ US1 (Phase 3): tests T012–T015 → T016 → T017 → T018 → T019
       │    └─ US2 (Phase 4): T020 → T021 → T022 → T023   (reads US1's tables; tests can seed rows directly)
       ├─ US3 (Phase 5): T024 → T025 → T026 → T027 → T028 → T029   (needs T010; T028 extends T018)
       └─ US4 (Phase 6, after #89 merges): T030–T032 → T033 → T034 → T035 → T036 → T037 → T038 → T039
            └─ Polish (Phase 7): T040–T043 in parallel ; T044 → T045 ; T046 ; T047
```

- US1 and US2 are both P1 and form the MVP. US2 can be built in parallel with US1 against rows its
  tests insert.
- US3 depends on Phase 2 only, but its timer task T028 edits the worker from T018.
- US4 is independent of US1 to US3 and waits for #89 (001b arrivals).
- T007 must apply after 004's migration; T019 proves 004 still passes with it.

## Parallel examples

- **Foundational**: T004, T005 and T006 together (three contract files).
- **US1 tests**: T012, T013, T014 and T015 together (four files).
- **After Phase 2**: US1 (T012–T018) alongside US2 tests (T020) and US3 tests (T024).
- **US4 tests**: T030, T031 and T032 together.
- **Polish**: T040, T041, T042 and T043 together.

## Implementation strategy

1. **MVP (US1 + US2)**: Phases 1 to 4. Automatic disruptions from the delay feed, the pending mark,
   the hold, net publishing, the event with its period, and the passenger list. With 008 this
   already delivers FR-14's automatic half, FR-02's delay part and FR-34's disruption notices.
2. **US3**: operator disruptions and precedence (FR-14's operator half, FR-37).
3. **US4**: network editing (FR-36), after #89; it can be a separate PR on its own migration `0010`.
4. **Polish**: end-to-end script, documentation, contract notices for 004 and 008, checks, evidence
   row, migration re-check, tracker ticks.
