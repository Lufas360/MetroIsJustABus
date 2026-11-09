# Implementation Plan: Network and Schedules

**Branch**: `001-network-and-schedules` | **Date**: 2026-11-09 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/001-network-and-schedules/spec.md`

**Status**: Draft. Not approved. The `review-spec` approval has not happened and will be done together
with this plan's review. The team approved the NeTEx source (ASM-25), and D-15 and FR-01.5 in
`docs/requirements.md` were changed in this branch. The Plan box in `docs/team-plan.md` is ticked only
after every affected owner below approves.

## Summary

The real five-line network, with 18 route variants, 36 stops and official timetables, delivered as one
validated snapshot. An offline tool merges the NeTEx (stop order, trips, times), OpenStreetMap
(coordinates, shapes) and the official PDFs (verification, and the values that prevail), and writes a
committed file with its source record. `core-api` embeds that file, validates it against NET-004 and
loads it in one transaction, then serves public read-only routes for lines, stops, trips and sources.
Decisions and alternatives are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024; Python 3 standard library for
the offline tool

**Primary Dependencies**: existing `axum`, `sqlx`, `tokio`, `serde`, `serde_json`, `chrono`, `sha2`,
`tracing`. One new crate: `chrono-tz` in `core-api` (R10), version pinned when added

**Storage**: PostgreSQL, `core` database, new migration `0004_network_schedules.sql`
([data-model.md](data-model.md)); no new store

**Testing**: `cargo test` for pure logic; `#[sqlx::test]` for load, concurrency and answers; `unittest`
for the tool; contract tests in `crates/contracts`; `tests/test_services.py` for process-level checks

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend plus web SPA (existing workspace)

**Performance Goals**: 95% of reads within 500 ms at the NFR-12 load (NET-027). Not measured until
feature 015

**Constraints**: the service starts without the database (NFR-10); a load is all-or-nothing and
repeatable (NET-025); readers never see two snapshots; times held as Europe/Lisbon local times of a
service date, instants in UTC (NFR-11); no invented network data (constitution II)

**Scale/Scope**: 5 lines, 18 variants, 36 stops, 979 official trips and about 2800 derived (prototype,
R12); about 61000 stop times in total

## Constitution Check (constitution 1.2.0)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Everything is inside `core-api`. Other components use the HTTP contract only; no shared schema, and the service starts without the database | Pass |
| II. Traceability, honest status | Every requirement cites its FR. Provenance and gaps are data (NET-007, NET-008). Prototype numbers are labelled as such | Pass |
| III. Contract-first | Written in `contracts/` before code; published in `crates/contracts` with tests; producer tests check real responses against those types; consumer tests belong to the consumers (see below); routes stay `501` until implemented | **Pass with one deliberate deviation**, in Complexity Tracking |
| IV. Failure-aware correctness | Concurrent and repeated loads, failure halfway, retry, reads during a load, read and load timeouts, database outage and recovery, and component outages are specified with tests (R19, quickstart 8, 12) | Pass |
| V. Verified AI development | `ai-log.csv` row with real checks per PR. A person, not the AI, who may be the feature owner, reviews the data (SC-003) | Pass |

*Re-check after design (2026-11-09)*: one deliberate deviation, in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/001-network-and-schedules/
├── spec.md
├── plan.md                    # this file
├── research.md                # decisions R1..R19
├── data-model.md              # tables, states, validation
├── quickstart.md              # validation scenarios
├── checklists/requirements.md
└── contracts/
    ├── http-api.md            # routes, bodies, answer states, access changes
    ├── identifiers.md         # guarantees for consumers
    └── snapshot-format.md     # tool to loader (internal)
```

`tasks.md` is produced by `/speckit-tasks`.

### Source code (repository root)

```text
crates/contracts/src/network.rs                         # NEW: DTOs, NETWORK_CONTRACT_VERSION = 1
crates/contracts/tests/network_contract.rs              # NEW
scripts/network/                                        # NEW: offline tool (R2, R3, R7, R12)
data/network/build-config.json                          # NEW: mapping, aliases, source metadata
data/network/pdf-reference/                             # NEW: PDF values only (R4)
services/core-api/data/network/snapshot.json            # NEW: generated, embedded at build
services/core-api/data/network/SOURCES.md               # NEW: generated source record
services/core-api/migrations/0004_network_schedules.sql # NEW
services/core-api/src/network/                          # NEW: snapshot types, validate, load,
                                                        #   calendar (day types), time (local to UTC),
                                                        #   query, handlers, answers
services/core-api/src/access.rs                         # CHANGE: real handlers, three new public routes
services/core-api/src/routes.rs                         # CHANGE: network handlers move to network/
services/core-api/src/main.rs, lib.rs                   # CHANGE: load after migrations, readiness, config
services/core-api/tests/network_*.rs                    # NEW: database-backed tests
services/core-api/tests/common/network.rs               # NEW: test snapshot and contract check
tests/test_services.py                                  # CHANGE: the 501 scaffold test uses /api/v1/stops
tests/test_network_snapshot.py, tests/fixtures/network/ # NEW: tool tests
tests/test_network_timetables.py                        # NEW: precedence and identifier tests
tests/test_network_derived.py                           # NEW: derived timetable tests
scripts/network_e2e.py                                  # NEW: end-to-end and recovery checks
.github/workflows/ci.yml                                # CHANGE: runs network_e2e.py
crates/contracts/src/lib.rs                             # CHANGE: declares the network module
crates/platform/src/lib.rs                              # CHANGE: /readyz keeps several named checks
Cargo.toml, Cargo.lock, services/core-api/Cargo.toml    # CHANGE: chrono-tz
specs/002-auth-roles-devices/contracts/access-matrix.md # CHANGE: three new public routes
compose.yaml, README.md                                 # CHANGE: ACTIVE_TIMETABLE
docs/evidence/ai-log.csv                                # ROW per PR
```

**Not changed by 001** (done by the owners of those features, against this contract): the simulator
replaces `Route::placeholder` (003, Luís); web types and pages (009, André); the admin console (010,
Luís); subscriptions to trips (008, Ivo).

**Consumer contract tests** (constitution III) belong to features 003, 004, 008, 009, 010 and 012, each
against [contracts/](contracts/). 001 owns the producer side.

**Structure Decision**: add a `network` module to the existing `core-api`, types to the existing
`contracts`, and a tool to the existing `scripts/`. No new crate or service.

## Delivery order

1. **Contract first**: `crates/contracts/src/network.rs`, its tests and the access matrix. Consumers
   may start from the approved Plan.
2. **Geometry (unblocker U1)**: tool for OSM and NeTEx stop order, migration, validation, load, and the
   lines and stops routes. Can merge with no timetables (NET-023).
3. **Official timetables**: NeTEx and PDF verification, day types, time conversion, and the trips
   routes.
4. **Derived timetable** and `ACTIVE_TIMETABLE`.
5. Failure tests, source record review (SC-003) and documentation.

Each PR has its own evidence row.

U1 was due on 2026-11-06 in `docs/team-plan.md`. Step 2 is its earliest delivery.

## Approvals needed (Plan gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Miguel | migration, `access.rs` changes, three new public routes, contracts crate | co-owns `core-api`, owns the access matrix |
| Luís | variants, positions and shapes for the simulator; planned trips; `ACTIVE_TIMETABLE` on the deployment (R13); admin needs; the CI change | 003, 010, 014 |
| André | response bodies, answer states, service date consequence for "next departures", line colours (R15) | 009 |
| Ivo | trip identifiers and the retired-trip answer | 008 subscriptions (FR-32) |

## Complexity Tracking

| Violation | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| Constitution III requires contracts "agreed before implementation". Here implementation may proceed on the branch before the contract owners approve (T002) | A deliberate decision by the owner: as in feature 002, the gate is on merging, so work continues on the branch while approvals are collected, and nothing merges until they are in | Holding all implementation until every approval is in would stop work on the branch, including unblocker U1, which was due on 2026-11-06 |

Constitution Governance requires this deviation to be justified in the description of each PR of this
feature.
