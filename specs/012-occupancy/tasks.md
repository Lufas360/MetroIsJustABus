---

description: "Task list for 012-occupancy"
---

# Tasks: Occupancy

**Input**: Design documents from `/specs/012-occupancy/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, out-of-order, outage and
recovery tests for anything that crosses the persistence or messaging boundary. SC-001 to SC-008
are test criteria. Write each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md):

- US1 derivation from door counts (P1)
- US2 staff exact view (P1)
- US3 passenger level (P1)
- US4 live level (P2)
- US5 bus capacity (P2)
- US6 ticketing independence (P2)
- US7 fare-evasion report (P3, stretch)

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- `OCC-nnn`, `SC-nnn` and `ASM-nn` are from spec.md, `Rn` from research.md
- Constraint text in quotes is copied from [data-model.md](data-model.md) or
  [contracts/](contracts/) and must not be altered

## Path conventions

The workspace already exists (plan.md):

- `crates/contracts/src/`
- `services/core-api/src/occupancy/` (new) and `services/core-api/src/live/`
- `services/core-api/migrations/`
- integration tests in one binary, `services/core-api/tests/occupancy/` (a `main.rs` plus one
  module per group, as `tests/live/`), with helpers in `services/core-api/tests/common/`
- end-to-end scripts in `scripts/`

## Working rules for every task

- Version control through GitButler (`but`) only (AGENTS.md). Commit or push only when the owner
  asks.
- Branch layout, as in 004 and 005: `012-occupancy` holds the spec, plan, contracts and tasks, and
  `012-occupancy-impl` holds the code, stacked above it (T002). Both are based on `develop` (ADR
  0005). The documents PR and the code PR both target `develop`, through the stack.
- Building waits for the team plan's gate "003 Built" (plan.md Complexity Tracking), unless the owner
  decides otherwise and records it there.
- Before building or running checks, confirm with `but status` that only the 012 stack is applied,
  so the checks test this stack alone. Stop and tell the owner otherwise.
- All times are stored in UTC (NFR-11).
- No public answer or live event may contain `raw_count`, `capacity`, `seated`, `out_of_range`,
  `flagged` or `flagged_counts` (OCC-009).
- Never use the position watermark or any lower-sequence rule to drop a count
  ([occupancy-consumer.md](contracts/occupancy-consumer.md), "Late counts").
- 012 writes only its own tables, `telemetry_inbox`, `telemetry_anomalies` and `audit_log` (R14).

---

## Phase 1: Setup

**Purpose**: gate, branch and module skeleton

- [X] T001 Plan-gate approval (done: Luís approved #112 on 2026-12-05; merged into `develop`) (owner decision at plan review, 2026-12-05). Before any PR of this
  feature merges, obtain one approving review (team plan H4, #88) and record who approved and when
  in the PR description.
  - The owners named here are still asked to check their parts:
    - **Miguel**: the four new rows of `specs/002-auth-roles-devices/contracts/access-matrix.md`
      (trip history, capacity `GET` and `PUT`, report); `BusCapacityChanged` in
      `crates/contracts/src/auth.rs`; the read of 007's `validations` in
      `specs/012-occupancy/research.md` R12.
    - **Luís**: `specs/012-occupancy/contracts/occupancy-consumer.md` (the late-count rule 003 asks
      for) and the staff routes in `specs/012-occupancy/contracts/http-api.md`.
    - **André**: `LiveTrip.occupancy_level` and `GET /api/v1/trips/{id}/occupancy` in
      `specs/012-occupancy/contracts/http-api.md`.
  - Their own approvals are not required.
  - Implementation may proceed on the branch meanwhile; nothing merges until the approving review is
    in.
  - If the review is still missing when implementation starts, keep the constitution III row of
    `specs/012-occupancy/plan.md` Complexity Tracking, and name in the PR description which of these
    checks are still open. If it is in, delete that row.
- [X] T002 Create the implementation branch.
  1. Only when the owner asks, commit any 012 documents still uncommitted on `012-occupancy` with
     `but commit -b 012-occupancy`.
  2. `but branch new 012-occupancy-impl --above 012-occupancy`.
  3. Check with `but status` that the stack is `012-occupancy` → `012-occupancy-impl` on
     `origin/develop`, and that no other branch is applied (unapply `team-plan-ticks-001-004-005` or
     any other branch only with the owner's agreement).
  4. Re-check that `0012` is still free on every remote branch (`git ls-tree --name-only <branch>
     services/core-api/migrations/` for each `origin/*` branch), and record the result in the PR
     description (R13). (Free on 2026-12-05 at the start; #128 took `0012` later the same day, and
     012 was renumbered to `0013`, see T043.)
- [X] T003 Create `services/core-api/src/occupancy/mod.rs`, declaring `rules`, `store`, `consumer`,
  `capacity`, `handlers` and `report`, each starting as an empty module with a doc comment naming its
  OCC ids. Declare `pub mod occupancy;` in `services/core-api/src/lib.rs`.

---

## Phase 2: Foundational (blocking prerequisites)

**Purpose**: contracts, migration `0013`, shared decoding, the level rule, test helpers and route
stubs used by every story

- [X] T004 [P] Add the bodies of `specs/012-occupancy/contracts/http-api.md` to
  `crates/contracts/src/api.rs`.
  - The bodies are: `OccupancyLevel` (`#[serde(rename_all = "snake_case")]`: `low`, `medium`,
    `full`), `TripOccupancy`, `StaffTripOccupancy`, `StaffTripHistory`, `BusOnTrip`, `CountRow`,
    `UnmatchedCount`, `BusCapacity`, `CapacityChange`, `CapacityInput` (`capacity`, `seated`),
    `OccupancyReport`, `ReportTrip` and `UnattributedBus`, plus the error code constant
    `occupancy_unavailable`.
  - Add `occupancy_level: Option<OccupancyLevel>` to `LiveTrip` with `#[serde(default)]`, and set it
    to `None` in the existing test literal at `crates/contracts/src/api.rs` (around line 204).
  - Tests in the same file:
    - a round trip for every body;
    - a 004 `LiveTrip` JSON without the field deserializes with `None`;
    - the serialized JSON of `TripOccupancy` and `LiveTrip` contains none of the keys `raw_count`,
      `capacity`, `seated`, `out_of_range`, `flagged`, `flagged_counts` (OCC-009, SC-003).
- [X] T005 [P] Add `SecurityEventKind::BusCapacityChanged` to `crates/contracts/src/auth.rs`.
  - Add a constructor `bus_capacity_changed(admin, device_id, before, after)` whose `before` and
    `after` are `{"capacity", "seated"}`, with subject the device id (R10).
  - Update the subject-kind doc comment of `AuditSubject` in `crates/contracts/src/audit.rs`.
  - Add one row to `specs/013-audit-and-history/contracts/audit-events.md` (013 rule "Adding a kind
    later").
  - Test that the kind's name is `bus_capacity_changed` and matches the `audit_log.kind` pattern
    "`^[a-z][a-z_]{2,63}$`".
- [X] T006 Write `services/core-api/migrations/0013_occupancy.sql` (first numbered `0012`, see T043) exactly as
  [data-model.md](data-model.md).
  - Widen `telemetry_inbox.kind`: drop the existing check and add
    "`('stop', 'status', 'passenger_count')`".
  - `passenger_counts`:
    - columns: `event_id uuid PRIMARY KEY REFERENCES telemetry_inbox (event_id)`, `vehicle_id`,
      `sequence`, `dated_trip_id`, nullable `planned_trip_id` and `service_date`, `stop_id`,
      `boarded` and `alighted` as `bigint` with "`>= 0`", `recorded_at`, `unmatched_reason`,
      `created_at`;
    - a check that `unmatched_reason` is null or one of "`unknown_trip`, `inactive_timetable`,
      `retired_trip`, `no_service`, `unknown_stop`";
    - an index on "`(dated_trip_id, vehicle_id, recorded_at, sequence) WHERE unmatched_reason IS
      NULL`".
  - `trip_occupancy`:
    - columns as in the data model, with `PRIMARY KEY (dated_trip_id, vehicle_id)`;
    - "`CHECK (out_of_range = (raw_count < 0 OR raw_count > capacity))`".
  - `bus_capacity_changes`:
    - columns: `id bigserial PRIMARY KEY`, `device_id text NOT NULL REFERENCES devices (id)`,
      `capacity` with "`CHECK (capacity >= 1)`", `seated` with
      "`CHECK (seated >= 0 AND seated <= capacity)`", `effective_from timestamptz NOT NULL` with no
      default (the handler sets it, T030), `changed_by uuid NOT NULL`;
    - an index on "`(device_id, effective_from DESC, id DESC)`".
  - Append-only triggers refusing `UPDATE`, `DELETE` and `TRUNCATE`, copied from
    `0006_audit_log.sql`:
    - on `passenger_counts`, with a message containing `OCC-007`;
    - on `bus_capacity_changes`, with a message containing `OCC-012`.
  - A header comment states that the migration is additive and blue-green safe (ADR 0004), and that
    `0011` belongs to 007 (R13).
- [X] T007 [P] Implement `level(raw: i64, capacity: i32) -> OccupancyLevel` in
  `services/core-api/src/occupancy/rules.rs`.
  - It clamps raw to `0..=capacity`, returns `low` when "`5 * c < 2 * capacity`", `full` when
    "`5 * c > 4 * capacity`", and `medium` otherwise (R6, OCC-008).
  - Unit tests in the same file (quickstart 1, SC-001):
    - capacity 136, counts -1, 0, 54, 55, 108, 109, 136, 137 give low, low, low, medium, medium,
      full, full, full;
    - capacity 100, counts 39, 40, 80, 81 give low, medium, medium, full;
    - capacity 1, counts 0 and 1;
    - capacity `i32::MAX` with no overflow.
- [X] T008 Make the decoding helpers of `services/core-api/src/live/consumer.rs` `pub(crate)`, with
  no behaviour change: `RawEnvelope`, `Checked`, `Decoded`, `check`, `inbox_row`, `record` and
  `record_anomaly`.
  - Add `pub(crate) async fn stop_on_trip(conn, planned_trip_id, stop_id) -> Result<bool, _>` to
    `services/core-api/src/live/store.rs`, extracting the existing `EXISTS ... stop_times` query.
    Reuse it there.
  - `cargo test -p core-api --test live --locked` passes unchanged.
- [X] T009 [P] Add count builders to `services/core-api/tests/common/live.rs`, next to
  `stop_event`, and do not change the existing helpers:
  - `passenger_count(vehicle, trip, stop, boarded, alighted, recorded_at, sequence)`;
  - `count_bytes(PassengerCount) -> Vec<u8>` (enveloped like `stop_bytes`);
  - `insert_capacity(pool, device, capacity, seated, effective_from)`.
- [X] T010 Add route stubs to `services/core-api/src/access.rs`.
  - Add the four new rows of `specs/012-occupancy/contracts/http-api.md` "Access", each answering
    `501` naming its requirement:
    - `GET /api/v1/admin/occupancy/trips/{dated_trip_id}` as `STAFF`, "FR-29";
    - `GET /api/v1/admin/devices/{id}/capacity` as `ADMIN`, "FR-47";
    - `PUT /api/v1/admin/devices/{id}/capacity` as `ADMIN`, "FR-47";
    - `GET /api/v1/admin/occupancy/report` as `STAFF`, "FR-31".
  - Update the inline expectations table there.
  - Add the rows to `specs/002-auth-roles-devices/contracts/access-matrix.md` under a heading
    "core-api, new routes of 012", noting that they are approved with the Plan gate's one
    approving review (H4) and that Miguel is asked to check them (T001).
  - `services/core-api/tests/access_matrix.rs` passes for anonymous, passenger, device, operator and
    admin callers (OCC-019).
- [X] T011 Map `BusCapacityChanged` to subject kind `device` in `subject_kind` of
  `services/core-api/src/audit.rs`. Test in `services/core-api/tests/audit_write.rs` that an entry of
  this kind is stored and read back by `GET /api/v1/admin/audit` with its `before` and `after`.

**Checkpoint**: the migration applies on top of `0010`; the contracts compile;
`cargo test -p core-api --test live --locked` and `--test access_matrix` pass.

---

## Phase 3: User Story 1 - Occupancy is derived from door counts only (Priority: P1) 🎯 MVP

**Goal**: every count is stored once and matched, and each trip and bus has a raw count, a capacity
and flags that do not depend on delivery order.

**Independent Test**: for a seeded dated trip, publish counts with duplicates, concurrent copies
and shuffled order; read `trip_occupancy` and the stored counts (spec Story 1).

### Tests for User Story 1

- [X] T012 [P] [US1] Unit tests for `series` in `services/core-api/src/occupancy/rules.rs`
  (`#[cfg(test)]`), covering quickstart 2 and SC-002:
  - (10,0), (5,3), (0,4) give count-after 10, 12, 8;
  - all 120 orders of a 5-count trip, with one step below 0 and one above capacity, sorted by
    `(recorded_at, sequence)`, give identical per-count values, flags and summary;
  - equal `recorded_at` is ordered by `sequence`;
  - `flagged_counts`, `out_of_range` and `first_recorded_at` are correct;
  - an empty input gives no summary.
- [X] T013 [P] [US1] Create `services/core-api/tests/occupancy/main.rs` with
  `#[path = "../common/mod.rs"] mod common;` and every module this feature's tests use, each in its
  own file that starts empty: `counts`, `ordering`, `matching`, `durability`, `staff_http`,
  `passenger_http`, `hub`, `capacity`, `independence` and `report`. No later task edits `main.rs`;
  each fills only its own file, so the `[P]` tasks do not touch a shared file. Then write
  `services/core-api/tests/occupancy/counts.rs` (quickstart 3, OCC-005, SC-002):
  - the same count twice gives one `passenger_counts` row, one inbox row of kind `passenger_count`
    and outcome `Unchanged`;
  - two copies on two connections at once give one effect;
  - the same identity with other content gives one `conflicting_copy` anomaly and no change;
  - a count reusing the identity of a stored stop event gives a `conflicting_copy`;
  - an undecodable payload and a wrong event id give anomalies and acknowledgement;
  - none of these changes `trip_occupancy` beyond the first effect.
- [X] T014 [P] [US1] Write `services/core-api/tests/occupancy/ordering.rs` (quickstart 4, OCC-004):
  - counts of one trip delivered shuffled through the handler give the same `trip_occupancy` as in
    recorded order;
  - a count whose sequence is below the vehicle's position watermark is stored and counted;
  - a late count for a trip that ended at its last stop is stored and updates that trip's row, and
    `live_trips.state` stays `ended`;
  - two instances: two counts of one trip and bus applied concurrently on two connections give a
    summary equal to the recompute over both (R11).
- [X] T015 [P] [US1] Write `services/core-api/tests/occupancy/matching.rs` with
  `common::live::load_network` (quickstart 5, OCC-006):
  - unknown trip, inactive timetable, retired trip (`retire_trip`), wrong day type, stop not on the
    trip and empty trip id are each stored with their `unmatched_reason`, and no `trip_occupancy` row
    is created;
  - an after-midnight trip (`insert_after_midnight_trip`) is matched to its own service date;
  - a count before 004 activated the trip is matched and stored.
- [X] T016 [P] [US1] Write `services/core-api/tests/occupancy/durability.rs` (OCC-007, OCC-017,
  SC-004):
  - counts handled, then `common::live::restarted(pool)`, then the remaining counts handled: each is
    stored once and none is lost;
  - `UPDATE`, `DELETE` and `TRUNCATE` on `passenger_counts` fail with a message containing
    `OCC-007`;
  - the same on `bus_capacity_changes`, with `OCC-012`;
  - a handler error inside the transaction leaves no inbox row, no count and no summary. The test
    forces it by creating, for that test only, a `BEFORE INSERT` trigger on `passenger_counts` that
    raises an exception (the inbox insert comes first, so it is rolled back with it), and drops the
    trigger at the end.

### Implementation for User Story 1

- [X] T017 [US1] Implement in `services/core-api/src/occupancy/rules.rs` (R3, R5):
  - `CountInput { recorded_at, sequence, boarded, alighted }`;
  - `series(&[CountInput], capacity) -> Series`, which sorts by `(recorded_at, sequence)` and returns
    per count `count_after` and `flagged` ("`count_after < 0 OR count_after > capacity`"), plus the
    summary `raw_count`, `out_of_range`, `flagged_counts`, `count_events`, `first_recorded_at`,
    `last_recorded_at`, `last_sequence`; `i64` sums, no I/O;
  - `capacity_at(changes, t) -> (capacity, seated)`: the change with the greatest
    `(effective_from, id)` among those with `effective_from <= t`, else `(136, 54)`.
- [X] T018 [US1] Implement `services/core-api/src/occupancy/store.rs`:
  - `lock_bus_shared(conn, vehicle_id)` runs
    `pg_advisory_xact_lock_shared(hashtext('occupancy.bus:' || $1))`; `lock_bus_exclusive` is the
    same with `pg_advisory_xact_lock`;
  - `insert_count`;
  - `lock_trip_occupancy` (`INSERT ... ON CONFLICT DO NOTHING`, then `SELECT ... FOR UPDATE`);
  - `pair_counts` (matched counts of a dated trip and bus, in recorded order);
  - `capacity_changes(conn, device_id)`;
  - `write_summary`;
  - the lock order is the one in data-model.md "Locks".
- [X] T019 [US1] Implement `services/core-api/src/occupancy/consumer.rs`: `handle_count`,
  `handle_count_at` and `apply_count_in` (bytes, transaction, `live::consumer::Outcome`) (R2, R4,
  OCC-001..OCC-006).
  1. Decode with the T008 helpers, requiring `event_type == "telemetry.passenger_count"`; otherwise
     record the anomaly `Undecodable`.
  2. Take the shared bus lock.
  3. Record the identity in `telemetry_inbox` with kind `passenger_count`.
  4. Match with `live::matching::lookup_trip`, then `stop_on_trip`.
  5. Insert the count, matched or with its reason.
  6. If matched: lock the trip and bus row, read its counts and the bus's capacity changes, take the
     capacity at the earliest `recorded_at` (OCC-012), run `series`, write the summary, and call
     `live::store::notify(conn, "trip", dated_trip_id)`.
  - It never reads or writes `vehicle_live`'s watermark, and never changes `live_trips`.
- [X] T020 [US1] In `services/core-api/src/occupancy/mod.rs`:
  - add `OCCUPANCY_DURABLE = "core-api-occupancy"` and `occupancy_config()` (filter
    "`telemetry.v1.passenger_count.>`", `DeliverPolicy::All`), with a unit test of name, filter and
    policy like `live::tests`;
  - add `consume_counts(js, db, active)` using `platform::messaging::run_consumer`;
  - spawn it in `services/core-api/src/main.rs` after `live::consume_operational`.
  - This is the last task of US1 (plan.md Delivery order, step 3).

**Checkpoint**: US1 complete. `cargo test -p core-api --test occupancy --locked` and `--test live`
pass.

---

## Phase 4: User Story 2 - Staff see the exact count, the capacity and sensor anomalies (Priority: P1)

**Goal**: operators and administrators see each active trip's exact state and any trip's history.

**Independent Test**: drive one trip in range and another below 0 and above capacity, then read the
staff routes as an operator, and as passenger, anonymous and device callers (spec Story 2).

### Tests for User Story 2

- [X] T021 [P] [US2] Write `services/core-api/tests/occupancy/staff_http.rs`, through
  `common::Api` (quickstart 6, 7 and 15; OCC-003, OCC-010, OCC-011).
  - `GET /api/v1/admin/occupancy`:
    - an active trip with count 120 on capacity 136 shows `seated` 54, `level` `full` and
      `out_of_range` false;
    - an active trip with no count of its current vehicle shows `raw_count` null and `level` null;
    - counts to -2 then back in range: `out_of_range` true, then false with `flagged_counts` 1;
    - 140 on 136: flagged and `full`;
    - an ended trip is absent.
  - `GET /api/v1/admin/occupancy/trips/{id}`:
    - an ended trip shows every count with `count_after` and `flagged`;
    - unmatched counts are listed;
    - `404 not_found` for an id with no count.
  - With the pool closed, both routes answer `503 occupancy_unavailable` with `Retry-After: 3`.
  - Replacement bus: A counts, B takes over and counts. Both buses are in the history from zero, and
    the active view follows `live_trips.vehicle_id`.
  - Passenger, anonymous and device callers are refused on both routes.

### Implementation for User Story 2

- [X] T022 [US2] Add the staff reads to `services/core-api/src/occupancy/store.rs`:
  - `active_staff_view` joins `live_trips` (`state = 'active'`) with `trip_occupancy` on
    `(dated_trip_id, vehicle_id)` and computes the level with `rules::level`;
  - `trip_history` reads the buses of a trip ordered by `first_recorded_at`, their counts with the
    series recomputed by `rules::series`, and the unmatched counts.
- [X] T023 [US2] Implement both routes in `services/core-api/src/occupancy/handlers.rs`, following
  the bodies of `specs/012-occupancy/contracts/http-api.md` "Staff data". Database errors answer
  `503 occupancy_unavailable` with `Retry-After: 3`.
  - Replace the `GET /api/v1/admin/occupancy` scaffold and the trip-history stub in
    `services/core-api/src/access.rs`.
  - Run `cargo test -p core-api --test history_visibility --locked`, and check that the 012 row now
    reports `checked`, not `pending`.

**Checkpoint**: US2 complete. Staff see exact values and anomalies.

---

## Phase 5: User Story 3 - Passengers see a coarse level (Priority: P1)

**Goal**: passengers see `low`, `medium`, `full` or unknown, never the count.

**Independent Test**: drive a trip's count across each threshold, at capacity 136 and at 100, and
read the passenger route after each step (spec Story 3).

### Tests for User Story 3

- [X] T024 [P] [US3] Write `services/core-api/tests/occupancy/passenger_http.rs` (quickstart 1 and
  14, OCC-008, OCC-009, SC-001, SC-003):
  - `GET /api/v1/trips/{id}/occupancy` across the thresholds at capacity 136, and at 100 (through
    `insert_capacity` before the first count);
  - raw -3 gives `low` and raw 140 gives `full`;
  - an active trip with no count gives `level` null;
  - a well-formed id of a trip that is not active gives `200`, `active` false, `level` null;
  - a malformed id gives `404 not_found`;
  - a closed pool gives `503 occupancy_unavailable`;
  - every body is scanned for the forbidden keys of the working rules.

### Implementation for User Story 3

- [X] T025 [US3] Implement the passenger route in `services/core-api/src/occupancy/handlers.rs` (R8):
  - reject ids that `live::rules::split_dated_trip_id` cannot split with `404 not_found`;
  - read `live_trips` and the `trip_occupancy` row of its current vehicle;
  - answer `TripOccupancy`, with `as_of` = `last_recorded_at` only when the level is known.
  - Replace the `GET /api/v1/trips/{id}/occupancy` scaffold in `services/core-api/src/access.rs`.

**Checkpoint**: US1 to US3 complete. This is the MVP (FR-11, FR-29, FR-47 flags).

---

## Phase 6: User Story 4 - Passengers receive level changes live (Priority: P2)

**Goal**: the live stream carries each active trip's level and pushes only level changes.

**Independent Test**: open a subscription and move a trip from low to medium, then within medium
(spec Story 4).

### Tests for User Story 4

- [X] T026 [P] [US4] Write `services/core-api/tests/occupancy/hub.rs`, using the helpers of
  `services/core-api/tests/live/hub.rs` as the model (quickstart 10, OCC-015):
  - the snapshot carries `occupancy_level`;
  - a count moving low to medium gives one `trip` event with `medium`;
  - a count keeping `medium` gives no event within 500 ms;
  - a switch of the current vehicle to a bus with another level gives a `trip` event with that
    level;
  - a new subscription's snapshot has the current level;
  - the data of every event is scanned for the forbidden keys.

### Implementation for User Story 4

- [X] T027 [US4] In `services/core-api/src/live/store.rs`:
  - rewrite `LIVE_TRIP_COLUMNS` (around line 643) as `SELECT t.dated_trip_id, t.line_id,
    t.vehicle_id, t.delay_seconds, t.delay_recorded_at, t.activated_at, t.state, t.ended_reason,
    o.raw_count, o.capacity FROM live_trips t LEFT JOIN trip_occupancy o ON o.dated_trip_id =
    t.dated_trip_id AND o.vehicle_id = t.vehicle_id`;
  - qualify the clauses its three callers append, because `dated_trip_id` and `vehicle_id` exist in
    both tables after the join: `WHERE t.state = 'active' ORDER BY t.dated_trip_id` (around line
    662) and `WHERE t.dated_trip_id = $1` (around lines 675 and 692);
  - add the two nullable columns to `LiveTripRow`;
  - set `occupancy_level` in `live_trip()` with `occupancy::rules::level`, or `None` without a row
    (R7);
  - `cargo test -p core-api --test live --locked` must pass, with expected `LiveTrip` values given
    `occupancy_level: None` where tests build them.
- [X] T028 [US4] Update 004's documents for what 012 changes; 004 is merged, so they are edited on
  the 012 branch:
  - `specs/004-live-tracking-delays/contracts/http-api.md`: add `occupancy_level` to the `LiveTrip`
    block, with the line "added by 012, see `specs/012-occupancy/contracts/http-api.md`";
  - `specs/004-live-tracking-delays/data-model.md`: the `telemetry_inbox` `kind` now also takes
    `passenger_count` (012 migration `0013`);
  - `specs/004-live-tracking-delays/contracts/telemetry-consumer.md`: replace "left to 012" with
    the durable `core-api-occupancy` and a link to
    `specs/012-occupancy/contracts/occupancy-consumer.md`.

**Checkpoint**: US4 complete. The level is live.

---

## Phase 7: User Story 5 - Administrators configure bus capacity (Priority: P2)

**Goal**: per-bus capacity with history, used per trip from its first count, and audited.

**Independent Test**: set a bus to 100/40, run trips before and after the change, and send invalid
values and other callers (spec Story 5).

### Tests for User Story 5

- [X] T029 [P] [US5] Write `services/core-api/tests/occupancy/capacity.rs` (quickstart 8 and 9;
  OCC-012..OCC-014; SC-006).
  - Reads and changes:
    - `GET` on a bus with no change gives 136/54 and `default` true;
    - `PUT` 100/40 gives `200`, and a trip whose first count is recorded after it uses 100;
    - a trip whose first count was recorded before it keeps 136;
    - a late count recorded before a trip's first count gives the capacity in effect at its own
      time;
    - a count recorded at T+30 s (bus clock ahead) and stored before a change saved at T is
      recomputed to the new capacity by the change's transaction.
  - Refusals:
    - capacity 0, seated -1, seated above capacity, and a missing or non-integer field each give
      `422 invalid_request`, with no row and no audit entry;
    - a validator device and an unknown id each give `404 not_found`;
    - a disabled bus (`devices.disabled_at` set) is read and changed like any other bus, with its
      audit entry, and its stored counts and trips are unchanged except for the R5 recompute (owner
      decision 2026-12-05);
    - operator, passenger and anonymous callers are refused.
  - Audit:
    - the same values again give `200`, with no row and no audit entry;
    - each saved change has exactly one `bus_capacity_changed` entry with `before` and `after`;
    - with `app_state.events = Arc::new(common::FailingSink)` (the pattern of
      `services/core-api/tests/audit_write.rs`), a `PUT` fails closed: no `bus_capacity_changes` row,
      no audit entry, and no recompute of any `trip_occupancy` row.
  - Concurrency:
    - a capacity change and a count of the same bus run concurrently, and the final summary equals a
      recompute;
    - two changes of the same bus, where the one whose transaction started first commits last.
      Open transaction A and run a statement in it, so its `now()` is fixed. Then run a whole `PUT`
      B (other values), which commits. Then, in A, take the exclusive bus lock and insert A's change
      with `store::insert_capacity_change` (the function the handler uses), and commit. A's row has the greater
      `effective_from`, A's values are the ones `GET` returns, and a trip whose first count is
      recorded after both uses them. With `now()` this test fails (R5).

### Implementation for User Story 5

- [X] T030 [US5] Implement `services/core-api/src/occupancy/capacity.rs` with `GET` and `PUT`
  following `specs/012-occupancy/contracts/http-api.md` "Bus capacity" (R5, R10, R11).
  1. Check that the device exists and that `device_type = 'bus'`; a disabled bus is accepted
     (owner decision 2026-12-05).
  2. Validate "`capacity >= 1`" and "`0 <= seated <= capacity`".
  3. Take the exclusive bus lock.
  4. Compare with the values in effect; if equal, answer `200` with nothing written.
  5. Insert the change with `store::insert_capacity_change(conn, device_id, capacity, seated,
     changed_by)` in `services/core-api/src/occupancy/store.rs`, which sets
     `effective_from = clock_timestamp()` in the insert itself, after step 3's lock; never `now()`
     (R5).
  6. Lock and recompute, in `dated_trip_id` order, the `trip_occupancy` rows of that bus with
     `first_recorded_at >= effective_from`.
  7. Record `BusCapacityChanged` through `AppState.events` (the `SecurityEventSink`) in the same
     transaction.
  8. Notify each recomputed trip.
  - Replace both stubs in `services/core-api/src/access.rs`.

- [X] T045 [US5] Show the capacity in 002's device item (owner decision 2026-12-05, Luís's
  suggestion on #112; Miguel reviews the 002 part).
  - Add `capacity: Option<i32>` and `seated: Option<i32>` to `DeviceItem` in
    `crates/contracts/src/auth.rs`, with `#[serde(default, skip_serializing_if = "Option::is_none")]`
    like `bus_id`, and contract tests: an item without them still deserializes, a validator item
    omits them, a bus item carries both.
  - In `services/core-api/src/devices.rs`, fill them for every bus item of `GET
    /api/v1/admin/devices` and of the `201` of `POST /api/v1/admin/devices` with the values in
    effect (the newest `bus_capacity_changes` row, else 136 and 54), read in the same request; never
    for a validator.
  - Tests in `services/core-api/tests/devices.rs`: a new bus shows 136/54, a bus after a capacity
    `PUT` shows the new values, a validator shows neither, and a disabled bus still shows them.
  - The text is in `specs/012-occupancy/contracts/http-api.md` ("The capacity in 002's device
    item") and `specs/002-auth-roles-devices/contracts/http-api.md`.

**Checkpoint**: US5 complete. Capacity is configurable and audited.

---

## Phase 8: User Story 6 - Ticketing and occupancy stay independent (Priority: P2)

**Goal**: show that validation and occupancy never write each other's data, and that occupancy
failures stop nothing else.

**Independent Test**: block the count table and run the other handlers; with 007, validate on a
full bus (spec Story 6).

- [X] T031 [P] [US6] Write `services/core-api/tests/occupancy/independence.rs` (quickstart 13, OCC-016,
  OCC-017, SC-004):
  - one connection holds `LOCK TABLE passenger_counts IN ACCESS EXCLUSIVE MODE`. The count handler,
    run under `tokio::time::timeout` of 2 s, does not complete. Meanwhile 004's position and stop
    handlers, `GET /api/v1/lines`, `GET /api/v1/vehicles` and `GET /api/v1/live/trips` complete.
  - a full US1 and US5 scenario changes no row of any table outside `passenger_counts`,
    `trip_occupancy`, `bus_capacity_changes`, `telemetry_inbox`, `telemetry_anomalies` and
    `audit_log`. Check this with an `md5(string_agg(...))` per table from `information_schema.tables`
    before and after (R14).
- [X] T032 [US6] When 007's `validations` table is on `develop`, and only then, add to
  `services/core-api/tests/occupancy/independence.rs` (quickstart 16, SC-005):
  - a valid ticket validated on a bus whose trip is `full`, and on one with raw count above capacity,
    is accepted;
  - `trip_occupancy` and `passenger_counts` are identical before and after 20 validations on that
    bus;
  - with `passenger_counts` held under `LOCK TABLE ... IN ACCESS EXCLUSIVE MODE` by another
    connection, `POST /api/v1/validations` for a valid ticket is accepted within 2 s (OCC-017,
    SC-004, US6 scenario 3).
  - Until then, record SC-005 as **pending** in the PR description (ASM-10), never as passed.

**Checkpoint**: US6 is proven as far as 007 allows.

---

## Phase 9: User Story 7 - Staff compare validations with boardings (Priority: P3, stretch)

**Goal**: a read-only per-trip report of boardings against validated journeys.

**Independent Test**: seed counts and validations of each kind and read the report twice (spec
Story 7).

- [X] T033 [P] [US7] Unit tests for `attribute` in `services/core-api/src/occupancy/rules.rs` (R12):
  - a validation inside a bus's window on a trip, and on both edges (inclusive), is attributed;
  - one before the first or after the last telemetry is unattributed;
  - overlapping windows of one bus go to the window that starts later;
  - only `first` and `transfer` with outcome `accepted` are journeys.
- [X] T034 [US7] Implement the pure `attribute` in `services/core-api/src/occupancy/rules.rs`
  (windows per bus and trip in, validations in, per-trip journeys and per-bus unattributed out; no
  I/O), so T033 passes. The route stays `501` naming FR-31 in `services/core-api/src/access.rs`.
- [X] T035 [US7] When 007's `validations` table is on `develop`, and only then:
  - implement the report read in `services/core-api/src/occupancy/report.rs` (OCC-018):
    - a `READ ONLY` transaction (`SET TRANSACTION READ ONLY`);
    - windows from the matched `stop_events` and `passenger_counts` of each bus on each trip of the
      service date, and the line if given;
    - boardings as the sum of `boarded`;
    - journeys from `validations` through `attribute`;
    - the `OccupancyReport` body;
    - `422 invalid_request` for a missing or malformed `date`;
  - serve the route in `services/core-api/src/access.rs`;
  - write `services/core-api/tests/occupancy/report.rs` (quickstart 17, SC-008):
    - seeded trips with known counts and validations of every kind, some outside every window;
    - boardings, journeys, difference and unattributed match the seed;
    - counts and validations are unchanged after two reads;
    - passenger, anonymous and device callers are refused.
  - Until then, `report.rs` holds only a test that the route answers `501` naming FR-31.

**Checkpoint**: US7 is delivered, or left documented as pending on 007.

---

## Phase 10: Polish and cross-cutting concerns

- [X] T036 [P] Add to `tests/test_services.py`:
  - `GET /api/v1/trips/<well-formed id>/occupancy` answers `200`;
  - a malformed id answers `404`;
  - `GET /api/v1/admin/occupancy` without a session answers `401`;
  - no 012 route answers `501` except the report while 007 is absent.
- [X] T037 [P] Write `scripts/occupancy_e2e.py`, modelled on `scripts/live_e2e.py`: standard library
  only, the bus key from an environment variable and never printed, and exit status 0, 1 or 2
  (quickstart 11, 12 and 16).
  - Post stop events and counts through the gateway for one trip.
  - Check the level on `GET /api/v1/live/trips`, on `/api/v1/live` and on the passenger route.
  - Record the time from posting a count to the `trip` event as evidence (SC-007, not an NFR-12
    claim).
  - Stop `core-api`, post counts, start it again, and check that the stored count equals the posted
    count with no duplicates.
  - Run the FR-30 check when `POST /api/v1/validations` does not answer `501`; otherwise print "not
    verified".
- [X] T038 [P] Add an "Occupancy" section to `README.md`: the routes, the `core-api-occupancy`
  durable, the default capacity 136/54, and how to run `scripts/occupancy_e2e.py`.
- [X] T039 [P] Draft the PR-description notices, which the owner posts:
  - André: `LiveTrip.occupancy_level` and the passenger route; `web/src/api/types.ts` is 009d's to
    change.
  - Luís: the late-count rule in `occupancy-consumer.md`, and that 012's tests do not need the
    simulator's door fixtures.
  - Miguel: the four rows and `BusCapacityChanged`; and that 007's `0011`, 011's `0012` and 012's
    `0013` merge in either order (R13).
  - Constitution III, consumer side (as 005's T043): record in the PR description whether 009d
    (André) has a consumer test that deserializes `LiveTrip` with and without `occupancy_level` and
    reads `TripOccupancy`; if not, the date it was asked for. Never record it as done without the
    test.
- [X] T040 Run every check of quickstart.md and record each result. Anything blocked by the
  environment is reported as unverified.
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo test --workspace --locked`
  - `cargo build --workspace --locked`
  - `python3 -m unittest discover -s tests -v`
  - `docker compose up --build -d --wait` with a distinct `-p` and `IMAGE_TAG`
  - `python3 scripts/smoke.py`
  - `python3 scripts/occupancy_e2e.py`
- [X] T041 Only if the owner authorises it, run `cargo mutants --in-diff` with `-j 1` on
  `services/core-api/src/occupancy/`. Record the caught, missed and unviable counts, and handle the
  survivors with tests or a stated equivalence.
- [X] T042 Append one row to `docs/evidence/ai-log.csv` with the real checks, failures, corrections
  and the owner's review. Elapsed times are `not measured` unless they were measured.
- [X] T043 Before merging, re-check the migration numbers (R13). `0013` must be free on `develop`
  and on every open branch. If it is taken, renumber 012's file before merging, never after.
  - Owner decision with Miguel, 2026-12-05: #128 (011) keeps `0012`; 012 was renumbered to
    `0013_occupancy.sql` (research R13). Re-check at merge time.
  - Re-checked on 2026-12-06 before merging #130: `develop` ended at `0012_passes_renewal.sql` and
    no open pull request had a migration numbered `0013` or above.
- [X] T044 When the review of T001 is in, tick 012 Spec and Plan in `docs/team-plan.md` in the PR
  that delivers them. Tick Built only after the implementation merges with CI green and the evidence
  row (team plan, Progress tracker).

---

## Dependencies and execution order

```text
Phase 1: T001 (gate, runs alongside) ; T002 → T003
  └─ Phase 2: T004, T005, T007, T009 in parallel ; T006 ; T008 ; T010 ; T011 (after T005)
       └─ US1 (Phase 3): tests T012–T016 → T017 → T018 → T019 → T020
            ├─ US2 (Phase 4): T021 → T022 → T023
            ├─ US3 (Phase 5): T024 → T025
            ├─ US4 (Phase 6): T026 → T027 → T028
            ├─ US5 (Phase 7): T029 → T030 → T045
            ├─ US6 (Phase 8): T031 ; T032 after 007 merges
            └─ US7 (Phase 9): T033 → T034 ; T035 after 007 merges
                 └─ Polish (Phase 10): T036–T039 in parallel ; T040 → T041 → T042 ; T043 ; T044
```

- US1 blocks every other story: they read `trip_occupancy` and `passenger_counts`. Their tests can
  seed rows through the US1 handler.
- US2, US3, US4 and US5 depend only on US1, and they touch different files. The exception is
  `access.rs`: T023, T025 and T030 each replace different lines of it, so apply them one at a time.
- T027 edits 004's `live/store.rs` and must keep `--test live` green.
- T032 and T035 wait for 007 (#77 stack) on `develop`. Everything else does not.

## Parallel examples

- **Foundational**: T004, T005, T007 and T009 together (four files).
- **US1 tests**: T012, T013, T014, T015 and T016 together (five files).
- **After US1**: the tests of US2 (T021), US3 (T024), US4 (T026) and US5 (T029) together.
- **Polish**: T036, T037, T038 and T039 together.

## Implementation strategy

1. **MVP (US1 + US2 + US3)**: Phases 1 to 5. These give FR-11, FR-29 (staff exact, passenger
   coarse) and FR-47's anomaly flag with the default capacity.
2. **US4**: the live level (FR-15 for occupancy); 009d can display it.
3. **US5**: configurable capacity with audit (FR-47 configuration, FR-41).
4. **US6**: FR-30 proven without 007; finished when 007 merges.
5. **US7**: FR-31, stretch, after 007.
6. **Polish**: e2e, README, notices, checks, evidence row, migration re-check, tracker ticks.
