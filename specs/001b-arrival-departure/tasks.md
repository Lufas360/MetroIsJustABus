---

description: "Task list for 001b-arrival-departure"
---

# Tasks: Separate Arrival and Departure Times

**Input**: Design documents from `/specs/001b-arrival-departure/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires repeated, concurrent and interrupted load, upgrade and
outage tests for anything crossing the persistence boundary, and SC-010 to SC-016 are test criteria.
Write each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). US1 arrival and departure at each stop, US2
existing consumers keep working, US3 journey duration, US4 derived timetable, US5 provenance.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- `NET-nnn`, `SC-nnn` and `ASM-nn` are from spec.md, `Rn` from research.md, "001 Rn" from
  `specs/001-network-and-schedules/research.md`
- Constraint text in quotes is copied from [data-model.md](data-model.md) or
  [contracts/](contracts/) and must not be altered

## Path conventions

Existing workspace, no new module or test binary (plan.md): `crates/contracts`,
`services/core-api/src/network/`, `services/core-api/tests/network_*.rs` with helpers in
`services/core-api/tests/common/network.rs`, the tool in `scripts/network/`, tool tests in `tests/`
(run by `python3 -m unittest discover -s tests -v`), fixtures in `tests/fixtures/network/`.

## Working rules for every task

- Version control through GitButler (`but`) only (AGENTS.md). Every file of this feature goes on the
  branch `001b-arrival-departure` (`but commit -b 001b-arrival-departure`), never on the 004 branches.
  Commit or push only when the owner asks.
- Before building or running any check, confirm with `but status` that only `001b-arrival-departure`
  is applied in the workspace, so builds and checks test 001b alone (plan.md: independent of the 004
  stack). Stop if the 004 stack (`004-live-tracking-delays`, `004-live-tracking-delays-impl`) is
  applied, and tell the owner.
- Positions are 1-based, as `stop_times.position` and `StopTime.position`.
- `times` stays the departures and the identity key of a trip (R3). Never derive an arrival from a
  departure, except the one recorded case of NET-030 (passing time with no departure).
- The raw NeTEx and OSM files and the PDFs never enter the repository. Comparison scripts live in the
  session scratchpad, not in the repository (R12).
- The tool is Python 3 standard library only, Python 3.9 or later. The Rust validator is the only
  NET-004 implementation; the tool does not check order.
- Never invent timings or checks in `docs/evidence/ai-log.csv`; write `not measured` when unknown.

---

## Phase 1: Setup

- [ ] T001 **GATE (review)**: before any PR of this feature merges, obtain one approving review (team plan H4), preferably from André, who asked for the change (`StopTime` fields, null rule, duration rule), as in research.md R14, and record who approved and when in the PR description. Tell Miguel of his part (migration `0008`, `crates/contracts`) and Luís of his (the simulator test literal, R2); their approval is not required. The gate is on merging: implementation from T004 onward may proceed on the branch while the approval is awaited, and nothing merges until it is in. This is the deliberate deviation from constitution III recorded in plan.md "Complexity Tracking", and each PR description must justify it (constitution Governance).
- [X] T002 Confirm the migration number (R7): run `but pull --check`, list `services/core-api/migrations/` on `origin/main`, and list the files of every open PR (`gh pr list`, `gh pr view <n> --json files`) for `services/core-api/migrations/`. If `0008` is taken, use the next free number and change it in `specs/001b-arrival-departure/plan.md`, `research.md`, `data-model.md` and this file.
- [X] T003 [P] Verify the raw inputs outside the repository: `shasum ~/Desktop/mm-horarios/raw/metro-mondego-netex.zip` prints `2fbe5b570c139580821dd0046ec9d65b8fccd577`, and `~/Desktop/mm-horarios/raw/osm-data/` holds one `{relation_id}.json` for each of the ten relations in `data/network/build-config.json`. Stop and tell the owner if either fails.

---

## Phase 2: Foundational (blocks every user story)

**Purpose**: the public contract fields, the storage column and snapshot format version 2 end to end,
with arrivals read straight from `ArrivalTime`. After this phase the embedded snapshot is version 2 and
every test passes; answers still show `null` arrivals until US1.

- [X] T004 [P] Write the contract tests in `crates/contracts/tests/network_contract.rs` (contracts/http-api.md, "Contract tests added"): a `StopTime` with `arrival_local: None, arrival_at: None` serialises both keys with value `null`, not absent; a `StopTime` with an arrival round-trips and `arrival_local` keeps its `+01:00` offset; a `StopTime` JSON with no `arrival_local` and no `arrival_at` keys deserialises with both `None`; `NETWORK_CONTRACT_VERSION` is still 1. Add `arrival_local: None, arrival_at: None` to the literal in `fn trip()`.
- [X] T005 Add to `StopTime` in `crates/contracts/src/network.rs`, after `expected_at`: `pub arrival_local: Option<DateTime<FixedOffset>>` and `pub arrival_at: Option<DateTime<Utc>>`, each with `#[serde(default)]` and no `skip_serializing_if` (R1). Doc comments: `expected_local` is "departure at this stop: when the trip is due to leave it. Where the source publishes no departure, it is the arrival"; `arrival_local` is "arrival at this stop, or null when no recorded source publishes one; never filled from the departure". Keep `NETWORK_CONTRACT_VERSION = 1`. In `services/core-api/src/network/query.rs` `assemble`, set both to `None` for now (T022 fills them). Verify T004 passes.
- [X] T006 [P] Create `services/core-api/migrations/0008_stop_time_arrivals.sql` (R7, data-model.md): `ALTER TABLE stop_times ADD COLUMN arrival_elapsed_seconds INTEGER` with no default, and two named checks: "`arrival_elapsed_seconds IS NULL OR arrival_elapsed_seconds BETWEEN 0 AND 129600`" and "`arrival_elapsed_seconds IS NULL OR arrival_elapsed_seconds <= elapsed_seconds`". Change no row, rename nothing, add no index. Header comment: 001b, NET-041, and that `elapsed_seconds` stays the departure because 004 reads it.
- [X] T007 [P] Extend `tests/fixtures/network/builders.py` so a fixture trip may give `arrivals` (a list parallel to `times`; a value writes `<ArrivalTime>` and `<ArrivalDayOffset>` from `clock()`, `None` writes no arrival element) and may give `None` in `times` to write no `<DepartureTime>` element. Without `arrivals`, write an arrival equal to the departure, as the real export does. Then write failing tool tests: in `tests/test_network_timetables.py`, a passing time with arrival 23:59:40 offset 0 and departure 00:00:20 offset 1 gives `arrivals` 86380 and `times` 86420; the trips written to the snapshot have `arrivals` with one value per stop, keyed after `times`; in `tests/test_network_snapshot.py`, change the `schema_version` assertion (line 50) to 2.
- [X] T008 In `scripts/network/netex.py`, read `ArrivalTime` with `ArrivalDayOffset` next to `DepartureTime` with `DepartureDayOffset` (R4), each through `seconds()`, an omitted offset counting as 0, and an absent `ArrivalTime` giving `None`. `Trip.times` becomes `(stop base name, departure, arrival or None)`; update its comment. Missing-departure rules come in T018.
- [X] T009 Carry arrivals through the tool: in `scripts/network/precedence.py` `netex_trips`, add `"arrivals"` parallel to `"times"`, and in `pdf_only_trip` give every arrival `None` (gap in T019); in `scripts/network/build_snapshot.py` `build_timetables`, write `"arrivals"` after `"times"` in each trip and set `"schema_version": 2`; in `scripts/network/derive.py`, carry `arrivals` in every entry, shift them by the same `offset` as `times` in `insert_round` (`None` stays `None`), and write them in `numbered` after `times` (R10; the span rule is T031). Verify T007 passes.
- [X] T010 Change the Rust snapshot to version 2 in one commit with T011: add `pub arrivals: Vec<Option<i32>>` to `PlannedTrip` in `services/core-api/src/network/snapshot.rs`, documented as "Arrivals, parallel to `times`; null when unknown"; in `services/core-api/src/network/validate.rs`, accept only `schema_version` 2, with a problem that says to rebuild with the network tool of this version; in `services/core-api/tests/network_validate.rs`, change the unsupported versions used at lines 54 and 221 from 2 to 1; in `services/core-api/tests/common/network.rs` `fn trip`, add `arrivals: vec![Some(start), Some(start + 300), Some(start + 600)]`.
- [X] T011 Rebuild the snapshot from the inputs checked in T003 with the README command (`python3 scripts/network/build_snapshot.py --netex ... --osm-dir ...`), writing `services/core-api/data/network/snapshot.json` and `SOURCES.md`. Write a comparison script in the session scratchpad that loads the committed file from `origin/main` and the new one and asserts: lines, stops, variants, shapes, gaps, sources, trip ids and `times` identical; `schema_version` 1 → 2; every trip has `arrivals` equal to its `times`, element by element. Print the counts. Run `cargo test -p core-api --test network_embedded` and `python3 -m unittest discover -s tests -v`.

**Checkpoint**: contract, column and format version 2 are in place; all existing tests pass; answers
carry `arrival_local: null` and `arrival_at: null`.

---

## Phase 3: User Story 1 - Passenger sees arrival and departure at each stop (Priority: P1) 🎯 MVP

**Goal**: every stop time in every answer carries its arrival, or an explicit unknown.

**Independent Test**: with a test snapshot holding an arrival before its departure, an arrival and
departure with different day offsets and an unknown arrival, the line, stop and single-trip answers
return each time as the test source gives it (SC-011).

### Tests for User Story 1

- [X] T012 [P] [US1] Import-rule tests in `tests/test_network_timetables.py` (R4): a passing time without `ArrivalTime` gives `None`; a passing time with `ArrivalTime` and no `DepartureTime` gives a departure equal to the arrival, a known arrival, and a gap `trip:{ref}:departure:{position}`; a passing time with neither stops the tool, writes no file, and the message names the trip (`gtfs:trip_id`) and the stop.
- [X] T013 [US1] PDF-precedence tests in `tests/test_network_timetables.py` (R5): a suburban difference of 30 s or less keeps both NeTEx times; more than 30 s replaces the departure, makes that position's arrival `None` and records gap `trip:{ref}:arrival:{position}`, and the other positions keep their arrivals; an urban first trip more than 30 s away clears only the position 1 arrival; a PDF-only trip has every arrival `None` and one gap `trip:{ref}:arrivals`; a trip whose only change is its arrivals keeps its id (NET-040, `assign_trip_ids`).
- [X] T014 [P] [US1] Validator tests in `services/core-api/tests/network_validate.rs` (R6, SC-012): `arrivals` with fewer values than stops; an arrival of -1 and one of 129601; an arrival after the departure at the same stop; an arrival before the previous stop's departure; departures that decrease. Each is refused and its problem names the trip, and for ordering and range the stop id and position. `[None, …]` at position 1 with increasing departures is accepted. Several problems are reported together.
- [X] T015 [P] [US1] Answer tests in `services/core-api/tests/network_trips.rs` (SC-011) with a test snapshot built in `services/core-api/tests/common/network.rs`: a stop with arrival 29400 and departure 29490 shows `08:10:00` and `08:11:30` in Lisbon time; a stop with arrival 86380 and departure 86420 shows the arrival on the service date and the departure on the next date; an unknown arrival gives `arrival_local` and `arrival_at` both `null`; each case on `GET /trips?line=`, `GET /trips?stop=` and `GET /trips/{id}`; at a stop where trip A arrives before trip B but departs after it, the stop answer lists B first (order on departures, NET-035).
- [X] T016 [P] [US1] Load tests in `services/core-api/tests/network_load.rs` and `services/core-api/tests/network_retire.rs` (NET-040, NET-025): a snapshot that changes only a trip's arrivals keeps its id and replaces its arrivals in `stop_times.arrival_elapsed_seconds`; loading twice and two concurrent loads give the same arrival values and no duplicate rows; a load that fails halfway leaves the previous arrivals; a reader during a load sees all old or all new arrivals.
- [X] T017 [P] [US1] Time test in `services/core-api/tests/network_time.rs` (NET-033, spec Edge Cases): on the spring change date 2027-03-28, an arrival at elapsed 5400 (01:30, which does not exist) maps forward to 02:30+01:00 while a departure at elapsed 8100 maps to 02:15+01:00; the validator accepts that trip, because order is checked on elapsed seconds.

### Implementation for User Story 1

- [X] T018 [US1] In `scripts/network/netex.py` `read`, apply the R4 table to the passing times of stops that are not in `EXCLUDED_STOPS` only, after the existing exclusion, so excluded stops are skipped as today whatever times they have: only `ArrivalTime` → departure = arrival, and record the gap there with the `reporter` that `read` already receives: `reporter.warn("trip:{ref}:departure:{position}", ...)` with `{ref}` the `gtfs:trip_id`, `{position}` the 1-based position of the stop in the variant (counted after the exclusion), handling "The departure takes the arrival (NET-030)." and source `netex-metro-mondego`; neither → `report.stop(...)` with failed "Trip {gtfs:trip_id} has no time at stop {name}.", why "A passing time needs an arrival or a departure.", how to fix "Check this trip in the NeTEx file, or use another export.", writing no file. Verify T012.
- [X] T019 [US1] In `scripts/network/precedence.py` (R5): in `apply_pair` and `apply_urban`, wherever a PDF time replaces a departure, set that position's arrival to `None` and record gap `trip:{ref}:arrival:{position}` with handling "The arrival is unknown, because the PDF time replaced the departure (NET-031)."; in `pdf_only_trip`, record one gap `trip:{ref}:arrivals` with handling "Every arrival is unknown, because the trip comes from the PDFs only (NET-031)." Positions are 1-based positions in the variant, as in T018. The NET-030 gaps are recorded by T018, not here. Leave `assign_trip_ids` keyed on `times`. Verify T013.
- [X] T020 [US1] In `services/core-api/src/network/validate.rs` `check_timetables` (R6): check that `arrivals.len()` equals the variant's stop count; that each known arrival is "0 to 129600"; and replace the "times decrease" check with one pass over arrival₁, departure₁, arrival₂, departure₂, … skipping `None`, which reports the first decrease with the trip id, the stop id and position, and which two times. Messages say what failed, why and how to fix, like the existing ones. Verify T014 and T017.
- [X] T021 [US1] In `services/core-api/src/network/load.rs` `write_timetables` (R8): collect `times_arrival: Vec<Option<i32>>` from `trip.arrivals` next to `times_elapsed`, and insert into `stop_times (planned_trip_id, position, stop_id, elapsed_seconds, arrival_elapsed_seconds)` from `UNNEST($1::text[], $2::int[], $3::text[], $4::int[], $5::int[])` in the same statement and transaction. Verify T016.
- [X] T022 [US1] In `services/core-api/src/network/query.rs` (R9): add `st.arrival_elapsed_seconds` to `TRIP_ROWS` and an `Option<i32>` to `TripRow`; in `assemble`, convert a known arrival with `time::expected(date, arrival)` into `arrival_local` and `arrival_at`, and leave both `None` otherwise. Keep `time::expected`'s name and signature (004 calls it) and keep sorting on the departure. Verify T015.

**Checkpoint**: US1 complete; SC-011 and SC-012 pass with test snapshots. The real data still shows
every arrival equal to its departure.

---

## Phase 4: User Story 2 - Existing consumers keep working (Priority: P1)

**Goal**: every 001 field keeps its value, identifiers are unchanged, and an existing database
upgrades in place.

**Independent Test**: the 001 tests pass with only the struct literal changed, and the answers for a
fixed set of requests match `main` field by field, apart from the two new fields (SC-010, SC-013).

### Tests for User Story 2

- [X] T023 [P] [US2] In `services/core-api/tests/network_embedded.rs` (SC-010): for the embedded snapshot, every trip of every official and derived timetable has `arrivals` equal to `times`, element by element; there are 979 official and 2842 derived trips.
- [X] T024 [P] [US2] Upgrade test in `services/core-api/tests/network_load.rs` (NET-041): after a load, insert a stop time with only the columns `planned_trip_id, position, stop_id, elapsed_seconds`, as 004's test helpers do, and set the arrivals of another trip to `NULL` as an unloaded upgrade would leave them; both answer `arrival_local` and `arrival_at` as `null`, with `expected_*` unchanged, and never the departure.
- [X] T025 [P] [US2] Outage test in `services/core-api/tests/network_failure.rs` (spec Edge Cases, 001 NET-026): with the read stuck, the answer is `503 database_unavailable` and never a trip list; after recovery, answers carry the arrival fields.

### Checks for User Story 2

- [X] T026 [US2] Field-by-field comparison (SC-010): with this branch's `metro-001b` stack up (quickstart prerequisites), create the databases `core_main` and `core_001b` in its Postgres (`IMAGE_TAG=001b docker compose -p metro-001b exec -T postgres psql -U metro -d postgres -c "CREATE DATABASE core_main"`, and the same for `core_001b`). Create a GitButler worktree at the workspace base with `but worktree new`, and run both `core-api` binaries on the host, never against `core`: `main`'s from that worktree with `DATABASE_URL=postgres://metro:metro@127.0.0.1:5432/core_main BIND_ADDRESS=127.0.0.1:8090 cargo run -p core-api`, and this branch's from the workspace with `DATABASE_URL=postgres://metro:metro@127.0.0.1:5432/core_001b BIND_ADDRESS=127.0.0.1:8091 cargo run -p core-api` (use the `POSTGRES_PASSWORD` from `.env` if it is not `metro`). In the session scratchpad, request `GET /api/v1/trips?line={S1,S2,U1,U2,U3}`, `GET /api/v1/trips?stop=portagem` and three `GET /api/v1/trips/{id}` for 2026-11-28, 2026-11-29, 2026-11-30 and 2026-12-01; assert every field except `arrival_local` and `arrival_at` is equal, and that both new fields are present. Stop both binaries and drop `core_main` and `core_001b`; keep the worktree for T027. Record the counts in the evidence row.
- [X] T027 [US2] Upgrade on an existing database (quickstart 7): with this branch's `metro-001b` stack up, create the database `core_upgrade` in its Postgres (as in T026). Run `main`'s `core-api` on the host from the T026 worktree with `DATABASE_URL=postgres://metro:metro@127.0.0.1:5432/core_upgrade BIND_ADDRESS=127.0.0.1:8090 cargo run -p core-api`, so the database holds only `main`'s migrations (`0001` to `0006`) and the 001 snapshot, and list its planned trip ids; stop it, then run this branch's `core-api` on the host from the workspace with the same `DATABASE_URL` and `BIND_ADDRESS=127.0.0.1:8091`. Never point either binary at `core`, which the stack's own `core-api` has already migrated with this branch's `0008`. Confirm `0008` applies, the new snapshot loads, every planned trip id listed before still answers, and arrivals are filled. Never edit `_sqlx_migrations`. Drop `core_upgrade` afterwards, and remove the T026 worktree with `but worktree remove`. This branch's `0008` never runs on the usual local database, because a renumbering under T041 would leave that database with a migration the code no longer has (the problem raised in issue #64).

**Checkpoint**: US1 and US2 together are the shippable change (SC-010, SC-011, SC-012, SC-013).

---

## Phase 5: User Story 3 - Journey duration uses departure and arrival of the same trip (Priority: P2)

**Goal**: the duration rule is published and checked against real answers.

**Independent Test**: applying the contract's rule to the test trips gives the expected minutes,
with and without the destination arrival (SC-015).

- [X] T028 [P] [US3] Duration test in `services/core-api/tests/network_trips.rs` (NET-037, SC-015): add a helper `fn duration(a: &StopTime, b: &StopTime) -> chrono::Duration` implementing `b.arrival_at.unwrap_or(b.expected_at) - a.expected_at` from contracts/http-api.md; for a trip departing 07:20:00, arriving at its last stop 08:24:00 and departing 08:25:00, the terminal duration is 64 minutes, 65 with that arrival unknown, and an intermediate pair uses that stop's arrival; one pair spans the spring change on 2027-03-28 and is measured on UTC.
- [X] T029 [US3] Add the "Rules for consumers" of `specs/001b-arrival-departure/contracts/http-api.md` (one arrival time per stop, duration with its example, unknown arrival shown by `null`) to `specs/001-network-and-schedules/contracts/http-api.md`, marked "(001b)", and in `specs/001-network-and-schedules/contracts/identifiers.md` "What each consumer should know", add that `expected_local` is the departure and `arrival_local` the arrival or `null` (R13).

---

## Phase 6: User Story 4 - The derived timetable keeps both times (Priority: P2)

**Goal**: derived trips carry arrivals like official ones, and density uses the destination arrival.

**Independent Test**: deriving from a fixture keeps each official trip's times, gives inserted trips
the copied dwell, keeps `None`, and measures spans to the destination arrival (SC-014).

- [X] T030 [P] [US4] Tests in `tests/test_network_derived.py` (NET-038, NET-039): a kept official trip has the official `times` and `arrivals`; an inserted trip has, at every stop, the same arrival-to-departure time and running times as the trip it copies; a `None` arrival stays `None`; a fixture where the last arrival is 5 minutes before the last departure shows the window check ending the span at the arrival, and a `None` last arrival makes it end at the departure; ids `.d0` and `.dN` are unchanged by arrivals.
- [X] T031 [US4] In `scripts/network/derive.py` `spans_of`, end each span at `arrivals[-1]`, or `times[-1]` when it is `None` (R10); extend `METHOD` with: "An inserted trip keeps the arrival and departure at every stop of the earlier trip, shifted together, and a trip is under way from its first departure to its last arrival." Verify T030.
- [X] T032 [US4] Stop the usual stack with `docker compose down` (without `-v`, so its `pgdata` volume is kept, and because both stacks use the same host ports). Then start this branch's own stack with `ACTIVE_TIMETABLE=derived IMAGE_TAG=001b docker compose -p metro-001b up --build -d --wait`, so this branch's `0008` stays out of the usual `pgdata` volume and its images do not replace the `:local` ones, and confirm `GET /api/v1/trips?line=S1&date=2026-11-30` has `timetable_kind: "derived"` and both arrival fields on every stop time (quickstart 6). End with `IMAGE_TAG=001b docker compose -p metro-001b down -v`.

---

## Phase 7: User Story 5 - Reviewer traces each arrival to its source (Priority: P3)

**Goal**: the source record states where arrivals come from and lists every unknown one.

**Independent Test**: a fixture build writes the arrival statement, and every gap from R4 and R5
appears in `SOURCES.md` (SC-016).

- [X] T033 [P] [US5] Tests in `tests/test_network_snapshot.py` (NET-042, SC-016): the `netex-metro-mondego` source's `method` ends with the arrival statement of T034; with the fixtures of T012 and T013, the generated `SOURCES.md` lists the gaps `trip:{ref}:departure:{position}`, `trip:{ref}:arrival:{position}` and `trip:{ref}:arrivals`.
- [X] T034 [US5] In `scripts/network/build_snapshot.py` source records, append to the configured NeTEx `method`: "Arrivals come from ArrivalTime with ArrivalDayOffset, and departures from DepartureTime with DepartureDayOffset. The PDFs publish one time per stop and are compared with departures only (001b)." No counts: the equality of arrivals and departures in the current data is proven by T023. Check that `scripts/network/emit.py` `render_sources` prints the method and the new gaps, and change it only if it does not. Verify T033.

---

## Phase 8: Polish and cross-cutting

- [X] T035 Final rebuild (R12): rebuild as in T011; extend the scratchpad comparison so the only differences from `origin/main` are `schema_version`, the `arrivals` lists and the `method` texts of `netex-metro-mondego` and `derived-demo`. **The owner reviews** the comparison output and the new `services/core-api/data/network/SOURCES.md` before the PR leaves draft (constitution V).
- [X] T036 [P] Update `specs/001-network-and-schedules/contracts/http-api.md` (`StopTime` body and its bullets), `specs/001-network-and-schedules/contracts/snapshot-format.md` (version 2, `arrivals`, the tool's arrival rules) and `specs/001-network-and-schedules/data-model.md` (`stop_times.arrival_elapsed_seconds` with its two checks, the gap ids), each change marked "(001b)" (R13). Do not edit `specs/001-network-and-schedules/spec.md`.
- [X] T037 [P] In `scripts/network_e2e.py`, assert that every `stop_times` item of the trip answers it already requests has the keys `arrival_local` and `arrival_at`, and that on the current data they equal `expected_local` and `expected_at`.
- [ ] T038 [P] Tell Luís that `services/bus-simulator/tests/engine.rs` on #56 and #59 needs `arrival_local: None, arrival_at: None` in its `StopTime` literal once 001b is on `main` (R2), and tell André the fields are ready for review (T001). Keep the messages short (team rule).
- [X] T039 Run [quickstart.md](quickstart.md) scenarios 1 to 10 and the README checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo build --workspace --locked`, `python3 -m unittest discover -s tests -v`, the web checks, then the Compose checks on this branch's own stack: stop the usual stack with `docker compose down` (without `-v`, so its `pgdata` volume is kept, and because both stacks use the same host ports), run `IMAGE_TAG=001b docker compose -p metro-001b up --build -d --wait`, `python3 scripts/smoke.py` and `python3 scripts/network_e2e.py`, and end with `IMAGE_TAG=001b docker compose -p metro-001b down -v`. The project keeps this branch's `0008` out of the usual `pgdata` volume, and the tag keeps its images from replacing the `:local` ones the usual stack runs. Report any check blocked by the environment as unverified.
- [X] T040 Add one row to `docs/evidence/ai-log.csv` for the PR with the checks actually run, their results, failures and corrections, the owner's review of T035, and `not measured` where unknown.
- [ ] T041 Before merge, repeat T002: if `0008` is now on `main` from 004 or 007, renumber this feature's migration to the next free number and update the documents, before merging and never after. This branch's `0008` never runs on the usual local database (T027), so a renumbering leaves no local database behind.
- [X] T042 Address André's review of #89 (2026-11-30, changes requested): on 2026-03-29 a departure at 01:55 at stop A and an arrival at 02:05 at stop B mapped to instants 50 minutes apart in the wrong order, and 009's frontend dropped the trip. Instants of departures and arrivals now follow the GTFS rule, local noon of the service date minus 12 hours plus the elapsed seconds (`services/core-api/src/network/time.rs`; NET-014, NET-033), so times along a trip never go backwards across a clock change. Tests in `services/core-api/tests/network_time.rs` with André's example (directly and through `GET /api/v1/trips/{id}`) and the autumn change, seen failing against the old rule; `a_duration_across_the_spring_change_is_measured_on_utc` updated to the new local time. The 001 and 001b documents stating the old rule are updated (001 spec NET-014 and Edge Cases, 001 research R10, this spec's Edge Cases, both contracts' duration notes).

---

## Dependencies and execution order

```text
Phase 1 (T001 gate runs alongside; T002, T003)
  └─ Phase 2 Foundational: T004 → T005;  T006;  T007 → T008 → T009 → (T010 + T011 together)
       ├─ US1 (Phase 3): tests T012–T017 → T018 → T019;  T020;  T021;  T022
       │    └─ US2 (Phase 4): T023–T025 → T026, T027   (needs US1 answers)
       ├─ US3 (Phase 5): T028 needs T022;  T029 any time after T005
       ├─ US4 (Phase 6): T030 → T031 → T032   (needs T009 only; T032 needs T022)
       └─ US5 (Phase 7): T033 → T034   (needs T018, T019)
            └─ Polish (Phase 8): T035 after T031 and T034;  T036–T038;  T039 → T040;  T041 last
```

- US1 and US2 are both P1: together they are the agreed change. US2 depends on US1's answers.
- US3, US4 and US5 are independent of each other.
- T010 and T011 go in one commit, so the embedded-snapshot test never sees a version 1 file with a
  version 2 loader.

## Parallel examples

- **Foundational**: T004, T006 and T007 together (contracts, migration, tool fixtures).
- **US1 tests**: T012 (then T013, same file) in Python, alongside T014, T015, T016 and T017 (Rust,
  different files).
- **US1 implementation**: T018 → T019 in the tool, alongside T020, T021 and T022 in `core-api`.
- **After US1**: US3 (T028), US4 (T030) and US5 (T033) in parallel.
- **Polish**: T036, T037 and T038 together.

## Implementation strategy

1. **MVP (US1 + US2)**: Phases 1 to 4. The contract, storage, format, import rules, validation and
   answers, plus the compatibility and upgrade proof. This alone answers issue #64 for the frontend.
2. **US3**: the duration rule, published in the 001 contract and checked against answers.
3. **US4**: the derived timetable's span rule and method text.
4. **US5**: the arrival statement in the source record.
5. **Polish**: final rebuild reviewed by the owner, 001 contract documents, end-to-end script,
   checks, evidence row, migration number re-check.

One branch, `001b-arrival-departure`, on `main`. If the owner wants the contract reviewed before
the code, split Phase 2's T004 and T005 into a first PR, as 001 did.
