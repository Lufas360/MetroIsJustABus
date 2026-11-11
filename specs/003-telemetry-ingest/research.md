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

Proposed final concurrency choice: one process-wide session advisory leadership lock
per simulator database, held by one dedicated connection; rows serialize engine,
delivery and control operations. Standby process serves liveness and read-only fleet
state but does not simulate/send; successful controls can still transactionally write
shared desired state. Use pool max 10 including the leadership connection. On lost
leadership pause and reload/reacquire; an already in-flight delivery may complete and
be replayed by the new leader with the same identity. Idempotency handles that overlap.

## R3: Preserve v1 and separate position ordering from operational history

Keep existing event id/fields/subjects. Set envelope occurred_at from recorded_at for
stable retries. Consumers persist event ids atomically with effects and use a separate
position watermark; global sequence suppression would lose late sensor/stop events.
Changed payload under a reused id is a producer fault, not a second valid event.

## R4: Retain operational events; review the migration

Luís approved retaining operational events on 2026-11-11 in the task conversation.
This is his approval, not Simão's. Current one-day expiry of all telemetry is not permanent
operational history. Proposed implementation: separate position versus operational streams while retaining v1
subjects; positions expire after one day and operational events have no age expiry.
This requires migrating
the existing wildcard stream without overlapping subjects or deleting outstanding
events, plus 004 consumer changes. Migration and disk-capacity handling still need
technical review. No Built/no-loss claim is permitted until that contract and tests exist.
This does not block adopting the already merged 002 auth mechanism.

## R5: Svc controls and deterministic movement

Use existing service-token access for simulator inspection/fault controls, loopback host
ports and no web proxy. No new end-user roles. This changes the scaffold's public fleet
list and needs Miguel's access-matrix review. Use 001 UTC stop instants and route shape;
query today and yesterday's Lisbon service dates. Do not estimate timezone offsets.
One stop time produces same-instant ordered arrival/departure, not invented dwell time.
Door counts are deterministic demo fixtures and never derived from validations.
