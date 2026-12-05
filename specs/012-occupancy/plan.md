# Implementation Plan: Occupancy

**Branch**: `012-occupancy` | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/012-occupancy/spec.md`

**Status**: Draft, not approved. The Plan gate follows team plan H4 (owner decision, plan review
2026-12-05): one approving review. Miguel, Luís and André are asked to check their parts, as in
005's T001 (see "Approvals needed"), but their own approvals are not required.

## Summary

`core-api` gets a third telemetry consumer, `core-api-occupancy`, for `passenger_count` messages.
Each count is recorded once:

- its identity goes in 004's `telemetry_inbox`, the count itself in a new append-only table, both
  in the same transaction;
- it is matched to the dated trip and stop with 004's rules;
- the count's trip and bus are recomputed from all their counts in recorded order, so neither the
  result nor the anomaly flags depend on delivery order.

Capacity is a per-bus history. A trip uses the capacity in effect at its bus's first count (owner
decision, 2026-12-05). Passengers get a coarse level as an additive field of 004's `LiveTrip`, so it
appears in the live stream without a new event, and through the existing
`/trips/{id}/occupancy` route. Staff get the exact view, per-trip history and anomaly flags.
Administrators change capacity, with an audit entry in the same transaction. The FR-31 report is
designed now and stays `501` until 007's validations are on `develop`. Decisions are in
[research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93.0 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: no new crate is expected. 012 uses the existing `axum` 0.8, `sqlx`,
`tokio`, `async-nats`, `serde`, `serde_json`, `sha2`, `chrono`, `uuid`, `contracts` and `platform`.
It reuses 004's `live::matching`, `live::consumer` decoding and `live::hub`, and 002/013's
`SecurityEventSink`.

**Storage**: PostgreSQL `core` database, new migration `0012_occupancy.sql`
([data-model.md](data-model.md)). The migration is additive and blue-green safe (ADR 0004).

**Testing**: `cargo test` for the pure rules (`series`, `level`, capacity lookup, attribution);
`#[sqlx::test]` in one test binary, `services/core-api/tests/occupancy/`; hub tests with
`tokio::time::pause`; `tests/access_matrix.rs` and `tests/history_visibility.rs`;
`tests/test_services.py`; `scripts/occupancy_e2e.py` against Compose for the durable wiring, since
CI's Rust job has no NATS (004 research R10)

**Target Platform**: Linux containers via Compose (NFR-07); staging and production VMs (ADR 0004,
0005)

**Project Type**: multi-service backend plus web SPA (existing workspace)

**Performance Goals**: a level change reaches live subscribers within 10 s of the count being
recorded (SC-007), recorded as evidence. NFR-12 load figures belong to 015

**Constraints**:

- at-least-once delivery with identity deduplication, and no reliance on delivery order (NFR-03);
- occupancy failures never affect positions, delays, browsing or validation (NFR-10, OCC-017);
- no exact count in any public answer (OCC-009);
- UTC storage (NFR-11);
- history is append-only (FR-45);
- validation and occupancy never write each other's data (FR-30).

**Scale/Scope**: 35 buses, one count per stop (a few per minute per bus), a few dozen counts per bus
per trip; up to 1000 SSE clients per instance (004)

## Constitution Check (constitution 1.2.0)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Everything is in `core-api`. Telemetry reaches it only through the stream, the web only through HTTP. A failing occupancy consumer stops no other core function (R2) | Pass |
| II. Traceability, honest status | Every rule cites OCC or FR ids. FR-30's end-to-end check and FR-31 are reported as pending until 007 merges. The no-loss claim depends on #57. Compose checks are reported as unverified if not run | Pass |
| III. Contract-first | [contracts/](contracts/) are written before code. `LiveTrip` changes additively. The new audit kind goes in `crates/contracts`. v1 telemetry is unchanged. Agreement is one approving review (H4) | **Pass with one deviation**, in Complexity Tracking; a team plan gate deviation is listed there too |
| IV. Failure-aware correctness | Each case has a quickstart scenario: duplicates, concurrent copies, cross-kind conflicts, out-of-order and late first counts, restart backlog, concurrent capacity change, two instances on one durable, a locked table, and "validation never touches occupancy" | Pass |
| V. Verified AI development | An `ai-log.csv` row per PR, with the checks actually run; review by an owner outside the feature (team plan 5) | Pass |

*Re-check after design (2026-12-05)*: unchanged; one constitution III deviation and one team plan
gate deviation, in Complexity Tracking. Design
added two clarifications to the spec: the stream carries the level without its time (OCC-009), and
the trip-history route joins OCC-019.

## Project Structure

### Documentation (this feature)

```text
specs/012-occupancy/
├── spec.md
├── plan.md                      # this file
├── research.md                  # decisions R1..R15
├── data-model.md                # tables, locks, notification
├── quickstart.md                # validation scenarios
├── checklists/requirements.md
└── contracts/
    ├── http-api.md              # passenger, live (LiveTrip), staff, capacity, report routes
    └── occupancy-consumer.md    # how core meets 003's consumer rules; the late-count rule
```

### Source Code (repository root)

```text
crates/contracts/src/api.rs            # OccupancyLevel, TripOccupancy, StaffTripOccupancy,
                                       # StaffTripHistory, BusCapacity, OccupancyReport;
                                       # LiveTrip.occupancy_level (additive, default null)
crates/contracts/src/auth.rs           # SecurityEventKind::BusCapacityChanged + constructor
crates/contracts/src/audit.rs          # AuditSubject doc comment: subject kinds
services/core-api/
├── migrations/0012_occupancy.sql
├── src/occupancy/
│   ├── mod.rs                         # durable config, consume_counts
│   ├── rules.rs                       # pure: series, level, capacity at t, attribution windows
│   ├── consumer.rs                    # count handler: bytes + tx -> outcome
│   ├── store.rs                       # SQL: passenger_counts, trip_occupancy, capacity history
│   ├── capacity.rs                    # GET/PUT capacity, recompute, audit
│   ├── handlers.rs                    # passenger, staff, history and report routes
│   └── report.rs                      # FR-31 read (behind 501 until 007)
├── src/live/consumer.rs               # decoding helpers made pub(crate) for reuse, no behaviour change
├── src/live/store.rs                  # LIVE_TRIP_COLUMNS joins trip_occupancy for occupancy_level
├── src/audit.rs                       # subject kind for the new event kind (device)
├── src/access.rs                      # scaffolds replaced; new rows
├── src/main.rs                        # spawn the occupancy consumer
├── src/lib.rs                         # declare the occupancy module
├── tests/common/live.rs               # count and capacity builders for tests
├── tests/audit_write.rs               # the new audit kind stored and read back
└── tests/occupancy/                   # one test binary: main.rs, one module per scenario group
tests/test_services.py                 # occupancy routes answer; none 501 except the report while 007 is absent
scripts/occupancy_e2e.py               # Compose: gateway -> core -> SSE, restart backlog, FR-30 if 007
specs/002-auth-roles-devices/contracts/access-matrix.md   # four new rows; Miguel asked to check (H4 gate)
specs/004-live-tracking-delays/contracts/http-api.md      # LiveTrip.occupancy_level noted
specs/004-live-tracking-delays/data-model.md              # telemetry_inbox kind passenger_count
specs/004-live-tracking-delays/contracts/telemetry-consumer.md  # the occupancy durable
specs/013-audit-and-history/contracts/audit-events.md     # bus_capacity_changed row
README.md                                                 # Occupancy section
docs/team-plan.md                                         # 012 ticks (T044)
```

**Structure Decision**: one new `occupancy` module in `core-api`, beside `live`. No new service
(research R1).

## Dependencies on other work

| Work | What 012 relies on | Consequence |
| --- | --- | --- |
| 003, #55 (the simulator persists its sequence) | A bus never reuses a `(vehicle_id, sequence)`. 012 deduplicates counts by that identity (OCC-005), so a bus that restarts its sequence would have its new counts taken as duplicates or conflicting copies, and they would never enter occupancy | Do not demonstrate occupancy on a stack without #55 (Luís's review of #112, 2026-12-05). 012's own tests post counts with fresh identities and do not depend on it |
| 003, #57 (stream retention) | Retained counts are redelivered after a core outage | See Complexity Tracking: until #57 merges, the no-loss claim holds only inside the current retention window |

## Delivery order

1. Contracts: types in `crates/contracts` with serialisation tests, the audit kind, and the
   access-matrix rows proposed.
2. Migration and pure rules (`series`, `level`, capacity at t), with unit tests including the 120
   orders (US1, US3).
3. The count handler with the inbox, matching, recompute and notification, and its database tests
   (US1). The durable is created last in this step: it takes the retained counts from the start.
4. The staff routes, active view and history (US2), and the passenger route (US3).
5. `LiveTrip.occupancy_level` and the hub tests (US4).
6. Capacity routes, recompute on change, and audit (US5).
7. FR-30 tests (US6): the "no input" check now; the 007 tests when 007 merges.
8. FR-31 report (US7, stretch): the rules and tests can go in early, but the route is served only
   after 007 merges.
9. Process tests, `occupancy_e2e.py` and Compose checks; evidence row.

Steps 2 and 3 come before everything else. Steps 4, 5 and 6 depend only on 3.

## Approvals needed

The gate is one approving review (team plan H4, #88), recorded in the PR description with who
approved and when. The owners below are asked to check their parts; their own approvals are not
required (owner decision 2026-12-05, as 005's T001). Nothing merges before the approving review.

| Owner asked to check | What | Why |
| --- | --- | --- |
| Miguel | four new access-matrix rows ([http-api.md](contracts/http-api.md) "Access"); `BusCapacityChanged` in `crates/contracts/src/auth.rs`; reading 007's `validations` for FR-31 | FR-43 matrix and the audit contract are his (002, 013); 007 is his |
| Luís | [occupancy-consumer.md](contracts/occupancy-consumer.md) (the late-count rule 003 asks for); the staff routes | producer of 003; 010's dashboard and capacity page consume them |
| André | `LiveTrip.occupancy_level` and `GET /api/v1/trips/{id}/occupancy` | 009d displays the level |

## Complexity Tracking

| Deviation | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| 012 is planned and built before the team plan's gate "Start after: 003 Built". 003's contracts and retention are open PRs (#52, #57) | The design depends only on contract text: the v1 `PassengerCount` already in `crates/contracts`, and 003's consumer rules, which 012 answers in its own contract. The tests post their own counts, so they need no 003 code. **Owner decision (2026-12-05): build now, before 003 is Built.** The gateway on `develop` already accepts and publishes `passenger_count` (`services/telemetry-gateway/src/main.rs`), so the tests and `scripts/occupancy_e2e.py` post counts through it. The simulator's door counts and #57's retention come with 003 | Waiting would change nothing in the design or the code. If #52 or #57 change before merge, this plan follows the merged version and records the difference (spec, Inputs). Until #57 merges, the no-loss claim across a core restart holds only inside the stream's current retention window, and `occupancy_e2e.py` says so (quickstart 12) |
| Constitution III requires contracts "agreed before implementation". Until the one approving review (H4) is in, the four access-matrix rows, `BusCapacityChanged`, `LiveTrip.occupancy_level` and the passenger and staff routes would be implemented before agreement | Owner decision at plan review (2026-12-05), as in 005 (T001). The gate is on merging: work continues on the branch while the review is awaited, and nothing merges before it. Miguel, Luís and André are asked to check their parts. Each PR description states the deviation and which checks are still open (constitution Governance). Delete this row once the approving review is in | Holding all implementation until the review is in would stop the branch while the reviewers work on their own features |
