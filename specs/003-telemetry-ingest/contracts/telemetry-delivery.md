# Telemetry delivery contract draft v1

Requirements: FR-09..12, FR-16, FR-30, FR-45, NFR-02/03/09.
Affected consumers: Simão's 004/012; gateway and simulator: Luís.

Retain the existing four DTOs and subjects in `crates/contracts/src/telemetry.rs`:
position, stop, passenger_count and status. All kinds share a vehicle sequence.
Event id remains UUIDv5(NAMESPACE_OID, `vehicle_id:sequence`). No epoch field or
new event version is introduced by this plan.

The gateway serializes the existing typed envelope with deterministic event id and
`occurred_at` equal to message `recorded_at`; retries do not acquire a new occurrence
time. `Envelope::with_id` currently uses gateway time, so set the existing field
explicitly before publishing. `Nats-Msg-Id` is the event id. Schema/type stay unchanged.

## Producer responsibilities

Simulator commits sequence allocation, progress and immutable outbound message in one
transaction before any send. Restart reuses queued messages and resumes above the
last allocated sequence. Never reset a vehicle's sequence for a new trip or process.
Never run two emitters for one vehicle; serialize allocation/progress with database
locks and guarded updates. Explicit state loss needs a new registered vehicle identity;
do not silently reuse sequence one.

Delivery uses one worker per vehicle. Request timeout five seconds; transient errors
retry with capped exponential backoff (1, 2, 4, then 5 seconds). No jitter is required
in deterministic tests. Continue other vehicles independently. Auth/config/422 failures
remain visible pending errors and retry at five seconds after configuration can recover;
never rewrite a rejected message into a different message under the same identity.

After 202, mark delivered transactionally and remember the last acknowledged message
for duplicate injection. A crash before marking delivered causes a safe replay. At
most one pending position per vehicle is needed; replacement allocates a fresh sequence
and retains only the latest unsent position. Never replace a message currently sending.
Stop/count/status messages are never coalesced or silently dropped. During offline
faults normal journal generation continues, with coalesced positions. On recovery send
pending operational events in sequence order, then the latest position.

Bound pending operational queue to 10,000 per vehicle. At the limit pause simulation
progress and report unavailable/backlog-full rather than discard history; resume on
drain, preserving delayed schedule. Database errors pause progress and allocation.
No capacity/full condition rejects a ticket or changes ticketing state.

## Consumer responsibilities requiring Simão approval

- Persist processed event identity in the same transaction as operational history;
  acknowledge after commit. Broker's 120-second duplicate window is insufficient.
- Persist a position watermark per vehicle. Older sequence positions cannot replace
  newer ones; restart cannot reset the watermark. Staleness uses `recorded_at`, not
  delivery time, with position unknown when age is greater than 30 seconds (004).
- Deduplicate stop/count/status by identity, not the position watermark. A delayed
  operational event must still enter history once. Occupancy must handle late counts
  according to 012's reviewed rule; simply ignoring every lower sequence is insufficient.
- Persist scheduled UTC time used for delay comparison (FR-44). Never reinterpret
  historical delay against edited schedules. Passenger counts come only from sensors.
- Conflicting received payload under an already processed identity is an anomaly,
  never a second operational effect.

## Retention decision and implementation

Luís approved keeping operational events on 2026-11-11. The gateway updates the existing
TELEMETRY stream in place: no stream age expiry, per-message TTL enabled, and reject-new
rather than discard-old if configured storage limits are reached. Existing subjects,
sequences, messages and durable consumers remain in place. New position publishes carry
`Nats-TTL: 24h`; stop/count/status publishes carry no TTL. This requires NATS 2.11+,
already pinned by Compose. Initialization failure makes readiness negative.

A bounded cursor scans 200 existing stream sequences every three seconds and deletes
only position subjects whose broker publish time is older than one day. This covers
legacy positions without TTL; operational subjects are never removed by this cleaner.
The cursor wraps and resumes after restart. Disk exhaustion rejects new publications,
so the simulator retains pending operational events and eventually pauses at its bound.

Actual NATS integration tests cover upgrading the old one-day configuration without
losing existing operational messages, repeating initialization, legacy-position-only
cleanup, per-message position expiry and continued operational retention. 004/012 still
own transactional historical effects and durable consumer deduplication; retention alone
is not completion of FR-45/NFR-13.

Sources: [NATS message TTL contract](https://github.com/nats-io/nats-architecture-and-design/blob/main/adr/ADR-43.md),
[official headers](https://github.com/nats-io/nats.docs/blob/master/nats-concepts/jetstream/headers.md).
