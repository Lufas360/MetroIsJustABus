---

description: "Task list for 004-live-tracking-delays"
---

# Tasks: Live Tracking and Delays

**Input**: Design documents from `/specs/004-live-tracking-delays/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout and recovery tests for
anything crossing a process or persistence boundary, and SC-001 to SC-007 are test criteria. Write
each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). US1 where each bus is (P1), US2 how late a trip is
(P1), US3 live updates without refreshing (P1), US4 delay ready for 005's automatic disruptions (P2).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- `LIV-nnn`, `SC-nnn` and `ASM-nn` are from spec.md, `Rn` from research.md, scenario numbers from
  quickstart.md
- Constraint text in quotes is copied from [data-model.md](data-model.md) or the contracts and must not
  be altered

## Path conventions

Existing Rust workspace. Changed: `crates/contracts/src/api.rs`, `services/core-api/src/{lib,main,access,routes}.rs`.
New: `services/core-api/src/live/`, `services/core-api/migrations/0007_live_tracking.sql`,
`services/core-api/tests/live/` (one test binary, `main.rs` and a module per scenario group), `services/core-api/tests/common/live.rs`, `scripts/live_e2e.py`.
Removed: `services/core-api/src/telemetry.rs`.

## Working rules for every task

- Version control through GitButler (`but`) only (AGENTS.md). Commit or push only when the owner asks.
  Never invent timings or checks in `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- Before a PR: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked --
  -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`, and the
  container checks from the README. Report anything blocked as unverified. Rust comes from Homebrew
  rustup on this machine; database tests need PostgreSQL at `DATABASE_URL`.
- Telemetry message types in `crates/contracts/src/telemetry.rs` are not changed (ASM-03).
- 004 creates, closes and changes no disruption and writes nothing to `outbox` (LIV-014, ASM-08).
- `platform::messaging::run_consumer` is used as it is; the platform crate is not changed (research R2).
- Handlers return an error only for transient failures (database). Undecodable payloads, identity
  mismatches and conflicting copies are recorded as anomalies and acknowledged (R2).
- Pure rules take `now: DateTime<Utc>` as a parameter; nothing below `live::rules` reads the clock (R10).
- Every transaction that writes `trip_delay_log` for a trip first holds that trip's `live_trips` row
  lock; two trips are locked in `dated_trip_id` order (data-model, R5).
- No credentials or raw payload bytes in logs or tables (constitution V).

---

## Phase 1: Setup

- [X] T001 Create the GitButler branches with `but`: `004-live-tracking-delays` (exists, the docs branch) holding `specs/004-live-tracking-delays/`, the access-matrix proposal (T003) and the Spec and Plan ticks (T004), and `004-live-tracking-delays-impl` stacked above it for the code, including the `access.rs` and test edits (T008), so the contracts can be reviewed before the implementation (team plan 1.2).
- [ ] T002 **GATE (Spec and Plan approval)**: before any PR of this feature is merged, obtain the `review-spec` approval of `specs/004-live-tracking-delays/spec.md` and approval of `specs/004-live-tracking-delays/contracts/` from the owners in plan.md "Approvals needed": Miguel (three new access-matrix rows; 003 contract review), Luís (`telemetry-consumer.md`, `http-api.md`), André (`http-api.md`), Simão as 005 owner (`delay-feed.md`). Record who approved and when in the PR description. Recorded so far: Miguel approved the two trip-route rows (#65, 2026-11-14) and the `GET /api/v1/live` row (#65, 2026-11-16). Settle the proposed 30-minute silence value (ASM-11) at the same review. Implementation from T005 onward may proceed on the branch meanwhile; nothing merges until the approvals are in. This is the deviation recorded in plan.md "Complexity Tracking", and each PR description must justify it (constitution Governance).
- [X] T003 [P] On the docs branch, propose the three new rows in `specs/002-auth-roles-devices/contracts/access-matrix.md`: `GET /api/v1/live`, `GET /api/v1/live/trips`, `GET /api/v1/live/trips/{dated_trip_id}`, all `P`, feature 004, marked "proposed, pending Miguel's review" (LIV-012, contracts/http-api.md "Access").
- [ ] T004 On the docs branch, once T002's approvals are recorded, tick 004's **Spec** box (after the `review-spec` approval) and **Plan** box (after every affected owner approved the contracts) in `docs/team-plan.md`, in the docs PR (team plan: the owner ticks in the PR that delivers it). Do not tick on intent.
- [X] T005 Check migration ordering (research R1): on a scratch database apply `0001`-`0004` and a stub `0006`, then add a stub `0005` and run the core migrator again. Record in the PR description whether `sqlx` 0.8 applies `0005` or refuses it. If it refuses, renumber 004's migration to follow whatever is on `main` when this branch merges, and note it in research R1. Delete the stubs afterwards.

---

## Phase 2: Foundational (blocks every user story)

- [X] T006 [P] Add to `crates/contracts/src/api.rs`, with serialisation tests in the same file, the types of [contracts/http-api.md](contracts/http-api.md): extend `VehicleSnapshot` with `status: Option<VehicleStatus>` ("`in_service`|`breakdown`|`out_of_service`|null"), `trip_known: bool` ("default true", `#[serde(default = ...)]` returning true) and `delay_seconds: Option<i64>`, all deserialising from the old shape; add `LiveTrip { dated_trip_id, line_id, vehicle_id, delay_seconds: Option<i64>, delay_recorded_at: Option<DateTime<Utc>>, activated_at }`, `LiveTripDetail { trip, state: "active"|"ended", ended_reason: "last_stop"|"vehicle_moved_on"|"silence"|null, stop_events }`, `ObservedStopEvent { stop_id, stop_position, kind: "arrival"|"departure", recorded_at, scheduled_at, delay_seconds }`, `LiveSnapshot { vehicles, trips }` and `TripEnded { dated_trip_id, ended_reason }`. Add the fixture `crates/contracts/src/fixtures/vehicle_snapshot_web.json` holding one object with exactly the fields of the current TypeScript `VehicleSnapshot` in `web/src/api/types.ts` (`vehicle_id: string`, `trip_id: string | null`, `lat: number`, `lon: number`, `recorded_at: string`, `stale: boolean`), and test (with `include_str!`) that it deserialises with `trip_known = true` and the other new fields null, and that a serialised new `VehicleSnapshot` still contains every field of the fixture with the same JSON type. The test reads the fixture, not the web directory.
- [X] T007 [P] Write `services/core-api/migrations/0007_live_tracking.sql` (renamed from `0006` on 2026-11-15, because 013's #68 keeps `0006`) exactly as [data-model.md](data-model.md): tables `vehicle_live`, `telemetry_inbox` (composite PK `(vehicle_id, sequence)`, `event_id` unique, `kind` "`stop` or `status`"), `stop_events` (`event_id` PK referencing `telemetry_inbox.event_id`; `kind` "`arrival` or `departure`"; `unmatched_reason` one of "`unknown_trip`, `inactive_timetable`, `retired_trip`, `no_service`, `unknown_stop`, `stop_already_recorded`"; check "either `unmatched_reason` is null and `stop_position`, `scheduled_at`, `delay_seconds` are all set, or `unmatched_reason` is set and those three are null"; "Partial unique index on `(dated_trip_id, stop_position, kind) WHERE unmatched_reason IS NULL`"; index on `(dated_trip_id, recorded_at)`), `live_trips` (`state` "`active` or `ended`", `ended_reason` "`last_stop`, `vehicle_moved_on`, `silence`; set only when `ended`", index "`(state) WHERE state = 'active'`"), `trip_delay_log` (`seq` bigserial, `change` "`trip_activated`, `delay_changed`, `trip_ended`"; index on `(dated_trip_id, seq)` for per-trip cursors) and `telemetry_anomalies` (`reason` "`conflicting_copy`, `identity_mismatch`, `undecodable`"; no subject column). No foreign keys to 001's tables. All times `timestamptz`. Comment each table with its LIV id.
- [X] T008 After T010, on the implementation branch, declare the three routes proposed in T003 in `services/core-api/src/access.rs` with the existing `501` macro naming `FR-15`; add them, as `P`, to the expected table in `services/core-api/tests/access_matrix.rs` and to the scaffold check in `tests/test_services.py` (`test_scaffolded_routes_name_their_requirement`). LIV-012.
- [X] T009 [P] Write unit tests, then implement, pure rules in `services/core-api/src/live/rules.rs`: `is_stale(recorded_at, now)` true only when `now - recorded_at > 30 s` (exactly 30 s is false, 30 s + 1 ms true; a future `recorded_at` counts as fresh until 30 s after it); `split_dated_trip_id(&str) -> Option<(planned_trip_id, NaiveDate)>` splitting at the last `@` with `YYYY-MM-DD`; `delay_seconds(recorded_at, scheduled_at)` = `(recorded_at - scheduled_at).num_seconds()`, signed, truncated toward zero; `replaces_current(new: (recorded_at, sequence), current: Option<(recorded_at, sequence)>)`; `in_reactivation_window(recorded_at, now)` (within the last 30 minutes); `silence_expired(last_telemetry_at, now)` (more than 30 minutes); and `may_revive(ended_reason, trip_vehicle, message_vehicle, recorded_at, now)` per research R5 (`silence`: any vehicle in the window; `vehicle_moved_on`: a different vehicle in the window; `last_stop`: never). LIV-002, LIV-003, LIV-005, LIV-018, LIV-019.
- [X] T010 Create `services/core-api/src/live/mod.rs` declaring `rules`, `matching`, `consumer`, `store`, `lifecycle`, `hub`, `handlers`, register `pub mod live;` in `services/core-api/src/lib.rs`, and remove `services/core-api/src/telemetry.rs` with its `LiveVehicles` field in `AppState` and its spawn in `services/core-api/src/main.rs`. Keep `GET /api/v1/vehicles` compiling by pointing it at a temporary handler that returns an empty list until T017.
- [X] T011 [P] Add test helpers in `services/core-api/tests/common/live.rs` (declared in `tests/common/mod.rs`): load `network::mini_snapshot()` with `network::load::load`; build envelope bytes for position, stop and status messages with the event id `TelemetryMessage::event_id` and `occurred_at = recorded_at`; insert directly by SQL (bypassing the snapshot validator) an extra planned trip whose `stop_times` visit `hub` twice, an after-midnight trip with `elapsed_seconds` above 86400, and a `derived` timetable trip for `inactive_timetable`; mark a trip `in_service = false` for `retired_trip`; and a helper to rewrite a trip's `stop_times.elapsed_seconds` for the schedule-change test.
- [X] T012 Write tests in `services/core-api/tests/live/inbox.rs`, then implement in `services/core-api/src/live/store.rs` and `services/core-api/src/live/consumer.rs` the inbox step of research R3: decode the envelope; check `event_id == UUIDv5(vehicle_id:sequence)` else anomaly `identity_mismatch`; insert into `telemetry_inbox` with `ON CONFLICT DO NOTHING`; on conflict compare `payload_sha256` (SHA-256 of the canonical JSON of `data`): equal is a duplicate with no effect, different is anomaly `conflicting_copy` with no effect; undecodable bytes are anomaly `undecodable` storing only `payload_sha256` and `payload_bytes`. Tests: duplicate, two concurrent copies (two tasks, one effect), conflicting copy, identity mismatch, undecodable; each anomaly case returns success. LIV-006, LIV-007.
- [X] T013 [P] Write tests in `services/core-api/tests/live/matching.rs`, then implement trip lookup (research R4 steps 1 and 2) in `services/core-api/src/live/matching.rs`: given a dated trip id and the active timetable, return the planned trip, service date and `line_id`, or the unmatched reason `unknown_trip` (malformed or missing), `inactive_timetable`, `retired_trip` or `no_service` (before `valid_from` or another day type, using `network::calendar::day_type`). Uses the T011 fixtures. LIV-008, LIV-009.

**Checkpoint**: contracts, migration, rules, inbox and trip lookup ready; user stories can start.

---

## Phase 3: User Story 1 - Passenger sees where each bus is now (Priority: P1) 🎯 MVP

**Goal**: latest position per vehicle with a persisted watermark, status, and "position unknown" after
30 s, served by `GET /api/v1/vehicles`.

**Independent Test**: publish positions for two vehicles, read `/vehicles`, stop one, and see it become
unknown after 30 s while the other stays live (quickstart 1, 2).

### Tests for User Story 1

- [X] T014 [P] [US1] Tests in `services/core-api/tests/live/positions.rs`: a newer position replaces the stored one; a lower or equal sequence is ignored; after building a new `AppState` on the same pool (restart) a lower sequence is still ignored (LIV-001, US1 5-6); a position with `trip_id: null` is stored with no trip; a position naming an unknown trip is stored with `trip_known = false`.
- [X] T015 [P] [US1] Tests in `services/core-api/tests/live/status.rs`: the status with the highest sequence wins; a status before any position is stored but the vehicle is not listed by `/vehicles` (research R9); duplicate status adds nothing (inbox).
- [X] T016 [P] [US1] Tests in `services/core-api/tests/live/vehicles_http.rs` through the router: `/vehicles` lists vehicles ordered by `vehicle_id`; `recorded_at` 29 s ago gives `stale: false`, 31 s ago `stale: true` with the last `lat`/`lon` (LIV-002); `status`, `trip_known` and `delay_seconds: null` present; body matches `VehicleSnapshot` (`common::network::assert_contract`).

### Implementation for User Story 1

- [X] T017 [US1] Implement in `services/core-api/src/live/store.rs` the guarded position upsert ("a position is applied only with `WHERE position_sequence IS NULL OR position_sequence < $seq`") and status upsert (same rule on `status_sequence`), and in `services/core-api/src/live/consumer.rs` the position handler (no inbox) and the status branch of the operational handler (after T012's inbox step); set `trip_known` from T013's lookup. Then implement `list_vehicles` in `services/core-api/src/live/handlers.rs` reading `vehicle_live` (rows with a position only) and computing `stale` with `rules::is_stale` and `Utc::now()`, and point the `/api/v1/vehicles` entry in `services/core-api/src/access.rs` at it; delete `services/core-api/src/routes.rs` if nothing else remains in it.
- [X] T018 [US1] Wire only the position consumer in `services/core-api/src/live/mod.rs` and `services/core-api/src/main.rs` with `platform::messaging::run_consumer`: durable `core-api-positions` (filter `telemetry.v1.position.>`, `DeliverPolicy::New`, name unchanged, so an existing durable keeps working). Do **not** create `core-api-operational` here: its stop branch exists only after US2, and stop events acknowledged without their effect would never be matched later. Startup is not blocked; core starts and serves browsing without NATS (NFR-10).

**Checkpoint**: US1 works on its own; `delay_seconds` is always null and status is only exercised by
handler tests until the operational consumer is wired at the end of US2.

---

## Phase 4: User Story 2 - Passenger sees how late a trip is (Priority: P1)

**Goal**: matched stop events with stored scheduled time and signed delay, the trip's current delay,
the trip lifecycle, the delay log for 005, and the trip routes. The log is written here, before the
operational consumer is wired, so no delay change is processed without its log entry (LIV-014).

**Independent Test**: publish arrivals and departures for a fixture trip, read its delay and stop
history, change its schedule, and see history unchanged (quickstart 3-8b).

### Tests for User Story 2

- [X] T019 [P] [US2] Tests in `services/core-api/tests/live/delay.rs` (quickstart 3, 4, 6, 7): departure 200 s late gives stored `scheduled_at` and `delay_seconds = 200`; 90 s early gives `-90`; arrival and departure at one stop both compared with the same time; after-midnight trip compared on its own service date; scheduled instant equals `network::time::expected` for that date (DST day included); after rewriting the trip's `stop_times`, stored `scheduled_at` and delay unchanged (SC-004); out-of-order stop events each stored once and the current delay is the one with the latest `(recorded_at, sequence)`; each unmatched reason stored with nulls and no trip activated; a repeated stop takes the lowest free position, and a third arrival at a twice-visited stop is `stop_already_recorded`; a trip with no matched stop event has `delay_seconds = null` (US2 8); a stop event whose sequence is below the vehicle's position watermark is still processed (telemetry-consumer contract).
- [X] T020 [P] [US2] Tests in `services/core-api/tests/live/lifecycle.rs` with injected `now` (quickstart 8): activation by the first matching position or stop event; end by `last_stop`; end by `vehicle_moved_on` (higher sequence, another trip or none, from the current vehicle); a lower sequence changes nothing; sweeper ends a trip after 30 minutes without telemetry and not before; reactivation after `silence` by a message in the window and not by an older one; a late event after `last_stop` is history only; two concurrent writers on one trip serialise; `current_trip_id` rule (data-model `vehicle_live`): a status message leaves `current_trip_id` and `current_trip_sequence` unchanged, a message with a lower sequence leaves them unchanged, a position with no trip sets `current_trip_id` to null, and a message naming a trip outside the active timetable with a higher sequence sets `current_trip_id` to it and ends the previous trip by `vehicle_moved_on` when this vehicle is that trip's current vehicle.
- [X] T021 [P] [US2] Tests in `services/core-api/tests/live/replacement.rs` (quickstart 8b): buses A and B alternate naming trip T; A reports no trip while B is T's current vehicle, and T stays active; A reports no trip while it is T's current vehicle, and T ends `vehicle_moved_on`; A's late message naming T does not revive it; B's next message within the window reactivates it; the current delay is kept.
- [X] T022 [P] [US2] Tests in `services/core-api/tests/live/trips_http.rs`: `/live/trips` lists active trips ordered by `dated_trip_id`; `/live/trips/{id}` returns state, `ended_reason` and matched stop events "ordered by stop_position then kind" for active and ended trips, `404 not_found` for a trip that never became active; bodies match `LiveTrip` and `LiveTripDetail`; in `/vehicles`, `delay_seconds` is always the delay of the `trip_id` in the same object (http-api). Run against the router built with the real handlers (T027), not the `501` entries.
- [X] T023 [P] [US2] Tests in `services/core-api/tests/live/delay_log.rs`: delay 240 → 301 gives one `delay_changed` with 301; redelivery adds nothing; 360 → 120 gives one entry; an event that leaves the current delay unchanged adds nothing; activation, end with each reason and reactivation each add one entry with the fields of [contracts/delay-feed.md](contracts/delay-feed.md); a rolled-back transaction leaves no entry; processing the same bytes again after commit (crash between commit and acknowledgement) adds nothing (SC-006); two concurrent transactions on one trip produce `seq` in commit order; the outbox and any disruption table are untouched.

### Implementation for User Story 2

- [X] T024 [US2] Implement stop selection and the stop-event write in `services/core-api/src/live/matching.rs` and `services/core-api/src/live/store.rs` (research R4 steps 3 to 5): among the trip's `stop_times` with that `stop_id` take the lowest `position` without a matched event of the same kind, else `unknown_stop` or `stop_already_recorded`; scheduled instant from `network::time::expected(service_date, elapsed_seconds)`; delay from `rules::delay_seconds`; insert into `stop_events` (never `UPDATE`); all inside the transaction holding the `live_trips` row lock of that trip.
- [X] T025 [US2] Implement `services/core-api/src/live/lifecycle.rs` per [data-model.md](data-model.md) "State transitions" and research R5: activation with `INSERT ... ON CONFLICT` taking the row lock; `vehicle_id` changes to the vehicle of a message naming the trip only when its `recorded_at` is strictly greater than `last_telemetry_at`, and on a tie the current vehicle stays, because sequences of different vehicles are not comparable (data-model `live_trips.vehicle_id`); it is "not changed by messages that do not revive an ended trip"; `last_telemetry_at` the latest `recorded_at`; current delay replaced only per `rules::replaces_current` and not changed for ended trips; end by `last_stop` (matched event at the highest `position`); end by `vehicle_moved_on` only when the moving vehicle is the trip's `vehicle_id`; lock order everywhere (data-model "Lock order"): the `vehicle_live` row first, then `live_trips` rows in `dated_trip_id` order; reactivation per `rules::may_revive`. Also update `vehicle_live.current_trip_id` and `current_trip_sequence` exactly as data-model `vehicle_live` states ("updated only by messages that carry a trip field (positions and stop events; status messages never touch it), and only when the message's sequence is greater than `current_trip_sequence` (or that is null): it becomes the message's trip, or null for a position with no trip, and `current_trip_sequence` becomes the message's sequence. It is updated whether or not the trip matches the active timetable, and `trip_known` is set in the same update from the same lookup (true when there is no trip)"), in the same transaction and under the `vehicle_live` row lock taken first in the lock order; rule (b) reads the previous value before this update. Call it from the stop branch of the operational handler and from the position handler.
- [X] T026 [US2] Implement the silence sweeper in `services/core-api/src/live/lifecycle.rs`, run every 30 seconds from `services/core-api/src/live/mod.rs`: `UPDATE live_trips SET state = 'ended', ended_reason = 'silence' ... WHERE state = 'active' AND last_telemetry_at < now - 30 min`, one transaction per trip so each end takes its row lock; harmless when several instances run it. A database error is logged and the sweep retried on the next tick; it never panics or stops the task.
- [X] T027 [US2] Implement `list_live_trips` and `live_trip_detail` in `services/core-api/src/live/handlers.rs` per [contracts/http-api.md](contracts/http-api.md). **Precondition**: Miguel approved the access-matrix rows (T002). Then switch the two entries in `services/core-api/src/access.rs` from `501` to these handlers, update `services/core-api/tests/access_matrix.rs` and `tests/test_services.py`, and mark the rows approved in `specs/002-auth-roles-devices/contracts/access-matrix.md`. Until then the handlers are tested through a router built in the test (T022). Also change `list_vehicles` so `trip_id`, `trip_known` and `delay_seconds` all come from `vehicle_live.current_trip_id` ([contracts/http-api.md](contracts/http-api.md)): `trip_id` is `current_trip_id` (no longer `position_trip_id`), and `delay_seconds` is always that trip's current delay when it is active, else null; test it in T022, including two vehicles naming one active trip and a vehicle whose latest stop event names a different trip than its last position.
- [X] T028 [US2] Write `trip_delay_log` entries in `services/core-api/src/live/lifecycle.rs` and `services/core-api/src/live/store.rs`: `trip_activated` (with current delay, possibly null), `delay_changed` (new signed value, `cause_event_id` the stop event), `trip_ended` (`ended_reason`, last known delay; `cause_event_id` null for `silence`), only when the state or current delay actually changes, after taking the trip's row lock, in the same transaction as the change.
- [X] T029 [US2] Wire the operational consumer in `services/core-api/src/live/mod.rs` and `services/core-api/src/main.rs`, only now that its stop branch (T024, T025), its status branch (T017) and the delay log writes (T028) exist: durable `core-api-operational`, filter subjects `telemetry.v1.stop.>` and `telemetry.v1.status.>`, `DeliverPolicy::All`. Its configuration is fixed on first creation (`get_or_create_consumer` keeps an existing durable's config, research R2), so check the filters and deliver policy before the first deployment. Add a test in `services/core-api/tests/live/delay.rs` or a unit test that the built `pull::Config` has exactly these filters and policy.

**Checkpoint**: US1 and US2 work; delays visible through `/vehicles` and, once approved, `/live/trips`.

---

## Phase 5: User Story 3 - Passenger receives live updates without refreshing (Priority: P1)

**Goal**: SSE stream with snapshot, changes, and the "position unknown" transition without new telemetry.

**Independent Test**: open `/live`, publish positions and stop events, stop a bus, and check order and
timing of the events, including the unknown transition (quickstart 9).

### Tests for User Story 3

- [X] T030 [P] [US3] Hub tests in `services/core-api/tests/live/hub.rs` with `tokio::time::pause`: first message is `snapshot`; a committed vehicle change produces a `vehicle` event and a rolled-back one produces nothing (NOTIFY is delivered on commit only); a vehicle whose `recorded_at` passes 30 s produces `vehicle` with `stale: true` within 40 s and never at exactly 30 s (SC-002); delay change gives `trip`; trip end gives `trip_ended`; a delay change, an activation and an end also give, without any new position, one `vehicle` event for each vehicle whose current trip is that trip, carrying the new `delay_seconds` (null after the end); a subscriber that lags past the 1024-message buffer gets a new `snapshot`; listener reconnect triggers a reload and a `snapshot`.
- [X] T031 [P] [US3] HTTP tests in `services/core-api/tests/live/sse_http.rs` through a test router: `200 text/event-stream`, header `X-Accel-Buffering: no`, `retry: 3000`, first event `snapshot`; `503 live_unavailable` with `Retry-After: 3` before the hub has loaded and when the stream limit is reached (use a small limit in the test).

### Implementation for User Story 3

- [X] T032 [US3] Add `pg_notify('live_changes', '{"kind":"vehicle"|"trip","id":"..."}')` inside every transaction in `services/core-api/src/live/store.rs` and `services/core-api/src/live/lifecycle.rs` that changes a `vehicle_live` row (position, status, trip) or a `live_trips` row (activation, delay, end, reactivation, change of `vehicle_id`), including the sweeper. A `trip` notification is enough for the vehicles on that trip: the hub fans it out to them (T033), so a delay change needs no extra `vehicle` notification.
- [X] T033 [US3] Implement `services/core-api/src/live/hub.rs` (research R7): in-memory vehicles and active trips loaded from the database (retry until it succeeds; not ready before); database and listener errors are logged and retried, never panic or stop the hub, and the stale tick keeps running on the last loaded state; `sqlx::postgres::PgListener` on `live_changes` re-reading the changed row and sending on a `tokio::sync::broadcast` channel of 1024; on a `trip` notification also re-reading every vehicle whose `current_trip_id` is that trip and sending each as `vehicle` (contracts/http-api.md); full reload and `snapshot` after a listener reconnect; a 1-second tick that emits `vehicle` with `stale: true` for vehicles that crossed 30 s; per-instance stream limit 1000 (configurable for tests) and at most 50 open streams per client address, refused with a log line naming the address (Miguel's review on #65). Add the hub to `AppState` in `services/core-api/src/lib.rs` and spawn it in `services/core-api/src/main.rs`.
- [ ] T034 [US3] Implement `live_stream` in `services/core-api/src/live/handlers.rs` with `axum::response::sse`: `snapshot` first, then `vehicle`, `trip` and `trip_ended` events, no `id:`, `retry: 3000`, `: keep-alive` comment every 15 seconds, header `X-Accel-Buffering: no`; on `Lagged` send a new `snapshot`; `503 live_unavailable` with `Retry-After: 3` when the hub is not loaded or the limit is reached; `429 rate_limited` with `Retry-After: 3` when the client address (`http::client_address`) holds 50 streams. **Precondition**: as T027 for switching `/api/v1/live` from `501` in `services/core-api/src/access.rs`.

**Checkpoint**: US1 to US3 work together; the passenger sees live positions, unknown buses and delays.

---

## Phase 6: User Story 4 - The delay is ready for automatic disruptions (Priority: P2)

**Goal**: the outage behaviour of the delay log and the read helper for 005. The log itself is written in
US2 (T028), before the operational consumer is wired.

**Independent Test**: process a backlog older than 30 minutes after a sweep and read the log with the
helper; spec US4 scenarios 1 to 4 are already covered by T023 in US2.

### Tests for User Story 4

- [X] T035 [P] [US4] Outage test in `services/core-api/tests/live/delay_log.rs` with injected `now` (quickstart 8, delay-feed "After a core outage"): a backlog older than 30 minutes processed after the sweeper runs gives `trip_ended(silence)` then `trip_activated` when a message within the window arrives; a trip that started and ended inside the backlog logs both with old causes.

### Implementation for User Story 4

- [X] T036 [US4] Add a read helper `live::store::delay_log_after(tx, dated_trip_id, cursor, limit)` returning one trip's entries in `seq` order, with a doc comment restating guarantee 4 of [contracts/delay-feed.md](contracts/delay-feed.md) (per trip, `seq` follows commit order; across trips it does not, so 005 keeps one cursor per trip; changed from a global cursor after Luís's review on #65), for 005 to build on.

**Checkpoint**: all stories work; 005 has its input.

---

## Phase 7: Polish & cross-cutting

- [X] T037 [P] Write `scripts/live_e2e.py` (Python 3 standard library) for Compose (quickstart 9 to 11): post telemetry through the gateway with a bus key accepted on `main` at run time (read from the environment, never printed), read `/api/v1/live` through passenger-web (`WEB_PORT`, default 8082) and `/api/v1/vehicles` from core (`CORE_PORT`, default 8080); check snapshot, position push, unknown transition within 40 s, a delay change; record the position freshness it observes at the subscriber (age of each received position, with the number of buses running) as evidence only, not as the NFR-12 claim, which 015 measures (SC-001); stop gateway, simulator and NATS and check browsing still answers and every bus is unknown after 30 s; kill and restart core while stop events are emitted and compare stop-event counts with what was sent (no loss, no duplicates). Results that cannot be produced are reported as unverified.
- [X] T038 [P] Add to `tests/test_services.py`: core without NATS serves `/api/v1/lines` and `/api/v1/vehicles`; `/api/v1/live` answers (`501` before approval, `text/event-stream` or `503 live_unavailable` after) without NATS (LIV-016).
- [X] T039 [P] Update `README.md` with the live routes, the SSE event names and the `scripts/live_e2e.py` command, and `docs/team-plan.md` only if the owner asks (the "005 Built (auto + operator)" box already matches spec Q1).
- [ ] T040 Tell André that `VehicleSnapshot` gained optional fields and that `/api/v1/live` exists (009 owns `web/src/api/types.ts`); do not edit `web/` from this feature.
- [X] T041 Run the full check list from "Working rules", the Compose job and `scripts/live_e2e.py`; record each actual result.
- [ ] T042 In the implementation PR, tick 004's **Built** box in `docs/team-plan.md` once its tests pass, CI is green, its `ai-log.csv` row exists (team plan "Progress tracker") and `/api/v1/live`, `/api/v1/live/trips` and `/api/v1/live/trips/{dated_trip_id}` no longer answer `501` (T027, T034); while any still does, Built is not ticked, since FR-15 would not be delivered (constitution II); if US3 or US4 go in later PRs, tick Built in the last of them. Leave **Dev** for after the development deployment exists and the feature is verified there.
- [X] T043 Add one row per PR to `docs/evidence/ai-log.csv` with the AI tasks, the checks actually run and their results, failures, corrections and the human review; elapsed time `not measured` unless measured.

---

## Dependencies and execution order

### Phase dependencies

- Setup (T001-T005) first. T002 gates merging, not implementation on the branch. T004 waits for T002.
- Foundational (T006-T013) blocks every user story. T008 after T010 (both edit `access.rs`). T012 after T007, T010 and T011. T013 after T010 and T011.
- US1 before US2 (the position handler and `/vehicles` are extended by US2).
- US3 after US1 and US2 (it notifies on their writes).
- US4 after US2 (it tests the log written in US2 and reads it).
- Polish after the stories it covers.

### Story dependencies

| Story | Depends on | Can run alongside |
| --- | --- | --- |
| US1 | Foundational | none |
| US2 | US1 | none |
| US3 | US1, US2 | US4 |
| US4 | US2 | US3 |

### Within a story

Tests first and failing, then implementation. US2: T024 before T025; T026 after T025; then T027; T028 after T025 and T026; T029 last, after T028.
US3: T032 before T033; T034 last.

### Parallel opportunities

- Foundational: T006, T007, T009 and T011 together; then T010; then T008, T012 and T013.
- US1: tests T014, T015, T016 together.
- US2: tests T019 to T023 together.
- US3 and US4 can be split between two people after US2.

### Parallel example: User Story 2

```text
Task: "T019 delay tests in services/core-api/tests/live/delay.rs"
Task: "T020 lifecycle tests in services/core-api/tests/live/lifecycle.rs"
Task: "T021 replacement-bus tests in services/core-api/tests/live/replacement.rs"
Task: "T022 trip route tests in services/core-api/tests/live/trips_http.rs"
Task: "T023 delay-log tests in services/core-api/tests/live/delay_log.rs"
```

---

## Implementation strategy

### Contract first

1. **First PR** (`004-live-tracking-delays`): spec, plan, contracts, T003's access-matrix
   proposal and, once T002's approvals are in, T004's Spec and Plan ticks.
2. **Implementation PR** (`004-live-tracking-delays-impl`): Foundational, US1 and US2 make the MVP
   (positions, unknown buses, delays through `/vehicles`). US3 and US4 follow on the same branch or in
   their own stacked branches; each PR gets its own evidence row (T043), and the last one ticks Built (T042).

### Stop points

- After US1: the map shows buses and "position unknown" (FR-13).
- After US2: delays are stored correctly, survive schedule edits and are logged for 005 (FR-10, FR-44, LIV-014).
- After US3: live push (FR-15).
- After US4: outage behaviour of the log tested and the read helper ready; 005 can start (FR-14 input).
