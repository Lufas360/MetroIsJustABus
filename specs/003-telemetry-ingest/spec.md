# Feature Specification: Telemetry ingestion and bus simulation

**Feature branch**: `003-telemetry-ingest`
**Created**: 2026-11-11
**Owner**: Luís Henriques
**Status**: Draft for review; no Spec, Plan or Built approval is claimed.

## Scope and dependencies

Deliver authenticated telemetry and a schedule-driven simulator for FR-09, FR-12,
FR-16 and FR-17, supporting FR-10, FR-11, FR-13 and FR-45. Reuse the existing
telemetry message types rather than silently changing their fields or event subjects.
Feature 001 supplies shapes, stops and dated trips; feature 002 supplies device
verification. Simão owns the downstream consumer in 004/012, including stale-position
display, delay calculation, occupancy and historical persistence. Passenger SSE and
automatic disruptions remain in 004/005.

The current gateway uses static keys and the simulator follows a placeholder loop.
These do not establish completion of this feature. This draft defines the next slice;
implementation follows the repository's Spec and Plan review gates.

## User scenarios and testing

### 1. Receive authenticated bus reports (P1)

Operations needs each report to be attributable to the bus that sent it.
Independent test: send telemetry with real seeded device keys and inspect accepted
events, refusals and verification calls.

1. Given an enabled bus, a valid key and matching vehicle identity, a valid report
   is accepted only after the broker acknowledges it.
2. Missing, invalid, revoked or disabled credentials are refused; a validator key
   or account credential cannot authorize a bus report.
3. A valid bus key cannot publish another vehicle's report. Both bearer and device
   credentials in one request are rejected using the 002 contract.
4. While core is reachable, every request verifies the key; revocation takes effect
   on the next verification. An explicit invalid/revoked result removes any previous
   valid cache entry and cannot fall back to it.
5. During a verification outage only a previously valid result at most 120 seconds
   old may authorize a request. Unknown or expired entries fail closed. Recovery
   resumes live verification. Keys and service tokens never appear in logs.

### 2. Retry telemetry through outages (P1)

Operations needs retries and concurrent deliveries to preserve message identity.
Independent test: interrupt broker acknowledgements and replay reports concurrently.

1. Retries retain vehicle id, sequence, event id, timestamp and payload. Sequence
   increases per vehicle across all message kinds, not separately per kind.
2. Concurrent identical retries produce one logical effect in the downstream
   consumer. Broker deduplication alone does not establish this guarantee.
3. A broker error or acknowledgement timeout returns a retryable failure; an
   uncertain acknowledgement is never reported as confirmed acceptance.
4. A late position cannot replace a newer position downstream (004). Late stop and
   door-counter events are handled separately so position ordering cannot silently
   discard operational history (004/012, FR-45).
5. Service restart and broker reconnect preserve the identity of messages awaiting
   retry. Simulator restart never reuses an existing vehicle/sequence for new data.

### 3. Simulate the real network and faults (P1)

The team needs repeatable integration scenarios on the selected real timetable.
Independent test: run a dated scheduled trip along its shape and inject faults.

1. Each simulated trip uses a 001 dated trip id, its ordered stops and real route
   shape. Official and derived schedules use the same environment selection as
   core; derived schedules remain labelled. There is no accelerated clock.
2. In normal operation each active bus reports position about every five seconds
   and emits arrival/departure and door-counter reports at stops. Counts do not
   depend on ticket validation (FR-30).
3. The trip's service date remains the timetable's date after midnight; wall-clock
   time is UTC and timetable interpretation follows Europe/Lisbon (NFR-11).
4. Fault controls support delay, breakdown, offline period and duplicate delivery.
   Each fault has a documented duration/reset and observable state without keys.
5. An offline period longer than 30 seconds produces no new position until it ends,
   allowing 004 to verify its position-unknown behavior. Duplicate injection sends
   the original message, rather than allocating a new sequence.
6. Empty/no-service schedules and temporary network-data unavailability do not
   fabricate trips or revert to the placeholder shape. Health stays available and
   the simulator retries loading data with a visible unavailable/idle state.

## Functional requirements

| ID | Requirement | Traces to |
| --- | --- | --- |
| TEL-001 | Gateway shall enforce `Dv(bus)` and matching `device_id`/`vehicle_id` using the 002 verification and cache rules. | FR-17, FR-43 |
| TEL-002 | Gateway shall reject zero sequence, malformed identifiers, invalid coordinates and invalid timestamps before publishing; detailed bounds belong in the reviewed Plan. | FR-09, NFR-02 |
| TEL-003 | Gateway shall preserve existing telemetry v1 payloads and deterministic event identities; acceptance requires broker acknowledgement within a bounded wait. | FR-09, FR-12, NFR-03 |
| TEL-004 | Duplicate, reordered, acknowledgement-loss and restart scenarios shall be verified with the consumer owner; historical events shall not use a position-only ordering rule. | FR-12, FR-45, NFR-03 |
| TEL-005 | Simulator shall use 001 shapes, ordered stops and active dated trips with real UTC time and correct service dates. | FR-16, NFR-11 |
| TEL-006 | Simulator shall emit positions, stop events, door counts and vehicle status using a shared per-vehicle sequence. | FR-09, FR-10, FR-11, FR-16 |
| TEL-007 | Simulator shall expose bounded, resettable delay/breakdown/offline/duplicate controls under an explicitly reviewed access rule. | FR-16, FR-43 |
| TEL-008 | Components shall serve liveness during dependency outages, expose meaningful readiness and recover without requiring a coordinated restart. | NFR-01, NFR-10, NFR-13 |
| TEL-009 | Restart/retry shall not allocate the same identity to different telemetry; stop/count recovery and retention shall be agreed with 004/012 before implementation. | FR-12, FR-45, NFR-03 |

## Key entities

- Bus identity: stable registered device id and secret key, held outside public state.
- Telemetry message: vehicle, sequence, UTC timestamp, kind-specific data and event id.
- Dated trip: opaque planned-trip id plus service date supplied by 001.
- Fault: target vehicle, type, duration/reset and observable execution state.
- Pending delivery: original message and retry state, without changing message identity.

## Success criteria

- SC-001: Credential tests cover missing, invalid, revoked, disabled, wrong-type,
  mismatched-device, dual-credential, warm-cache outage and cold-cache outage cases,
  including the exact 120-second boundary and recovery.
- SC-002: Concurrent duplicate and lost-acknowledgement scenarios show one logical
  consumer effect; restart tests show no identity reuse for different messages.
- SC-003: A real scheduled trip produces positions on its shape and ordered stop
  events, including an after-midnight trip with the original service date.
- SC-004: All four faults are observable, resettable and checked against their
  intended delivery behavior. Offline operation crosses the 30-second stale boundary.
- SC-005: Broker/core outages and recovery are exercised with bounded HTTP waits;
  unrelated core browsing remains available. NFR-12 load/latency targets are measured
  in feature 015; no performance result is asserted by this draft.

## Review decisions required

These are proposed design questions, not approved stakeholder decisions:

1. Luís and Simão: durable sequence allocation and retry state across simulator
   restarts; conflicting payloads for one vehicle/sequence; treatment of late stop
   and count events; whether shared v1 contracts need an additive change.
2. Luís and Miguel: simulator control authorization and bounded verification-call
   behavior for HTTP errors versus explicit invalid/revoked outcomes. Reuse 002's
   stale-if-error limit rather than introducing a static-key fallback.
3. Luís and Simão: schedule polling/recovery, shape/stop interpolation, fault duration
   bounds and door-count fixtures. No new network source or invented timetable.

## References

- [Requirements](../../docs/requirements.md), [team plan](../../docs/team-plan.md)
- [002 identity contract](../002-auth-roles-devices/contracts/identity-contract.md)
- [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md)
- [001 identifiers](../001-network-and-schedules/contracts/identifiers.md)
- [001 HTTP contract](../001-network-and-schedules/contracts/http-api.md)
- Existing messages: `crates/contracts/src/telemetry.rs`
