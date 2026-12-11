# Design decisions for owner review

Date: 2026-11-11. Evidence is repository source inspection, not runtime validation.

## R1: Reuse shared auth

Use platform `DeviceKeyVerifier`, `SignatureResolver` and access guards. They implement
002's cache and failure distinctions. Rejected: copying verification/cache logic into
the gateway or keeping static keys as an outage fallback. The existing two-second
verification timeout fits a five-second simulator request with two-second broker wait.

## R2: Persist sequence and delivery together

Propose a simulator-owned PostgreSQL database on the existing server. An in-memory
counter reuses identities after restart; timestamp-based counters assume clocks never
regress; an epoch wire field changes every consumer's contract. An atomic local journal
could work but adds locking/fsync/recovery and a new backup/storage path. PostgreSQL
reuses the project's deployment and transactional testing tools, at the cost of another
owned schema and explicit existing-volume provisioning.

Implemented concurrency choice: lock each vehicle row and compare its persisted five-second
UTC tick bucket before generating progress/events; this serializes concurrent processes
without a dedicated leadership connection. Per-message delivery claims expire after ten
seconds and may replay the original identity after a lost acknowledgement. Fault requests
use transaction-scoped key locks plus vehicle row locks. The pool stays capped at ten.
PostgreSQL tests exercise competing engines, queue claims, rollback and idempotency.

The implemented upgrade range floor uses UTC epoch milliseconds only as a minimum
when registering a vehicle; per-event allocation is still transactional and the stored
maximum prevents a backward clock from lowering it. Pending message identities are
never rewritten. This avoids collisions with the old scaffold's small in-memory
counter without adding an epoch wire field. Losing/restoring the journal requires an
explicit recovery decision or a new device identity.

## R3: Preserve v1 and separate position ordering from operational history

Keep existing event id/fields/subjects. Set envelope occurred_at from recorded_at for
stable retries. Consumers persist event ids atomically with effects and use a separate
position watermark; global sequence suppression would lose late sensor/stop events.
Changed payload under a reused id is a producer fault, not a second valid event.

## R4: Retain operational events in the existing stream

Luís approved operational retention on 2026-11-11. Actual NATS 2.11 integration verified
an in-place change to no stream-wide age expiry plus `allow_msg_ttl`, with a one-day
`Nats-TTL` header on positions only. A bounded position-only cleaner handles legacy
messages without a TTL. Existing operational messages and v1 subjects survive; splitting
streams would add unnecessary consumer changes and migration risk. Discard-new prevents
an explicit size bound from silently deleting history. Consumer inbox/history transactions
remain 004/012 work; the gateway does not claim those effects.

[Official TTL design](https://github.com/nats-io/nats-architecture-and-design/blob/main/adr/ADR-43.md).

## R5: Svc controls and deterministic movement

Use existing service-token access for simulator inspection/fault controls, loopback host
ports and no web proxy. No new end-user roles. This changes the scaffold's public fleet
list and needs Miguel's access-matrix review. Use 001 UTC stop instants and route shape;
query today and yesterday's Lisbon service dates. Do not estimate timezone offsets.
One stop time produces same-instant ordered arrival/departure, not invented dwell time.
Door counts are deterministic demo fixtures and never derived from validations.
