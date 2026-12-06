---

description: "Task list for 001-network-and-schedules"
---

# Tasks: Network and Schedules

**Input**: Design documents from `/specs/001-network-and-schedules/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout and recovery tests for
anything crossing a process or persistence boundary, and SC-001 to SC-008 are test criteria. Write
each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). IDs: US1 real network geometry (U1), US2 lines and
stops, US3 schedules and planned trips, US4 provenance, US5 labelled derived timetable.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- `NET-nnn`, `SC-nnn` and `ASM-nn` are from spec.md, `Rn` from research.md
- Constraint text in quotes is copied from [data-model.md](data-model.md) and must not be altered

## Path conventions

Existing Rust workspace: `crates/contracts`, `services/core-api`, `tests/` (Python process and tool
tests, run by `python3 -m unittest discover -s tests -v`), `scripts/`, `compose.yaml`. New: the module
directory `services/core-api/src/network/`, the tool in `scripts/network/`, and `data/network/`.

## Working rules for every task

- Version control through GitButler (`but`) only (AGENTS.md). Commit or push only when the owner asks.
  Never invent timings or checks in `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- Before a PR: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked --
  -D warnings`, `cargo test --workspace --locked`, `python3 -m unittest discover -s tests -v`, and the
  container checks from the README. Report anything blocked as unverified. This machine has Docker
  and no `cargo`, so Rust checks run in CI or in a container with the pinned toolchain.
- The raw inputs and the official PDFs never enter the repository (ASM-21, R4). Only the values in
  `data/network/pdf-reference/` do.
- The tool is Python 3 standard library only, and must run on Python 3.9 and later (R2).
- The Rust validator is the only implementation of NET-004, and its test of the embedded snapshot in
  CI is the gate (R2). The tool does not check NET-004.
- A disagreement between sources never stops the tool: it warns and records it. The tool stops only
  when an input cannot be read (R3).
- Every PR has its own row in `docs/evidence/ai-log.csv` (plan.md).

---

## Phase 1: Setup

- [X] T001 Create the GitButler branches with `but`: `001-network-and-schedules` holding `specs/001-network-and-schedules/`, the `docs/requirements.md` change and the contract tasks (T005 to T009), and `001-network-and-schedules-impl` stacked above it for the rest of the code, so the contract can be reviewed before the implementation.
- [ ] T002 **GATE (Spec and Plan approval)**: before any PR of this feature is merged, obtain the `review-spec` approval of `specs/001-network-and-schedules/spec.md` and approval of `specs/001-network-and-schedules/contracts/` from Miguel, Luís, André and Ivo (plan.md "Approvals needed"), and record who approved and when in the PR description. Settle the open items there: `ACTIVE_TIMETABLE` on the development deployment (R13) and the line colours (R15). Implementation from T005 onward may proceed on the branch meanwhile, and nothing merges until the approvals are in. This is the deliberate deviation from constitution III recorded in plan.md "Complexity Tracking", and each PR description must justify it (constitution Governance).
- [X] T003 Add `chrono-tz` to `[workspace.dependencies]` in `Cargo.toml`, reference it from `services/core-api/Cargo.toml` only, pin a real current version with `cargo add` (in CI or in a container with the pinned toolchain), and include the `Cargo.lock` change (R10). Verify with `cargo build --workspace --locked`. It is the only new crate. Do not add a JSON feature to `sqlx`: bind and read JSONB with `serde_json::Value`, as `services/core-api/src/outbox.rs` already does.
- [X] T004 [P] Create `data/network/build-config.json`: `netex_sha1` = `2fbe5b570c139580821dd0046ec9d65b8fccd577`; `snapshot_date` = `2026-11-09`; `area` = latitude 40.079569 to 40.234741, longitude -8.449876 to -8.200009; `shape_tolerance_m` = 10 (R6); `line_names` = S1 `Suburbano 1`, S2 `Suburbano 2`, U1 `Urbano 1`, U2 `Urbano 2`, U3 `Urbano 3`; `relations` by line and NeTEx direction = S1 outbound 21240141, S1 inbound 21240142, S2 outbound 21418636, S2 inbound 21418635, U1 outbound 21409151, U1 inbound 19653947, U2 outbound 21409407, U2 inbound 21409406, U3 outbound 21417393, U3 inbound 21417392; `relation_versions` = 19653947 v16, 21240141 v9, 21240142 v9, 21409151 v6, 21409406 v6, 21409407 v7, 21417392 v2, 21417393 v3, 21418635 v3, 21418636 v4; `service_day_type` (NeTEx `gtfs:service_id`) = `11` working_day, `10` saturday, `1` sunday_holiday; `day_codes` = working_day `wd`, saturday `sa`, sunday_holiday `sh`; `stop_aliases` = `{}`; `gaps` with one entry per row of the spec's differences table, each with `id` equal to its subject, `source_id` `netex-metro-mondego` and the table's outcome as `handling` (NET-006): `calendar:holidays-on-working-days`, `stop:alto-de-sao-joao` (ASM-20), `calendar:saturday-start`, `calendar:end-date`, `times:seconds`, `stop:solum`, `stop:per-direction-listings`; and `sources` metadata for `osm-network` (`title` "OpenStreetMap route relations of the Metrobus lines", `source` "OpenStreetMap API", ODbL 1.0, attribution "OpenStreetMap and contributors", method stating that OSM is the source of the line mapping by `ref` tags and termini (NET-001) and the R5 representative coordinate) and `netex-metro-mondego` (`title` "METRO MONDEGO NETEX", `source` "dados.gov.pt", published by AGIT with Metro Mondego as creator, CC BY 4.0, URL `https://dados.gov.pt/datasets/metro-mondego-netex`, attribution "Metro Mondego NeTEx dataset, created by Metro Mondego and published by AGIT, CC BY 4.0"), each with `retrieved_on` 2026-11-09 and `prepared_by` the person doing this task.

---

## Phase 2: Foundational (blocks every user story)

**Purpose**: the contract (NET-022), the access table, the schema and the shared module.

- [X] T005 [P] Create `crates/contracts/src/network.rs` and add `pub mod network;` to `crates/contracts/src/lib.rs`, implementing [http-api.md](contracts/http-api.md) exactly: `NETWORK_CONTRACT_VERSION: u16 = 1`; `Direction` (`outbound`, `inbound`); `DayType` (`working_day`, `saturday`, `sunday_holiday`); `Availability` (`service`, `no_service`, `no_timetable`); `TimetableKind` (`official`, `derived`); `LineDetail`, `Variant`, `VariantStop`, `StopSummary`, `TimetableRef { kind, valid_from }`, `Trip`, `StopTime`, `TripsAnswer`, `TripAnswer` (`trip: Option<Trip>`), `SourcesAnswer` with `validation: Validation`, `Validation { area, shape_tolerance_m }`, `Area`, `Source` (`url`, `attribution` and `method` optional), `Gap`. `LineSummary` stays in `contracts::api` unchanged. `service_date` and `valid_from` are `chrono::NaiveDate`; `expected_local` is `DateTime<FixedOffset>` and `expected_at` is `DateTime<Utc>`; `shape` is `Vec<[f64; 2]>` in `[lon, lat]` order. Add a `pub mod error` with the constants `INVALID_DATE` (`invalid_date`), `INVALID_QUERY` (`invalid_query`), `TRIP_OUT_OF_SERVICE` (`trip_out_of_service`) and `NETWORK_NOT_LOADED` (`network_not_loaded`); reuse `contracts::auth::error::NOT_FOUND` and `DATABASE_UNAVAILABLE`.
- [X] T006 Write contract tests in `crates/contracts/tests/network_contract.rs`: exact serialized enum values; each error constant's string; a `Trip`, `TripsAnswer` and `SourcesAnswer` round trip; `expected_local` serializes as RFC 3339 with its offset; `shape` serializes as `[[lon, lat], ...]`; `trip: null` round trips; no field named for urban simplification exists (NET-011); `NETWORK_CONTRACT_VERSION == 1`.
- [X] T007 Add the three public routes to `TABLE` in `services/core-api/src/access.rs` as `501` stubs for now: `GET /api/v1/stops/{id}`, `GET /api/v1/trips/{id}` and `GET /api/v1/network/sources`, with `Access::Public` and `todo_route!(get, "FR-01")`. Add them to `EXPECTED` in that file as `"P"`, and add `/stops/{id}`, `/trips/{id}` and `/network/sources` to the public row of `specs/002-auth-roles-devices/contracts/access-matrix.md`. Verify `access::tests` and `services/core-api/tests/access_matrix.rs` pass.
- [X] T008 [P] In `tests/test_services.py`, change `test_scaffolded_routes_name_their_requirement` to request `/api/v1/trips/x/occupancy` and expect requirement `FR-29`, because `/api/v1/stops` stops being a scaffold in this feature.
- [X] T009 Before opening the contract PR (T005 to T008 with the spec and plan documents), add its own row to `docs/evidence/ai-log.csv` with the real checks, failures, corrections and human review, citing FR-01, FR-01.1, FR-01.2, FR-01.4 and FR-01.5 (constitution V).
- [X] T010 Create `services/core-api/migrations/0004_network_schedules.sql` from [data-model.md](data-model.md). Never edit an applied migration. `DROP TABLE line_stops, line_shapes` (R16). `ALTER TABLE stops ADD COLUMN in_service BOOLEAN NOT NULL DEFAULT true`. Create in this order: `network_snapshot` (`singleton` boolean primary key, "always `true`" as `CHECK (singleton)`; `content_sha256` "hash of the embedded file; equal hash means no-op"; `schema_version` integer; `snapshot_date` date; `area` JSONB; `shape_tolerance_m` integer; `loaded_at` timestamptz); `source_records` (`id` primary key; `title`, `source`, `retrieved_on` date, `licence` "as stated, or `not stated` (NET-007)", `prepared_by` NOT NULL; `url`, `checksum`, `attribution`, `method` nullable); `data_gaps` (`id`, `subject`, `description`, `handling`, `source_record_id` references `source_records`); `route_variants` (`id` primary key, `line_id` references `lines`, `direction` CHECK "`outbound` or `inbound`", `origin_stop_id` and `destination_stop_id` reference `stops`, `shape` JSONB NOT NULL, `in_service` boolean NOT NULL DEFAULT true); `variant_stops` ("composite primary key" `(variant_id, position)`, `position >= 1`, `stop_id` references `stops`, `lat`, `lon`, `position_relation` bigint NOT NULL); `timetables` (`id` primary key, `line_id`, `day_type` CHECK "`working_day`, `saturday`, `sunday_holiday`", `kind` CHECK "`official` or `derived`", `valid_from` date NOT NULL, `source_record_id`, "Unique on `(line_id, day_type, kind)`"); `planned_trips` (`id` primary key, `timetable_id`, `variant_id`, `source_ref` nullable, `in_service` boolean NOT NULL DEFAULT true, "Index on `(timetable_id) WHERE in_service`"); `stop_times` ("composite primary key" `(planned_trip_id, position)`, `stop_id` references `stops`, `elapsed_seconds` integer CHECK "0 to 129600", "Index on `(stop_id, planned_trip_id)`").
- [X] T011 Create `services/core-api/src/network/mod.rs` and add `pub mod network;` to `services/core-api/src/lib.rs`. Define `ActiveTimetable { Official, Derived }` with `from_lookup(get)` reading `ACTIVE_TIMETABLE` (`official` or `derived`, default `official`, any other value is an error, R13), and `NetworkStatus` modelled on `bootstrap::BootstrapStatus` (`check()` returns `Err(reason)` until a load has succeeded, and carries the refusal summary after a refused snapshot). Add `active_timetable: ActiveTimetable` (default `Official`) and `network: Arc<NetworkStatus>` to `AppState` in `services/core-api/src/lib.rs`, with a builder `with_active_timetable`, so `AppState::new(db, config)` and `tests/common` keep their signatures.
- [X] T012 Create `services/core-api/src/network/snapshot.rs`: serde types for [snapshot-format.md](contracts/snapshot-format.md), using `deny_unknown_fields`, with positions and `relation` optional where that format allows null, and with `parse(bytes)` and a `sha256(bytes)` helper using the existing `sha2` crate.
- [X] T013 Create `services/core-api/tests/common/network.rs` and add `pub mod network;` to `services/core-api/tests/common/mod.rs`: `mini_snapshot()` returns a valid `snapshot::Snapshot` with the five lines, one short straight variant per direction for each line, one shared stop, coordinates inside its `area`, tolerance 10, one source record per dataset, and official timetables for all three day types; `mini_without_timetables()` is the same with `timetables` empty. Each test mutates a copy. Add `assert_contract::<T>(&reply.json)`, which deserializes the body into the contract type `T` (from `contracts::network` or `contracts::api`, or a `Vec` of either), serializes it back and asserts that it equals the body, so a missing or extra field fails (producer side of constitution III).
- [X] T014 Create `services/core-api/src/network/answers.rs`: `invalid_date()`, `invalid_query()`, `trip_out_of_service()`, `network_not_loaded()` through `platform::error`, reusing `crate::http::not_found` and `crate::http::database_unavailable`; `begin_read(pool)` opening a transaction and running `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY` and `SET LOCAL statement_timeout = '3s'` (R9, R19); `require_loaded(tx)` answering `503 network_not_loaded` when `network_snapshot` has no row and `database_unavailable` on a database error, so an outage is never reported as "not loaded" (NET-026, R14).

**Checkpoint**: the contract, access table and schema exist. The contract PR can open here.

---

## Phase 3: User Story 1 - Teams receive the real network geometry (Priority: P1) 🎯 MVP

**Goal**: all five lines with ordered stops, coordinates and shapes, validated and served before timetables exist (unblocker U1, NET-023).

**Independent Test**: load a snapshot with no timetable, and confirm through validation and the API that all five lines have ordered stops, coordinates and shapes.

### Tests for User Story 1

- [X] T015 [P] [US1] Write validation tests in `services/core-api/tests/network_validate.rs`, one per rule in data-model.md "Validation on load", each asserting refusal and that each problem's `failed`, `why` and `how_to_fix` are filled, name the offending item and mention no source file or function (SC-002, NET-004): missing line and an extra line; a variant with one stop; positions with a gap; a coordinate out of range and one outside `area`; a variant with an empty shape and one with a shape of one point; a stop beyond tolerance of its shape; stops out of order along the shape; a variant stop with no position (null in the file); a trip on an unknown variant; a trip with the wrong number of times; decreasing times; a timetable with an unknown source; a source missing its source, date, licence or author; a derived source with no method. Also assert that several problems are all reported together, that an empty `timetables` list is valid (NET-023), and that an unsupported `schema_version` is refused.
- [X] T016 [P] [US1] Write load tests in `services/core-api/tests/network_load.rs` with `#[sqlx::test]` (SC-006, NET-025): load twice gives no duplicates, no identifier changes and an unchanged `loaded_at` (hash no-op); two loads with `tokio::join!` give the same rows; a load forced to fail halfway, by a test-created trigger that raises on insert into `variant_stops`, leaves all previous data intact, and a retry after dropping the trigger succeeds; a refused snapshot changes nothing; a stop or variant absent from a new snapshot is out of service with its row kept; it returns to service when present again (data-model.md "State transitions").
- [X] T017 [P] [US1] Write geometry API tests in `services/core-api/tests/network_geometry.rs` with `#[sqlx::test]` and `common::Api`: with `mini_without_timetables()` loaded, `GET /api/v1/lines/{id}` returns each variant with positions from 1, real per-direction `lat` and `lon`, and `[lon, lat]` shape; `GET /api/v1/stops` returns representative coordinates and `lines`; before any load both answer `503 network_not_loaded`. Every success body passes `assert_contract`. While a task alternates loads of two different snapshots, every `GET /api/v1/lines/{id}` answer equals the full answer of one of them (NET-025, R9).
- [X] T018 [P] [US1] Write tool tests in `tests/test_network_snapshot.py` with small fixtures in `tests/fixtures/network/` (a minimal `netex.xml` zipped by the test, OSM relation JSON files, a small config): ways join in either orientation into one polyline; a relation with a break warns, records it and still produces a result, which NET-004 then judges; the shape is cut between the variant's first and last stop, including a short trip; the representative coordinate is the mean of distinct positions (R5); a stop missing from its own relation borrows the position closest to the shape from another relation of the same direction and records the relation, and with no such position the file is written with a null position and a warning (NET-003); `(asc)` and `(desc)` stops merge; Alto de São João is removed and listed as a gap; a NeTEx zip with another SHA-1, or a relation with another version, warns, records it and still builds; a gap's `id` is its subject, and a warning about a subject already in `gaps` prints and adds no second entry; a direction with no relation, or a terminus with no position, warns and writes an empty `shape`; a line colour gets a leading `#`; identifiers follow R7; a missing or unreadable input stops the tool and writes no file, and its message has `FAILED:`, `WHY:` and `HOW TO FIX:` sections that name the item and mention no source file or function of the tool; a result invalid under NET-004 is still written, because the tool does not check NET-004; two builds give byte-identical output.
- [X] T019 [P] [US1] Write failure tests in `services/core-api/tests/network_failure.rs` (constitution IV, R19, NET-025, NET-026): with `#[sqlx::test]`, while another connection holds `LOCK TABLE route_variants IN ACCESS EXCLUSIVE MODE`, `GET /api/v1/lines/{id}` answers `503 database_unavailable` within 5 s, and once the lock is released the same request succeeds with no restart. For the retry helper from T028, with a zero delay: database errors on two attempts and success on the third make three attempts and leave the status ready; a refused snapshot makes one attempt and `check()` carries the refusal; before any result `check()` is `Err`. While another connection holds the load's advisory lock, a load with a 1 s limit returns a database error and changes nothing, and once the lock is released a retry succeeds (R19).

### Implementation for User Story 1

- [X] T020 [US1] Create `scripts/network/report.py`. Provide `stop(failed, why, how_to_fix)`, used only for an input that is missing or cannot be read, which prints the three labelled sections and exits with an error, and whose messages name the file and say what to change, without referring to code (NET-006). Provide `warn(subject, detail, outcome, source_id)`, which prints to standard error and adds an entry to `gaps` with `id` equal to `subject`, unless `gaps` already has that subject, so that a seeded gap is not duplicated (R3). The tool does not check NET-004 (R2).
- [X] T021 [P] [US1] Create `scripts/network/netex.py`: open the zip passed by path, compare its SHA-1 with the configuration (a different file warns and the real value is recorded), and parse `netex.xml` (namespace `http://www.netex.org.uk/netex`) with `xml.etree.ElementTree`. Read `ScheduledStopPoint` names, `Line` (`Name` is the line id S1 to U3, `ShortName` is a colour name and must not be used, `Presentation/Colour`), `Route` (`LineRef`, `DirectionType`) and `ServiceJourneyPattern` (`pointsInSequence`). Strip ` (asc)` and ` (desc)` to get the base stop name (R3), and drop Alto de São João from stop sequences.
- [X] T022 [P] [US1] Create `scripts/network/osm.py`: read `{relation_id}.json` from the directory argument (the JSON form of the OSM API `relation/{id}/full`), comparing each relation's version with `relation_versions` (a different version warns and is recorded). Take stop positions from node members whose role starts with `stop`, and join way members with an empty role into one polyline, warning on any break, recording it and joining in member order (R6). Provide the position for a stop in a variant: the variant's own relation, else the position closest to the shape from another relation in the configuration with the same NeTEx direction, recording that relation through `warn` from T020, else null with a warning. Tolerance is judged by the validator (NET-003, R6). Provide the mean representative coordinate rounded to 7 decimals (R5), and the cut of a polyline between two stop positions, which is empty with a warning when either has no position (R3).
- [X] T023 [P] [US1] Create `scripts/network/identifiers.py` with the line, stop and variant forms in R7: a lowercase ASCII slug of the base name, stripped of diacritics, with `stop_aliases` from the configuration taking precedence; variant `{line}-{origin_slug}-{destination_slug}`. Allowed characters are "ASCII letters, digits, `-` and `.`" ([identifiers.md](contracts/identifiers.md)).
- [X] T024 [US1] Create `scripts/network/emit.py` and the entry point `scripts/network/build_snapshot.py` (arguments `--netex`, `--osm-dir`, `--no-timetables`; default output `services/core-api/data/network/snapshot.json`). Write [snapshot-format.md](contracts/snapshot-format.md) with `schema_version: 1`, UTF-8, stable key and item order, and one item per line for lines, stops, variants and trips, so that diffs are reviewable and the output is reproducible. Build the five lines, the 36 stops and the 18 variants; each variant uses the relation for its line and NeTEx direction in the configuration, including Corvo and Lousã - Estação short trips (ASM-23). Write no file if the tool stops. A stop with no position is written with null coordinates and a warning. A direction with no relation in the configuration is written with an empty `shape` and a warning, and a line missing from `line_names` uses its id as its name, with a warning (R3). Use the configured line colour and fall back to the NeTEx colour with a leading `#` (R15). Coordinates and shapes come from OSM and stop order from the NeTEx (NET-005).
- [X] T025 [US1] Implement `services/core-api/src/network/validate.rs`: `validate(&Snapshot) -> Vec<Problem>`, the only implementation of these rules (R2), where `Problem` has `failed`, `why` and `how_to_fix` and says what to change in the inputs or in `data/network/build-config.json`, without referring to code (NET-004), covering every rule in data-model.md "Validation on load", plus duplicate ids, unresolved references, `elapsed_seconds` "0 to 129600", and `schema_version == 1`. Distance and order use an equirectangular projection (`x = lon * 111320 * cos(40.2°)`, `y = lat * 110540`, in metres): each stop position projects onto its nearest shape segment, must be within `shape_tolerance_m`, and distance along the shape must increase strictly (R6). A shape with fewer than two points is one problem for that variant, and its stops are not projected. Run T015.
- [X] T026 [US1] Implement `services/core-api/src/network/load.rs` per R8: validate in memory first; then one transaction with `SET LOCAL statement_timeout` taken from a parameter (60 s in normal use, R19), taking an advisory lock (a public constant, distinct from the bootstrap lock), comparing the SHA-256 with `network_snapshot` and stopping if equal; upsert `source_records`, `data_gaps`, `lines` (replacing colours), `stops`, `route_variants` (`origin_stop_id` and `destination_stop_id` from the first and last stop), `timetables` and `planned_trips`; for items in the snapshot, replace `variant_stops` and `stop_times`, using `UNNEST` bulk inserts; mark absent stops, variants and trips `in_service = false`, restore those present, keep "Rows ... never deleted by a load"; and store the hash, `area` and `shape_tolerance_m`. Run T016.
- [X] T027 [US1] Generate the real geometry snapshot: use the NeTEx zip (SHA-1 in T004) and the ten OSM relations retrieved on 2026-11-09, kept outside the repository, and run `python3 scripts/network/build_snapshot.py --no-timetables` to write `services/core-api/data/network/snapshot.json`. Keep those inputs where the team can reach them and name the location in the PR description, so the build can be repeated (quickstart 1). If any input is retrieved again, update `retrieved_on`, `netex_sha1` and `relation_versions` in `data/network/build-config.json` and review every warning, because the sources may have changed.
- [X] T028 [US1] Add to `services/core-api/src/network/mod.rs` `EMBEDDED: &[u8] = include_bytes!("../../data/network/snapshot.json")` and `run_with_retry(db, status)`, modelled on `bootstrap::run_with_retry` and built on a helper that takes the attempt and the delay, so T019 can test it: a database error, including the load time limit, retries after 3 s; a refused snapshot logs every problem, sets the status and stops retrying, leaving previous data consultable (R1, R8, R19). In `services/core-api/src/main.rs`, after `migrate_with_retry`, run it concurrently with bootstrap and add `.extra("network", ...)` to the `Readiness`.
- [X] T029 [US1] Write `services/core-api/tests/network_embedded.rs`: the embedded snapshot passes `validate`, which is the CI gate for an invalid snapshot (R2, R8), and on failure the test prints every problem with what failed, why and how to fix it. The snapshot has 5 lines, 18 variants (S1 and S2 six each, U1, U2 and U3 two each), 36 stops, no Alto de São João, one coordinate per stop, and Solum in the U1 Vale das Flores to Coimbra B variant with a `relation` other than 19653947 (SC-001, NET-001, NET-002, NET-003).
- [X] T030 [US1] Implement in `services/core-api/src/network/query.rs` and `services/core-api/src/network/handlers.rs`: `get_line` (`GET /api/v1/lines/{id}`) and `list_stops` (`GET /api/v1/stops`, each stop once with its `lines`), in-service items only, inside `begin_read` and `require_loaded`. Replace both `todo_route!` stubs in `services/core-api/src/access.rs` and keep `Access::Public` (NET-015, NET-016). Run T017.

**Checkpoint**: unblocker U1 is deliverable. The simulator (003) and the map (009a) can use real geometry with no timetable.

---

## Phase 4: User Story 2 - Passenger consults lines and their stops (Priority: P1)

**Goal**: without an account, a passenger sees the lines, the ordered stops of each line, and the lines serving a stop.

**Independent Test**: with no session, request the lines, one line and the stops, and compare the answers with the loaded snapshot.

### Tests for User Story 2

- [X] T031 [P] [US2] Write tests in `services/core-api/tests/network_lines_stops.rs` with `#[sqlx::test]`, with no credentials throughout (NET-019): `GET /api/v1/lines` returns the five lines with the `LineSummary` body and the colours from the snapshot; `GET /api/v1/stops/{id}` for a shared stop lists all its lines; a stop served by several lines appears once in `GET /api/v1/stops`; an unknown line and an unknown stop answer `404 not_found`; an out-of-service stop answers `404` and is not listed; before any load, `GET /api/v1/lines` answers `503 network_not_loaded`. Every success body passes `assert_contract`. While a task alternates loads of two snapshots, each `GET /api/v1/stops/{id}` answer is entirely one or the other (NET-025).

### Implementation for User Story 2

- [X] T032 [US2] Move `list_lines` from `services/core-api/src/routes.rs` to `services/core-api/src/network/handlers.rs`, keeping the body and `ORDER BY code`, inside `begin_read` and `require_loaded`. Keep `list_vehicles` in `routes.rs`. Implement `get_stop` (`GET /api/v1/stops/{id}`) the same way. Update both entries in `services/core-api/src/access.rs`. Run T031.
- [X] T033 [US2] In `tests/test_services.py`, confirm that `test_public_routes_are_unchanged` still gets `503 database_unavailable` from `GET /api/v1/lines` with no database, and add `GET /api/v1/stops`, `/api/v1/stops/x` and `/api/v1/lines/S1` to the same assertion (NET-026).
- [X] T034 [US2] Before opening the geometry PR (Foundational, US1 and US2), add its own row to `docs/evidence/ai-log.csv` with the real checks, failures, corrections and human review, citing FR-01, FR-01.1 and FR-01.2 and the CI run URL.

**Checkpoint**: US1 and US2 together are the geometry delivery of plan.md step 2.

---

## Phase 5: User Story 3 - Passenger consults schedules and planned trips (Priority: P1)

**Goal**: official planned trips for a line or a stop on a service date, by day type, with expected times.

**Independent Test**: load a timetable with different trips per day type, query one date of each type and one public holiday, and confirm that each returns only its own trips.

### Tests for User Story 3

- [X] T035 [P] [US3] Write `services/core-api/tests/network_calendar.rs` (R11, NET-010): 2026-11-10 is `working_day`, 2026-11-14 `saturday`, 2026-11-15 `sunday_holiday`; 2026-12-08 (a Tuesday) and 2027-05-01 (a Saturday) are `sunday_holiday`; in 2026, Good Friday is 04-03, Easter 04-05 and Corpus Christi 06-04; in 2027, 03-26, 03-28 and 05-27; every fixed holiday in R11 for two years; a municipal holiday date is not a holiday (ASM-22).
- [X] T036 [P] [US3] Write `services/core-api/tests/network_time.rs` (R10, NET-014, SC-005): elapsed 24:08 on service date 2026-11-10 is 00:08 local on 2026-11-11; on the spring change, service date 2027-03-27 with elapsed 25:20 does not exist and gives 02:20 `+01:00`, which is 01:20 UTC; on the autumn change, service date 2026-10-24 with elapsed 25:20 uses its first occurrence, 01:20 `+01:00`, which is 00:20 UTC; winter and summer offsets on ordinary dates.
- [X] T037 [P] [US3] Write tool tests in `tests/test_network_timetables.py`, one per R3 row: pairing is one to one and takes the smallest differences first, and one missing trip does not change the pairs of the later trips; a pair exactly 10 minutes apart is still a pair, and one more than 10 minutes apart counts as only in one source on both sides; a difference of 30 s or less keeps the NeTEx time; more than 30 s uses the PDF time and records it; a suburban trip only in the PDFs is added with the PDF times and a `p` identifier; one whose stop list matches no variant is not added, warns and is recorded; one only in the NeTEx is removed and recorded; a different stop list keeps the NeTEx trip, warns and records it; an urban first or last trip within 30 s agrees; an urban first or last trip more than 30 s away takes the PDF departure at its first stop, keeps the NeTEx times at the other stops, warns and records it; if that makes times decrease, the file is still written and the validator refuses it; a stop name difference keeps the NeTEx name, warns and records it; a stop only in OSM is not added, warns and is a gap; no source disagreement stops the tool, and every warning names the item; urban interval ranges are not compared; NeTEx calendar dates only assign the day type; a service with no day type in the configuration, or a trip with no `gtfs:trip_id`, warns and leaves the trip out; times are `DepartureTime` plus 86400 per `DepartureDayOffset`.
- [X] T038 [US3] Add identifier tests to `tests/test_network_timetables.py` (R7, NET-021): official id `{variant}.{day_code}.{gtfs_trip_id}`; the same id when only times change; with renumbered source trips, the previous snapshot supplies the id for a trip with the same variant, day type and times; a trip that moves variant or day type gets a new id; a build with no previous snapshot works.
- [X] T039 [P] [US3] Write API tests in `services/core-api/tests/network_trips.rs` with `#[sqlx::test]`, covering every row of "Availability" and "Errors" in [http-api.md](contracts/http-api.md) (NET-017, NET-020): each day type returns only its trips, and a holiday on a working day and on a Saturday returns `sunday_holiday` trips (SC-005); with `line`, ordered by first departure with every stop; with `stop`, ordered by elapsed time with one `stop_times` item and after-midnight trips last with their real date (NET-018); `dated_trip_id` is `{planned_trip_id}@{service_date}`; `date` missing or not real is `400 invalid_date`; both or neither of `line` and `stop` is `400 invalid_query`; a line with no timetable, and a date before `valid_from`, are `no_timetable`; a stop on a day with no trips there is `no_service`; `GET /api/v1/trips/{id}` for another day type is `no_service` with `trip: null`; unknown id is `404`; a later date with no end date is answered (ASM-13). Every success body passes `assert_contract`; `GET /api/v1/trips/{id}` has every stop in travel order; with `stop`, `timetable.valid_from` is the earliest among the stop's lines. While a task alternates loads of two snapshots, each answer is entirely one or the other (NET-025).
- [X] T040 [P] [US3] Write `services/core-api/tests/network_retire.rs` with `#[sqlx::test]` (NET-021, SC-006): a new snapshot without a trip marks it out of service, keeps its row and `stop_times`, removes it from lists, and `GET /api/v1/trips/{id}` answers `410 trip_out_of_service`; a trip with only its times changed keeps its id with new times; a timetable with no in-service trip left counts as `no_timetable` (`timetables` has no `in_service` column).

### Implementation for User Story 3

- [X] T041 [US3] Confirm the holiday list (owner decision, R11): read article 234 of the Código do Trabalho on Diário da República, compare it with the R11 list, and if they differ stop and tell the owner. Add a `holidays-national` source to `sources` in `data/network/build-config.json` with that URL, `title` "Mandatory public holidays, article 234 of the Código do Trabalho", `source` "Diário da República", `retrieved_on` the date it was read, `prepared_by` the person doing this task and the licence as the site states it, or `not stated`, and gaps in `gaps` for municipal holidays (ASM-22) and the Good Friday local substitution (R11).
- [X] T042 [US3] Transcribe the PDF values (owner decision, R4) into `data/network/pdf-reference/suburban-trips.csv` (`day_type,origin,destination,table_position,stop,time`, one row per stop of each trip) and `data/network/pdf-reference/urban-first-last.csv` (`day_type,origin,destination,first_departure,last_departure`), with times after midnight written from 24:00 (a printed `0:22` is `24:22`). Add source records for both PDFs to `data/network/build-config.json`, with `title` "Linha Suburbana" and "Linha Urbana", `source` "Metro Mondego official timetable PDF", `retrieved_on` 2026-11-09, `prepared_by` the person doing this task, the licence "not stated", URL `https://metromondego.pt/en/travel`, file names and valid-from 2026-09-10 (NET-028). The urban record states that only first and last trips could be verified (NET-011). Compare the suburban PDF's headline intervals with its tables and add each difference to `gaps` in the configuration (NET-006). The PDFs stay out of the repository.
- [X] T043 [US3] Extend `scripts/network/netex.py` with trips: each `ServiceJourney` gives its `gtfs:trip_id` key value (the source trip number, because `Name` is shared between trips, R7), day type through `gtfs:service_id` and `service_day_type`, and `passingTimes` as `DepartureTime` plus 86400 per `DepartureDayOffset`. A service with no day type in the configuration, or a trip with no `gtfs:trip_id`, warns and leaves the trip out (R3). Every stop of every trip has a published time and none is estimated (NET-009).
- [X] T044 [US3] Create `scripts/network/precedence.py` implementing every row of the R3 table. Match suburban trips one to one within their group (line, day type, direction and termini), taking the smallest mean difference over shared stops first, so that no trip is paired twice, and treat a pair more than 10 minutes apart as only in one source on both sides. A trip only in the PDFs whose stop list matches no variant is not added. Every disagreement goes through `warn` from T020 and ends in `gaps`, and none stops the tool (NET-006, [snapshot-format.md](contracts/snapshot-format.md)). Headline intervals are not parsed: T042 enters their differences (R3). Run T037.
- [X] T045 [US3] Extend `scripts/network/identifiers.py` with the trip forms and the comparison with the previously committed snapshot (R7): official `{variant}.{day_code}.{gtfs_trip_id}`, and `{variant}.{day_code}.p{table_position}` for a trip only in the PDFs, with `source_ref` set to `p{table_position}`. Run T038.
- [X] T046 [US3] Implement `services/core-api/src/network/calendar.rs`: `day_type(date)` in the order in data-model.md "Day type of a date", with the R11 holidays computed by the Gregorian computus for any year. Run T035.
- [X] T047 [US3] Implement `services/core-api/src/network/time.rs` with `chrono-tz`: from service date and elapsed seconds, build the local wall-clock time on the service date plus any day offset and resolve it in `Europe/Lisbon`. A time that does not exist moves forward by the gap, and an ambiguous one uses its first occurrence. Return `expected_local` and `expected_at`. Run T036.
- [X] T048 [US3] Regenerate the snapshot without `--no-timetables` into `services/core-api/data/network/snapshot.json`, with `valid_from` 2026-09-10 on every official timetable and `kind: official`. Extend `services/core-api/tests/network_embedded.rs`: 979 official trips, one official timetable for each of the 15 combinations of line and day type, and no time for Alto de São João.
- [X] T049 [US3] Implement trips in `services/core-api/src/network/query.rs` and `services/core-api/src/network/handlers.rs`: `list_trips` (`GET /api/v1/trips`) and `get_trip` (`GET /api/v1/trips/{id}`), filtered by `state.active_timetable`, inside `begin_read` and `require_loaded`. Check in this order: `date` (400), loaded (503), existence, retired, day type and `valid_from`. A retired trip of the active timetable answers `410`, and any trip of the other timetable answers `404` (NET-013). A timetable counts only if it has an in-service trip. With `stop`, `timetable.valid_from` is the earliest among the stop's lines, and only lines whose `valid_from` has passed contribute trips. Replace the `GET /api/v1/trips` stub and the `GET /api/v1/trips/{id}` stub in `services/core-api/src/access.rs`. Run T039 and T040.

**Checkpoint**: the official timetable is consultable. Features 003 and 004 can build on planned trips.

---

## Phase 6: User Story 4 - Reviewer traces the data to its sources (Priority: P2)

**Goal**: every dataset has source, date, licence and author, and gaps and differences are visible.

**Independent Test**: take any line, stop or timetable, follow it to a source record entry, and compare a sample of times with the official PDF.

### Tests for User Story 4

- [X] T050 [P] [US4] Write `services/core-api/tests/network_sources.rs` with `#[sqlx::test]`: `GET /api/v1/network/sources` has `snapshot_date`, `active_timetable`, `validation.area`, `validation.shape_tolerance_m`, every source with source, date, licence and author, gaps with their `source_id`; a source with no stated licence reads `not stated` (NET-007); before any load it answers `503 network_not_loaded`. The success body passes `assert_contract`. While a task alternates loads of two snapshots, each answer is entirely one or the other (NET-025).
- [X] T051 [P] [US4] Add tests to `services/core-api/tests/network_embedded.rs` (SC-004, NET-007, NET-008): every source record is complete; attributions name OpenStreetMap and AGIT; the OSM source names OSM as the source of the line mapping (NET-001); a gap exists for `stop:alto-de-sao-joao` (ASM-20); the urban source states that only first and last trips were verified (NET-011).
- [X] T052 [P] [US4] Add tests to `tests/test_network_snapshot.py`: `SOURCES.md` lists every dataset, every gap, each difference in the spec's table, the area and the tolerance, and is byte-identical between two builds.

### Implementation for User Story 4

- [X] T053 [US4] Extend `scripts/network/emit.py` to write `services/core-api/data/network/SOURCES.md` from `sources`, `gaps`, `area` and `shape_tolerance_m`, and regenerate it with the snapshot. Run T052.
- [X] T054 [US4] Implement `get_sources` (`GET /api/v1/network/sources`) in `services/core-api/src/network/query.rs` and `services/core-api/src/network/handlers.rs`, inside `begin_read` and `require_loaded`, building `attributions` from each source's `attribution`, `validation` from `network_snapshot`, and `active_timetable` from the state. Replace the stub in `services/core-api/src/access.rs`. Run T050 and T051.
- [X] T055 [US4] **GATE (SC-003)**: a person, not the AI, who may be the feature owner, does a small spot check against the official PDFs: for each of the five lines and three day types, the first departure; and for S1 and S2, on each day type, the arrival of one trip from the middle of the table that ends before Serpins, or the nearest available trip if there is none. The person records the outcome and the reviewer in `docs/evidence/ai-log.csv`. The result must be 0 differences above 30 seconds, other than those NET-006 keeps and the source record lists. The full comparison with the PDFs is the automated one.

**Checkpoint**: the source record is complete and independently reviewed.

---

## Phase 7: User Story 5 - The demo shows buses moving under a labelled timetable (Priority: P2)

**Goal**: a denser timetable derived from the official one, always labelled, and selected per environment.

**Independent Test**: generate the derived timetable, check its density over 10-minute windows, and confirm that every exposure carries the derived label.

### Tests for User Story 5

- [X] T056 [P] [US5] Write tool tests in `tests/test_network_derived.py` (R12, R7): every official trip is kept with id `{official_id}.d0` and its `source_ref`; an inserted trip is at the midpoint between consecutive trips of the same variant, with the running times of the earlier trip, has id `{earlier_official_id}.d{n}` with `n` from 1 in time order, and has `source_ref` null; at least one round always runs; after four rounds with a window still empty, the tool warns, records it and still writes the files; no 10-minute window, sliding by 60 s from the line's first departure to its last arrival, lacks a trip under way; stop sequences and lines are unchanged; each derived timetable has more trips than its official one.
- [X] T057 [P] [US5] Write `services/core-api/tests/network_active.rs` with `#[sqlx::test]` (NET-012, NET-013, SC-004): with `Derived` active, every trip answer has `timetable_kind: "derived"` and `timetable.kind: "derived"`, and an official id answers `404`; with `Official` active the reverse holds; a retired trip of the other timetable answers `404`, not `410`; `active_timetable` in `GET /api/v1/network/sources` matches; both timetables stay stored under either setting.
- [X] T058 [P] [US5] Add to `tests/test_services.py` a test that starts `core-api` with `ACTIVE_TIMETABLE=weekly` and asserts that the process exits with an error (R13).

### Implementation for User Story 5

- [X] T059 [US5] Create `scripts/network/derive.py` per R12, called from `scripts/network/build_snapshot.py`, writing `kind: derived` timetables with `valid_from` from the official one and a `derived-demo` source record with the method, `title` "Derived demo timetable", `source` "derived from the official timetable", `retrieved_on` the snapshot date, `prepared_by` the person running the build and the licence `not stated` (NET-007). Run T056.
- [X] T060 [US5] Regenerate `services/core-api/data/network/snapshot.json` and `services/core-api/data/network/SOURCES.md`. Extend `services/core-api/tests/network_embedded.rs`: density as in T056 for all 15 combinations of line and day type, and more trips than official for each (SC-008). Do not assert the prototype's trip count.
- [X] T061 [US5] In `services/core-api/src/main.rs`, read `ActiveTimetable::from_lookup` before connecting to any dependency, exit with an error on an invalid value, and apply `with_active_timetable`. Add `ACTIVE_TIMETABLE: ${ACTIVE_TIMETABLE:-official}` to the `core-api` environment in `compose.yaml`; the value settled in T002 for the development deployment goes in that deployment's environment. Run T057 and T058.

**Checkpoint**: all user stories work independently.

---

## Phase 8: Polish and cross-cutting

- [X] T062 [P] Create `scripts/network_e2e.py`, standard library only, in the style of `scripts/auth_e2e.py`, using only the published contract: quickstart scenarios 2, 4, 5 and 10 against the Compose stack. Add it to `.github/workflows/ci.yml` after `python3 scripts/auth_e2e.py`.
- [X] T063 Add to `.github/workflows/ci.yml` the failure-isolation check (NET-024, SC-007): after the existing `docker compose stop notifications bus-simulator telemetry-gateway nats`, also stop `payment-mock` and run `python3 scripts/network_e2e.py --consult-only`; then restart as today. Then stop `postgres`, assert `503 database_unavailable` and never an empty list, start it again, and assert that consultation and `/readyz` recover without restarting `core-api` (R19, quickstart 12). Add the `--consult-only` and `--recovery` modes to `scripts/network_e2e.py`.
- [X] T064 [P] Extend the assertion from T033 in `tests/test_services.py` with `/api/v1/trips?line=S1&date=2026-11-10`, `/api/v1/trips/x?date=2026-11-10` and `/api/v1/network/sources`: each answers `503 database_unavailable` with no database, and never an empty list (NET-026, quickstart 12).
- [X] T065 [P] Add a README.md section: `ACTIVE_TIMETABLE` and its values; how to rebuild the snapshot (`scripts/network/build_snapshot.py`, its inputs outside the repository, what its warnings mean, that it stops only for an input it cannot read, and that the embedded-snapshot test in CI is what refuses an invalid result); and the attributions that display components must show (NET-007).
- [X] T066 Run every scenario in `specs/001-network-and-schedules/quickstart.md`: scenarios 3, 7, 8 and 9 through their `#[sqlx::test]` tests, because the stack can load only the embedded snapshot, and the others on the Compose stack. Record real results. SC-009 (NET-027) is reported as not measured until feature 015.
- [X] T067 Run the full check list in "Working rules" and, before opening the final PR, record its own row in `docs/evidence/ai-log.csv` with the real checks, failures, corrections and human review, citing FR-01, FR-01.1, FR-01.2, FR-01.4 and FR-01.5 and the CI run URL.
- [ ] T068 Update the 001 boxes in `docs/team-plan.md`, each only when its condition holds: tick Spec and Plan when T002 is complete; tick Built only when the implementation is merged to `main` with green CI and an evidence row (T067); tick Dev only after the feature has been verified on the development deployment. Notify Luís and André that U1 is available when the geometry reaches `main` (the PR with T034).

---

## Dependencies and execution order

### Phase dependencies

- Setup (T001-T004) first. T002 gates merging, not implementation on the branch (plan.md "Complexity Tracking").
- Foundational (T005-T014) blocks every user story.
- US1 comes before all other stories, because they read data it loads.
- Polish follows the stories it covers.

### Story dependencies

| Story | Depends on | Can run alongside |
| --- | --- | --- |
| US1 | Foundational | none |
| US2 | US1 | US3 |
| US3 | US1 | US2 |
| US4 | US1; US3 for the timetable sources | US5 |
| US5 | US3 | US4 |

### Within a story

Tests first and failing, then implementation. In US1: T020 to T024, then T027, then T028 (the embedded file must exist to compile) and T029. T025 and T026 can run alongside the tool. In US3: T041 and T042 before T044 and T048.

### Parallel opportunities

- Foundational: T005 with T010; T006 after T005; T012 after T011, and T013 after T012.
- US1: tests T015 to T019 together; T020 first, then T021, T022 and T023 together.
- US3: tests T035, T036, T037, T039 and T040 together, and T038 after T037; T046 and T047 alongside the tool tasks T043 to T045.
- US2 and US3 can be split between two people after US1.

### Parallel example: User Story 1

```text
Task: "T015 validation tests in services/core-api/tests/network_validate.rs"
Task: "T016 load tests in services/core-api/tests/network_load.rs"
Task: "T017 geometry API tests in services/core-api/tests/network_geometry.rs"
Task: "T018 tool tests in tests/test_network_snapshot.py"
```

### Parallel example: User Story 3

```text
Task: "T035 calendar tests in services/core-api/tests/network_calendar.rs"
Task: "T036 clock-change tests in services/core-api/tests/network_time.rs"
Task: "T039 trip API tests in services/core-api/tests/network_trips.rs"
Task: "T040 retirement tests in services/core-api/tests/network_retire.rs"
```

---

## Implementation strategy

### Contract first, then U1

1. **First PR**: Phase 1 and the contract tasks of Phase 2 (T005 to T009), so consumers can start from the approved Plan. Evidence row: T009.
2. **Geometry PR**: rest of Foundational, US1 and US2. US1 is unblocker U1, due 2026-11-06 in `docs/team-plan.md`, and merges with no timetables (NET-023). Evidence row: T034.
3. **Final PR**: US3 delivers the official timetable, which 003 and 004 need, and US4, US5 and Polish complete the feature. Evidence row: T067. If this work is split into more PRs, each gets its own row.

### Stop points

Stop and validate at each checkpoint, run the checks in "Working rules", and do not tick Built until the implementation is merged to `main` with green CI and an evidence row.

## Notes

- The snapshot is regenerated three times (T027, T048, T060). Each run is reproducible from the same inputs.
- `web/src/api/types.ts`, the simulator's `Route::placeholder`, the admin console and trip subscriptions are not changed by 001 (plan.md).
- Open item owned by reviewers: `ACTIVE_TIMETABLE` on the development deployment (T002). R15 records the line colours.
