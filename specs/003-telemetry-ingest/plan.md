# Implementation plan: telemetry ingestion and simulation

Date: 2026-11-11. Branch: `003-telemetry-plan`, stacked above
`003-telemetry-ingest`. Input: [spec.md](spec.md).

**Draft for affected-owner review.** Luís authorized preparing the next step;
this does not record Simão/Miguel approval or tick any tracker gate. Luís subsequently
authorized starting his gateway slice against the existing 002 auth contract. New
simulator/storage/retention contracts remain subject to affected-owner review.

## Approach

Keep the existing independently deployed gateway and simulator. Gateway authenticates
through `platform::auth::DeviceKeyVerifier` and the shared access layer, validates
telemetry v1 and publishes directly to JetStream. Simulator reads network data through
001 HTTP APIs and stores its own sequence, progress and pending deliveries in a
dedicated `simulator` PostgreSQL database. Neither service reads core tables.

This storage choice is a proposal for durable producer state, following ADR 0002's
service-owned databases; it is not a new stakeholder decision. Compare alternatives
in [research.md](research.md). Do not add migrations to core for simulator state.

## Starting state verified before this stack

- `crates/contracts/src/telemetry.rs`: all four message kinds, shared per-vehicle
  sequence and deterministic UUIDv5 event id already exist.
- `crates/platform/src/auth/device_cache.rs`: live verification, in-memory cache keys,
  exact 120-second cache boundary, invalid/revoked eviction, two-second HTTP timeout;
  5xx/network errors use stale-if-error, other bad status/body fails closed.
- `crates/platform/src/auth/layer.rs`: credential parsing and role/device access rules.
- `crates/platform/src/messaging.rs`: publish waits for broker acknowledgement;
  current stream retention is one day and broker deduplication window is 120 seconds.
- Current simulator uses a placeholder, resets sequence on restart, and does not
  retain failed sends. Current gateway trusts static `DEVICE_KEYS`.

## Implementation boundaries

| Slice | Files to change | Result and validation |
| --- | --- | --- |
| Gateway auth | `services/telemetry-gateway/src/{main,lib,ingest}.rs`, Cargo.toml, Compose | Shared auth, no static-key fallback; real auth/outage HTTP tests |
| Simulator persistence | `services/bus-simulator/src/store.rs`, service migrations, Cargo.toml, database bootstrap | Transactional sequence/progress/queue; crash and competing-instance tests |
| Schedules and movement | simulator `network.rs`, `geometry.rs`, `engine.rs` | 001 API reader, real shapes, ordered stop projection, previous-day trips; injected-clock tests |
| Controls and delivery | simulator `runtime.rs`, `store.rs`, typed control requests | Reviewed Svc controls and exact retry payloads; concurrency/timeout tests |
| Integration | `scripts/telemetry_e2e.py`, process tests, Compose, CI smoke | Authentication, broker outage, restart, real schedule, faults and isolation |

Names above are planned modules, not claims that files already exist. Rust 1.93,
Axum/Tokio, sqlx, reqwest, serde, chrono and existing contracts/platform are sufficient;
use the existing timezone support needed by 001 rather than inventing UTC offsets.

## Contracts

- [HTTP and access](contracts/http-api.md): gateway and simulator routes, failures,
  timeouts, configuration, liveness/readiness and control idempotency.
- [Events and delivery](contracts/telemetry-delivery.md): unchanged v1 messages,
  sequence lifecycle, duplicate/reorder responsibilities and recovery boundary.
- [Owned data](data-model.md): simulator journal and deployment provisioning.

Simulator queries all five lines and their variants and both current/previous Lisbon
service dates, with a two-second HTTP timeout and refresh every 30 seconds. It uses
`expected_at` instants, not parsed local strings. During a refresh outage it may finish
already loaded immutable trip assignments; it creates no new assignments from stale
data. Readiness is false until refresh succeeds. Refresh changes apply to future
assignments; an active trip keeps its original schedule for reproducible history.

Assign available buses deterministically by earliest departure, then dated trip id;
one active trip per bus. If there are more simultaneous trips than configured buses,
expose an unassigned count; never claim that every scheduled trip was simulated.
No service/empty timetable is a healthy idle state. The derived timetable is selected
by core's response; simulator must not maintain a second conflicting selector.

Project ordered stops onto shape segments using nondecreasing distance, honoring
001's shape tolerance; reject an unusable variant visibly. Interpolate distance
between adjacent scheduled stops, hold at a stop during injected delay, and emit
arrival then departure at the same instant when 001 provides only one stop time.
Equal timestamps are ordered by sequence. No artificial dwell time alters the schedule.

Door fixtures: for zero-based stop index i of n, board `(i % 4) * 8` and alight at most
`(i % 3) * 2` in the first half of the trip, then board `(i % 4) * 2` and alight at most
`(i % 3) * 12`; boarding never takes the count above the default capacity of 136, and the
final stop alights everyone. Long trips therefore pass through low, medium and full (FR-29,
D-16) without raising sensor anomalies (FR-47). These invented
sensor fixtures are labelled as demo data, independent of ticketing. Alternate
anomaly fixtures belong in integration tests with 012.

## Constitution and acceptance gates

Separate builds/stores preserve NFR-01; contracts preserve NFR-02; durable delivery,
duplicates and recovery address NFR-03. Full FR-12/FR-45 acceptance requires 004/012
consumer tests, not just a gateway broker test. Operational events consumed only after
one-day stream expiry remain a risk. Luís approved retaining operational events on
2026-11-11 in the task conversation; the stream migration still needs technical review
with Simão before claiming no event loss. Position pings may expire (A-04).

Record real checks and independent review in the evidence log. Before declaring code
complete run README formatting, Clippy, workspace unit/doc tests, builds, Python process
tests and relevant Compose/smoke/auth/network/telemetry checks. NFR-12 load targets and
NFR-13 recovery timing must be measured, never inferred from configuration.

Named approvals: Simão (001 consumer, 004/012 event lifecycle and history), Miguel
(002 auth and simulator Svc access). Luís owns implementation and deployment changes.
