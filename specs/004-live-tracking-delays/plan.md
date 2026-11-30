# Implementation Plan: Live Tracking and Delays

**Branch**: `004-live-tracking-delays` | **Date**: 2026-11-13 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/004-live-tracking-delays/spec.md`

**Status**: Draft. Not approved. The Spec box is not ticked (no `review-spec` approval yet). The Plan
box in `docs/team-plan.md` is ticked only after every affected owner below approves.

## Summary

`core-api` consumes the 003 telemetry stream with two durable consumers: positions update a persisted
per-vehicle watermark; stop and status events go through a persisted inbox and, in the same
transaction, become stop events matched to 001's schedule with the scheduled time stored (FR-44),
signed delays, trip lifecycle and an append-only delay feed for 005. A hub in each instance, fed by
PostgreSQL `NOTIFY` on commit, pushes snapshots and changes to passengers over Server-Sent Events and
emits "position unknown" after 30 seconds without new telemetry. `GET /api/v1/vehicles` stays backward
compatible. 004 creates no disruptions (spec Q1, revised). Decisions are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: existing `axum` 0.8 (including `response::sse`), `sqlx` (including
`postgres::PgListener`), `tokio` (`sync::broadcast`, `time`), `async-nats`, `serde`, `serde_json`,
`sha2`, `chrono`, `chrono-tz`, `uuid`, `futures`, `contracts`, `platform`. No new crate expected; if
`tokio-stream` turns out to be needed for the SSE body, it is added pinned and noted in the PR

**Storage**: PostgreSQL `core` database, new migration `0007_live_tracking.sql`
([data-model.md](data-model.md)); no new store

**Testing**: `cargo test` for pure rules; `#[sqlx::test]` for handlers, concurrency, restart and
schedule reload; hub tests with `tokio::time::pause`; `tests/access_matrix.rs`; `tests/test_services.py`
for process checks; `scripts/live_e2e.py` and the Compose job for JetStream wiring (CI's Rust job has
no NATS, research R10)

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend plus web SPA (existing workspace)

**Performance Goals**: position on screen no older than 10 s with 100 passengers and 35 buses at 5 s
(NFR-12, SC-001); "position unknown" within 40 s (SC-002). Load figures are measured in 015, not here

**Constraints**: `core-api` starts and serves browsing without NATS or with the live state unloaded
(NFR-10, LIV-016); at-least-once delivery with identity deduplication (NFR-03); no reliance on delivery
order; UTC storage (NFR-11); no credentials in logs or tables (constitution V)

**Scale/Scope**: 35 vehicles, about 7 positions/s, a stop event every few tens of seconds per bus,
up to 1000 SSE clients per instance

## Constitution Check (constitution 1.2.0)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | All in `core-api`; telemetry reaches it only through the stream, web only through HTTP. Core starts without NATS; live routes answer 503 until loaded, browsing unaffected | Pass |
| II. Traceability, honest status | Every rule cites LIV/FR ids. NFR-12 numbers measured in 015; Compose and e2e checks reported as unverified if not run; FR-45 no-loss not claimed before #57 merges | Pass |
| III. Contract-first | [contracts/](contracts/) written before code; Rust types in `crates/contracts` with tests; v1 telemetry unchanged; `VehicleSnapshot` changed additively; new routes `501` until their access rows are approved | **Pass with one deviation**, in Complexity Tracking |
| IV. Failure-aware correctness | Duplicates, concurrent copies, conflicting copies, out-of-order, poison messages, crash between commit and ack, restart, database and broker outage, schedule reload, slow subscribers: each has a test (quickstart 2-11) | Pass |
| V. Verified AI development | `ai-log.csv` row per PR with the checks actually run; review by an owner outside the core pair (team plan 5) | Pass |

*Re-check after design (2026-11-13)*: unchanged; one deviation, in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/004-live-tracking-delays/
├── spec.md
├── plan.md                      # this file
├── research.md                  # decisions R1..R11
├── data-model.md                # tables, states, rules
├── quickstart.md                # validation scenarios
├── checklists/requirements.md
└── contracts/
    ├── http-api.md              # /vehicles (extended), /live (SSE), /live/trips, access rows
    ├── telemetry-consumer.md    # how core meets 003's consumer responsibilities
    └── delay-feed.md            # trip_delay_log, internal contract with 005
```

### Source Code (repository root)

```text
crates/contracts/src/api.rs          # VehicleSnapshot (+status, trip_known, delay_seconds),
                                     # LiveTrip, LiveTripDetail, ObservedStopEvent, LiveSnapshot, LiveEvent
services/core-api/
├── migrations/0007_live_tracking.sql
├── src/live/
│   ├── mod.rs                       # wiring: consumers, sweeper, hub
│   ├── rules.rs                     # pure: staleness, dated trip split, delay, lifecycle decisions
│   ├── matching.rs                  # schedule lookup and stop selection (R4)
│   ├── consumer.rs                  # position and operational handlers (bytes + tx -> outcome)
│   ├── store.rs                     # SQL for vehicle_live, inbox, stop_events, live_trips, log
│   ├── lifecycle.rs                 # activation, end (a, b), silence sweeper and reactivation (R5)
│   ├── hub.rs                       # in-memory state, PgListener, broadcast, 1 s stale tick (R7)
│   └── handlers.rs                  # /vehicles, /live, /live/trips, /live/trips/{id}
├── src/telemetry.rs                 # removed; LiveVehicles replaced by live::hub
├── src/routes.rs                    # list_vehicles moves to live::handlers
├── src/access.rs                    # new route entries (served; rows approved on #65)
├── src/main.rs                      # spawn consumers, sweeper and hub
└── tests/live/                      # one test binary: main.rs, one sqlx module per scenario group
tests/test_services.py               # SSE route and browsing without NATS
scripts/live_e2e.py                  # Compose: gateway -> core -> SSE, kill/restart backlog
specs/002-auth-roles-devices/contracts/access-matrix.md   # three new rows, Miguel's review
```

**Structure Decision**: one new `live` module in `core-api`, replacing the in-memory scaffold in
`telemetry.rs`; no new service (research R1).

## Delivery order

1. Contracts: types in `crates/contracts` with serialisation tests; access-matrix rows proposed.
2. Migration and pure rules (`rules.rs`) with unit tests.
3. Position consumer with persisted watermark, status handling and `/vehicles` (tasks US1). Only the
   position durable is created here.
4. Stop handling: matching, stop events, current delay, lifecycle (a, b, c, reactivation), delay log,
   trip routes; then, last, the operational durable for stop and status (tasks US2, research R2).
5. Hub and SSE. `/vehicles` and `/live/trips` read the database directly (built with steps 3 and 4),
   so they work without the hub; the hub only feeds the stream.
6. Process tests, `live_e2e.py`, Compose checks; evidence row.

Step 3 precedes 4, because stop handling extends the position handler and `/vehicles`; both precede 5.

## Approvals needed

| Owner | What | Why |
| --- | --- | --- |
| Miguel | three new access-matrix rows (P), approved on #65 (trip routes 2026-11-14, `/api/v1/live` 2026-11-16); 003 contract review still pending | FR-43 matrix is his (002); 003 Plan gate |
| Luís | [telemetry-consumer.md](contracts/telemetry-consumer.md); [http-api.md](contracts/http-api.md) | it states how core meets his producer contract; 010's fleet map consumes the HTTP contract |
| André | additive `VehicleSnapshot` fields and the SSE events | 009 consumes them |
| Simão (005) | [delay-feed.md](contracts/delay-feed.md) | 005 consumes it |

## Complexity Tracking

| Deviation | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| 004 is planned (and may be built) before the team plan's "003 Plan" box is ticked; the 003 contract has Simão's consumer-scope approval and Miguel's review pending | The consumer depends only on the 003 contract text: v1 messages already in `crates/contracts`, unchanged, plus consumer rules that Simão, the consumer owner, approved. Miguel's pending review covers auth and simulator access, not these rules | Waiting changes nothing in 004's design. If PR #52 or #57 change before merge, this plan follows the merged version and records the difference (spec, Inputs). If building before a dependency's Plan box becomes common, record it in an ADR |
