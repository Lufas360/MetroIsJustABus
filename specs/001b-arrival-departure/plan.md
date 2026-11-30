# Implementation Plan: Separate Arrival and Departure Times

**Branch**: `001b-arrival-departure` | **Date**: 2026-11-27 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/001b-arrival-departure/spec.md`

**Status**: Draft. Not reviewed. The owners in [research.md](research.md) R14 review it before
implementation merges.

## Summary

Keep the NeTEx arrival next to the departure from the import to the HTTP answer. The offline tool
reads `ArrivalTime` with its own day offset and writes a parallel `arrivals` list in a version 2
snapshot, rebuilt from the same archived inputs. `core-api` stores it in a new nullable column, migration
`0008`, validates the arrival-departure order, and answers `arrival_local` and `arrival_at` next to the
unchanged `expected_*`, `null` when unknown. The change is additive, and the contract stays version 1.
Decisions are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024; Python 3 standard library for
the offline tool

**Primary Dependencies**: existing only (`axum`, `sqlx` 0.8.6, `serde`, `chrono`, `chrono-tz`); no new
crate

**Storage**: PostgreSQL, `core` database; migration `0008_stop_time_arrivals.sql` adds one nullable
column to `stop_times` ([data-model.md](data-model.md)). Number chosen in research R7: `0007` is held
by #66 and #77, and the next free number is `0008`

**Testing**: `unittest` for the tool; `cargo test` for the validator and time conversion;
`#[sqlx::test]` for load, upgrade and answers, in the existing `network_*` test binaries; contract
tests in `crates/contracts`; `scripts/network_e2e.py`

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend plus web SPA (existing workspace); this feature changes only
`core-api`, `crates/contracts` and the offline tool

**Performance Goals**: unchanged from 001 (NET-027, not measured until 015). One more integer per stop
time read with its row

**Constraints**: additive only (NET-036); `elapsed_seconds` keeps its name, because 004 reads it;
arrivals never copied from departures (NET-029); load stays all-or-nothing (NET-025)

**Scale/Scope**: 979 official and 2842 derived trips; 59,988 stop times in the committed
snapshot gain one value each

## Constitution Check (constitution 1.2.0)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Changes stay inside `core-api`, its contract crate and the offline tool. No other component's schema or process is needed | Pass |
| II. Traceability, honest status | Every requirement cites FR-01 or FR-01.5 and issue #64. The current-data counts were made by two AI sessions; the owner reviews the rebuilt snapshot (research R4, R12). Nothing is claimed for future exports | Pass |
| III. Contract-first | The change is written in [contracts/](contracts/) before code, is additive under the 001 versioning rule, and adds contract tests. Consumer effects are listed per consumer, including the one Rust struct literal on #56 and #59; implementation proceeds on the branch before the T001 approvals are in | **Pass with one deliberate deviation**, in Complexity Tracking |
| IV. Failure-aware correctness | Arrivals use the existing transactional load, lock, retry and time limit. Repeated, concurrent and interrupted loads, reads during a load, upgrade of an existing database, and database outage are in [quickstart.md](quickstart.md) 7 to 9 | Pass |
| V. Verified AI development | One `ai-log.csv` row per PR with real checks; the owner reviews the rebuild comparison and `SOURCES.md` | Pass |

*Re-check after design (2026-11-27)*: one deliberate deviation, in Complexity Tracking. The contract
stays version 1, so no consumer must change before merge; the simulator test fix is source-level only
and is coordinated with its owner (research R2).

## Project Structure

### Documentation (this feature)

```text
specs/001b-arrival-departure/
├── spec.md
├── plan.md                    # this file
├── research.md                # decisions R1..R14
├── data-model.md              # stop_times column, validation, gaps
├── quickstart.md              # validation scenarios
├── checklists/requirements.md
└── contracts/
    ├── http-api.md            # StopTime fields, consumer rules, compatibility
    └── snapshot-format.md     # version 2, arrivals list (internal)
```

`tasks.md` is produced by `/speckit-tasks`.

### Source code (repository root)

```text
scripts/network/netex.py                             # CHANGE: ArrivalTime, offsets, missing-time rules (R4)
scripts/network/precedence.py                        # CHANGE: clear arrivals on PDF replacement, gaps (R5)
scripts/network/derive.py                            # CHANGE: shift arrivals, spans to arrival (R10)
scripts/network/build_snapshot.py, emit.py           # CHANGE: arrivals list, schema_version 2, method text (R3, R12)
tests/fixtures/network/builders.py                   # CHANGE: ArrivalTime in passing times
tests/test_network_timetables.py, test_network_derived.py, test_network_snapshot.py  # CHANGE: R4, R5, R10
services/core-api/data/network/snapshot.json         # REBUILT (R12)
services/core-api/data/network/SOURCES.md            # REBUILT
services/core-api/migrations/0008_stop_time_arrivals.sql  # NEW (R7)
services/core-api/src/network/snapshot.rs            # CHANGE: arrivals field
services/core-api/src/network/validate.rs            # CHANGE: version 2, arrival checks (R6)
services/core-api/src/network/load.rs                # CHANGE: write arrival_elapsed_seconds (R8)
services/core-api/src/network/query.rs               # CHANGE: read and convert arrivals (R9)
services/core-api/tests/network_{validate,trips,load,embedded}.rs, common/network.rs  # CHANGE
crates/contracts/src/network.rs                      # CHANGE: StopTime arrival fields (R1)
crates/contracts/tests/network_contract.rs           # CHANGE: new tests, struct literal
scripts/network_e2e.py                               # CHANGE: arrival fields present
specs/001-network-and-schedules/contracts/http-api.md, snapshot-format.md, data-model.md  # CHANGE, marked (001b) (R13)
docs/evidence/ai-log.csv                             # ROW per PR
```

**Not changed by 001b**: the web app (009 already declares the optional fields and uses
"arrival if present, else expected"); the simulator (003 keeps `expected_at`; its test literal is
fixed by its owner on #56 and #59); which time 004 compares stop events with (ASM-33); the README
build command; the access matrix and identifier contract.

**Structure Decision**: extend the existing 001 code in place. No new module, crate, service or test
binary.

## Delivery order

1. **Contract**: `crates/contracts` fields and tests, and this feature's contract documents. Review by
   André and Miguel can start here.
2. **Tool**: import rules, precedence, derived timetable and their tests, then the rebuild and its
   comparison (R12), reviewed by the owner.
3. **core-api**: migration `0008`, snapshot types, validator, load and query with their tests, and the
   upgrade check on an existing database.
4. **Documents**: 001 contract documents updated (R13), `network_e2e.py`, evidence row.

One branch, `001b-arrival-departure`, on `main`, independent of the 004 stack. Before merge, check the
migration number again (R7).

## Complexity Tracking

| Violation | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| Constitution III requires contracts "agreed before implementation". Here implementation proceeds on the branch while the T001 approval (one review, H4, preferably André's, research R14) is awaited. The field names and the null rule were agreed with André on issue #64, but the migration, the contract crate change and the simulator test fix were not | A deliberate decision by the owner, as in feature 001: the gate is on merging, so work continues on the branch while the approval is awaited, and nothing merges until it is in. Each PR description justifies the deviation (constitution Governance) | Holding all implementation until every approval is in would stop work on the branch, while the frontend is already waiting on issue #64 |
