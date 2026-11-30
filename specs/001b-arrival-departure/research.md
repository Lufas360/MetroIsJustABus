# Research: Separate Arrival and Departure Times

Decisions for [plan.md](plan.md). Each names the spec requirement it serves. Numbers continue
independently of 001's R1..R19; "001 Rn" refers to `specs/001-network-and-schedules/research.md`.

## R1. Contract shape (NET-034, NET-035, NET-036)

- **Decision**: `StopTime` gains `arrival_local` and `arrival_at`, flat, next to `expected_local` and
  `expected_at`, with the same types made optional. Both are always serialised; an unknown arrival is
  `null` in both. On deserialisation both default to `null` when absent (`#[serde(default)]`), so a
  consumer built on the new types can still read an answer from an older producer. serde's derive
  already treats a missing `Option` field as `None`; the attribute is kept to state the intent, and the
  guarantee is the contract test of tasks T004, which deserialises a `StopTime` without the two fields.
- **Rationale**: these names and the null rule were agreed on issue #64. A field that is always present
  separates "unknown" (`null`) from "producer too old to know" (absent), which André asked to be
  explicit. Same formats as `expected_*` means consumers reuse their parsing.
- **Alternatives**: a nested `arrival: { local, at } | null` (one null, but not the agreed names);
  omitting the fields when unknown (absence would mean two things); adding `departure_local` and
  `departure_at` aliases (duplicates data, and #64 agreed that `expected_*` stays the departure). The
  withdrawn local experiment recorded in `docs/evidence/ai-log.csv` (2026-11-13) used aliases; this
  plan does not.

## R2. Versioning and Rust source compatibility (NET-036)

- **Decision**: `NETWORK_CONTRACT_VERSION` stays 1, as the 001 versioning rule allows for added
  fields. The JSON is compatible for every consumer. Rust code that builds a `StopTime` with a struct
  literal must add the two fields; on `main` that is only `core-api` and the contract tests, both
  changed here. The open branches that contain `services/bus-simulator/tests/engine.rs` (#56 and #59)
  build one in a test, and their owner is told the fix (`arrival_local: None, arrival_at: None`).
- **Rationale**: wire compatibility is what the contract promises consumers. A struct literal is a
  source-level dependency on every field, and no Rust attribute adds a field without breaking it.
- **Alternatives**: `#[non_exhaustive]` (also breaks literals in other crates, and stops them building
  test values at all); a constructor function (new API kept forever for one test).

## R3. Snapshot format version 2 (NET-030, NET-040)

- **Decision**: each trip gains `arrivals`, a list parallel to `times`, one value per variant stop:
  elapsed seconds since local midnight of the service date, or `null` when unknown. `times` keeps its
  meaning (departures) and its role in recognising a trip across snapshots. `schema_version` becomes 2,
  and the validator accepts only 2. Details in [contracts/snapshot-format.md](contracts/snapshot-format.md).
- **Rationale**: the tool recognises a planned trip by variant, day type and `times`
  (`scripts/network/identifiers.py`). Leaving `times` untouched keeps every identifier, and keeps
  arrivals out of identity as NET-040 requires. A parallel list keeps the committed file's diff to the
  new lists.
- **Alternatives**: a list of `[arrival, departure]` pairs (rewrites every trip line and changes the
  identity key); a dwell list (a derived value, not what the source publishes).

## R4. NeTEx import rules (NET-030)

- **Decision**: for each `TimetabledPassingTime`, arrival = `ArrivalTime` + 86400 × `ArrivalDayOffset`,
  departure = `DepartureTime` + 86400 × `DepartureDayOffset`, an omitted offset counting as 0.

  | Passing time has | Departure (`times`) | Arrival (`arrivals`) | Recorded |
  | --- | --- | --- | --- |
  | both | `DepartureTime` | `ArrivalTime` | no |
  | only `DepartureTime` | `DepartureTime` | `null` | no (the source states nothing) |
  | only `ArrivalTime` | the arrival | `ArrivalTime` | gap `trip:{ref}:departure:{position}` |
  | neither | the build stops: the input cannot be read | | message names the trip and stop |

- **Rationale**: the spec's rules, with the clarification of 2026-11-27 (ASM-36). Stopping on a passing
  time with neither time fits 001's rule that the build stops only on unreadable input; today the
  importer fails with a Python error on a passing time without `DepartureTime`.
- **Current data**: re-counted on 2026-11-27 from the local copy of the export (SHA-1
  `2fbe5b570c139580821dd0046ec9d65b8fccd577`) with a read-only standard-library script: 979 trips,
  15,676 passing times, all with both times, all 15,676 with equal instants, 0 with one time or none,
  447 of each day offset. This matches the 2026-11-13 audit. Both counts were made by AI sessions; the
  owner's review of the rebuilt snapshot (R12) is the human check.

## R5. PDF precedence and arrivals (NET-031)

- **Decision**: the 001 R3 comparison runs on departures only, unchanged. Where `apply_pair` or
  `apply_urban` replaces a departure with a PDF time, the arrival at that position becomes `null` and a
  gap `trip:{ref}:arrival:{position}` is recorded. A trip added from the PDFs only (`pdf_only_trip`)
  has every arrival `null`, with one gap for the trip, `trip:{ref}:arrivals`.
- **Rationale**: the PDFs print one unlabelled time per stop (ASM-30), so they say nothing about
  arrivals, and a NeTEx arrival next to a PDF departure that replaced the NeTEx one could contradict
  it. The current data has no replaced time and no PDF-only trip, so no gap is added today.
- **Alternatives**: keep the NeTEx arrival when it does not come after the new departure (keeps a value
  the prevailing source contradicts); set the arrival to the PDF time (invents an arrival).

## R6. Validation (NET-032, extends NET-004)

- **Decision**: the Rust validator, still the only NET-004 implementation (001 snapshot format), adds
  four checks to each trip: `arrivals` has one value per variant stop; every known arrival is within 0
  to 129600 seconds; the sequence arrival₁, departure₁, arrival₂, departure₂, … with unknown arrivals
  skipped never decreases; and `schema_version` is 2. Each problem names the trip and, for ordering and
  range, the stop by id and position, and says what failed, why and how to fix it.
- **Rationale**: elapsed seconds already count across midnight, so one pass over the merged sequence
  covers both "arrival not after departure" and "not before the previous departure". Instants are not
  compared, because of the clock-change edge case in the spec.
- **Note**: the existing check "times decrease" names only the trip. The new ordering message replaces
  it for departures too, so both name the stop.

## R7. Storage and migration number (NET-041)

- **Decision**: migration `0008_stop_time_arrivals.sql` adds a nullable `arrival_elapsed_seconds`
  column to `stop_times`, with a check that it is between 0 and 129600 and a check that it is null or
  not after `elapsed_seconds`. `elapsed_seconds` keeps its name and stays the departure. No row is
  changed by the migration. Details in [data-model.md](data-model.md).
- **Migration number**: `main` has `0001` to `0006`. `0007` is already taken by two unmerged branches:
  004 (`0007_live_tracking.sql`, #66) and 007 (`0007_ticket_validation.sql`, #77). The team rule
  (`specs/007-qr-validation/plan.md`, decision 9, on the 007 branches and not yet on `main`) is that whichever merges later renumbers. No open PR
  adds `0008`, so this plan takes `0008`, the next free number. Whichever of 004 and 007 merges second
  will also need a new number, so if it merges before 001b and takes `0008`, 001b renumbers to the next
  free number before it merges, under the same rule. A migration is never renumbered after it merges,
  because a database that ran it would refuse the renamed file. For the same reason, this branch's
  `0008` never runs on the usual local database: `sqlx` refuses to start when the database records a
  migration the code no longer has (`VersionMissing`), so a renumbering would leave that database
  stuck, as in issue #64. Upgrade checks use a disposable database that ran only `main` (tasks T027).
- **Order safety**: `sqlx-core` 0.8.6 (`Cargo.lock`) applies every migration not yet recorded,
  whatever its number, so `0008` merging before `0007` is applied correctly on databases that later
  receive `0007`.
- **Rationale for the column**: 004 reads `stop_times.elapsed_seconds` directly
  (`services/core-api/src/live/store.rs` on #66) and its tests insert stop times with named columns.
  A new nullable column leaves both working; renaming `elapsed_seconds` would break them.
- **Alternatives**: a separate arrivals table (a join on every trip read for one optional value);
  renaming `elapsed_seconds` to `departure_elapsed_seconds` (breaks 004).

## R8. Loading and upgrade (NET-040, NET-041)

- **Decision**: `write_timetables` writes `arrival_elapsed_seconds` in the same `UNNEST` insert as the
  departure, inside the existing single transaction. The new snapshot file has a different SHA-256, so
  the first start after the upgrade loads it and fills arrivals; until then every arrival is `null`.
  The migration does not force a reload.
- **Rationale**: atomicity, retries, the advisory lock, the time limit and "readers see one snapshot"
  (001 R8, R9, R19) apply to arrivals with no new mechanism. The migration and the new snapshot ship in
  the same build, so the hash always changes with them.
- **Alternatives**: clearing `network_snapshot.content_sha256` in the migration to force a reload (only
  needed if a build could carry the migration without the new file, which this delivery cannot).

## R9. Answers and time conversion (NET-033, NET-035)

- **Decision**: the trip query reads `st.arrival_elapsed_seconds` too, and converts it with the
  existing `time::expected(service_date, elapsed)`, which 004 also calls; its name and signature stay.
  Sorting stays on the departure: first stop for line queries, the stop itself for stop queries.
- **Rationale**: one conversion rule for both times (NET-033), and no change to ordering (NET-035).

## R10. Derived timetable (NET-038, NET-039)

- **Decision**: in `scripts/network/derive.py`, an inserted trip shifts the earlier trip's `arrivals`
  by the same offset as its `times`, keeping `null` as `null`. The trip spans used by
  `has_empty_window` run from `times[0]` to `arrivals[-1]`, or `times[-1]` when that arrival is `null`.
  Kept official trips copy both lists. Derived identifiers (`.d0`, `.dN`, 001 R7) are unchanged, because
  they depend on departure order only.
- **Rationale**: "the running times of the earlier trip" (001 R12) now includes its dwell at each stop.
  With the current data every arrival equals its departure, so spans, rounds and the 2842 derived
  trips are unchanged.

## R11. Duration rule (NET-037)

- **Decision**: no field. The contract states the rule: from stop A to a later stop B of one dated
  trip, `(arrival_at of B, or expected_at of B when null) − expected_at of A`, and a whole trip from
  its first to its last stop. Example: origin `expected_at` 07:20:00Z, destination `arrival_at`
  08:24:00Z and `expected_at` 08:25:00Z → 64 minutes.
- **Rationale**: a duration exists for every pair of stops of a trip, and one trip's stop times hold
  all it needs (ASM-32). UTC instants avoid the clock-change hour.
- **Alternatives**: a `duration_seconds` per trip (only covers the terminal pair, and duplicates data).

## R12. Source record and rebuild (NET-042, SC-010)

- **Decision**: the NeTEx source's `method` text, written by the tool on every build, states that
  arrivals come from `ArrivalTime` with `ArrivalDayOffset` and that the PDFs are compared with
  departures only. It holds no counts: the equality of arrivals and departures in the current data is
  proven by the test of the embedded snapshot (SC-010). The derived source's `method` adds that inserted trips keep the copied trip's dwell. `SOURCES.md` is regenerated.
- **Rebuild**: the snapshot is rebuilt with the existing command (README) from the local copies of the
  NeTEx export (SHA-1 checked by the tool) and the ten OSM relation files at their recorded versions.
  A comparison script, kept outside the repository, checks that the new file differs from the committed
  one only in `schema_version`, the `arrivals` lists and the two `method` texts: same lines, stops,
  variants, shapes, trip ids and `times`. The owner reviews that comparison and the rebuilt
  `SOURCES.md` (constitution V).
- **Rationale**: arrivals must come from the source and not from copying `times` (NET-029), so the file
  is rebuilt rather than edited.

## R13. Where the current contract lives

- **Decision**: the documents in `specs/001b-arrival-departure/contracts/` state the change. On
  implementation, `specs/001-network-and-schedules/contracts/http-api.md`, `snapshot-format.md` and
  `data-model.md` are updated to match, each change marked "(001b)", so the 001 documents stay the one
  current contract that consumers read. The 001 spec itself is not edited; 001b's spec extends it.
- **Rationale**: consumers already link to the 001 contract.

## R14. Who reviews (constitution III)

- **Decision**: one approving review is enough to merge, contract and migration changes included
  (team plan H4, merged in #88). It is preferably André's, because he asked for the change.

| Owner | Role | Part | Why |
| --- | --- | --- | --- |
| André | the approving review, preferably | `StopTime` fields, null rule, duration rule | requested the change; owns 009, whose types already read the optional fields |
| Miguel | told of his part | migration `0008`, `crates/contracts` change | co-owns `core-api` |
| Luís | told of his part | the struct literal fix in the simulator test (R2); the simulator keeps `expected_at` | owns 003, 010 |

001b changes no identifier, answer state, error or access rule, so the access matrix and the
identifier contract need no new approval.
