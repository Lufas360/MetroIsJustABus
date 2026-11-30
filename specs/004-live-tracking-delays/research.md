# Research: Live Tracking and Delays

Date: 2026-11-13. Decisions for [plan.md](plan.md). Each one cites the spec requirement it serves.
Nothing here is a stakeholder decision; owner answers are in the spec's Clarifications.

## R1: Everything stays inside `core-api`, in the `core` database

**Decision**: a new `live` module in `core-api` consumes telemetry, stores state in the `core`
database (migration `0007_live_tracking.sql`) and serves the routes. No new service, no new store.

**Rationale**: delay matching needs 001's `planned_trips` and `stop_times` in the same transaction
(LIV-004: the scheduled time in effect when the event is processed). 005 also lives in `core-api` and
reads the delay log in its own transactions (LIV-014). ADR 0002 places the telemetry consumer in core.

**Alternatives**: a separate live service with its own database would need 001's schedule over HTTP on
every stop event, losing the single transaction between schedule read and history write, and would
add a deployable for no requirement.

**Migration number**: `0005` belongs to 006 (merged) and `0006` to 013 (#68, `0006_audit_log.sql`),
so 004 uses `0007` (renamed on 2026-11-15). Checked on 2026-11-13 (T005) with `sqlx` 0.8.6 against PostgreSQL 17: after applying
`0001`-`0004` and a stub `0006`, adding a stub `0005` and running the migrator again applied it
(applied order 1, 2, 3, 4, 6, 5) without an error. `Migrator::run` only refuses an applied version
missing from the source (`VersionMissing`) or a changed checksum, so a lower number merged later is safe.

## R2: Two durable consumers, both robust to delivery order

**Decision**:

| Durable | Filter | Deliver policy on first creation | Effect |
| --- | --- | --- | --- |
| `core-api-positions` (existing name) | `telemetry.v1.position.>` | `New` (unchanged; existing consumers keep their config) | guarded upsert of the latest position |
| `core-api-operational` (new) | `telemetry.v1.stop.>`, `telemetry.v1.status.>` | `All` | inbox, stop events, delay, trip lifecycle, status |

`passenger_count` is not consumed (012, ASM-05).

**Rationale**: positions and operational events have different rules (003 contract: watermark for
positions, identity deduplication for the others). Separating them means a failing stop event cannot
hold back the live map. `All` on the new consumer processes operational events already retained in
the stream once, which is correct history (FR-45). The existing helper `platform::messaging::run_consumer`
acknowledges after the handler returns, and negatively acknowledges with a 5-second delay on error, so a
failed message can be overtaken by later ones. The design therefore never depends on delivery order:
the current delay is chosen by `recorded_at` (LIV-005), the position by sequence (LIV-001), and trip
end by sequence (LIV-019 b).

**Consumer configuration is fixed on first creation**: `get_or_create_consumer` in async-nats 0.50.0
(`jetstream/stream.rs`) asks the server for the consumer's info and, if it exists, returns it with the
server's configuration; the config passed in is used only when creating. Changing a durable's filters
or deliver policy later therefore needs a new durable name or an explicit update. For this reason
`core-api-operational` is created only once its stop handling, its status handling and the
`trip_delay_log` writes exist; otherwise stop events would be acknowledged without their effect or
without their log entry, and never matched or logged later.

`run_consumer` passes the handler the payload only, not the subject; the handler works from the
payload, and the platform crate is not changed.

**Poison messages**: an undecodable payload or an identity mismatch is permanent. The handler records
an anomaly and returns success, so the message is acknowledged; returning an error would redeliver it
forever. Only transient failures (database) return an error.

**Alternatives**: one consumer for all subjects (couples the map to operational failures); ordered
consumers (no durable ack floor, so a restart could skip operational events).

## R3: Deduplication by identity in the same transaction as the effect

**Decision**: table `telemetry_inbox` keyed by `(vehicle_id, sequence)`, with the event id and a SHA-256
of the canonical JSON of `data`. The handler inserts with `ON CONFLICT DO NOTHING`; on conflict it
compares the hash. Same hash: duplicate, no effect. Different hash: conflicting copy, recorded in
`telemetry_anomalies`, no effect (LIV-006, LIV-007). The insert and the effect commit together;
acknowledgement follows commit.

**Rationale**: the broker's 120-second duplicate window is not enough (003 contract). The primary key
also serialises concurrent copies: the second insert waits for the first transaction and then sees the
conflict, so two concurrent deliveries produce one effect.

**Identity check**: the envelope's `event_id` must equal `UUIDv5(vehicle_id:sequence)` from
`TelemetryMessage::event_id`. A mismatch is an anomaly (`identity_mismatch`), not processed.

Positions do not use the inbox: the guarded update `WHERE position_sequence < $new` is idempotent and
is the persisted watermark (LIV-001).

## R4: Matching a stop event to the schedule

**Decision**:

1. Split the dated trip id at the last `@` into planned trip id and `YYYY-MM-DD` service date (the one
   parse 001 allows). A malformed id is unmatched, reason `unknown_trip`.
2. Look up the planned trip with its timetable. Unmatched when: not found (`unknown_trip`); timetable
   kind is not the active one (`inactive_timetable`, ASM-07); `in_service` false (`retired_trip`);
   service date before `valid_from` or of another day type (`no_service`).
3. Among the trip's `stop_times` with that `stop_id`, take the lowest `position` that has no matched
   event of the same kind. None with that stop: `unknown_stop`. All already used:
   `stop_already_recorded`.
4. Scheduled instant: `network::time::expected(service_date, elapsed_seconds)`, the same function 001
   uses for `expected_at`, so DST and after-midnight trips agree with what passengers see (LIV-009).
5. Delay: `(recorded_at - scheduled_at).num_seconds()`, truncated toward zero, signed (LIV-003,
   LIV-018).

Matching runs inside the transaction that holds the `live_trips` row lock for that dated trip, so
two stop events of one trip cannot both take the same position. A partial unique index on
`(dated_trip_id, stop_position, kind)` backs this up.

**Rationale**: reading `stop_times` at processing time gives "the scheduled time in effect when the
event is processed"; 001's snapshot load is one transaction, so a read sees one snapshot only.

**Alternative**: cache schedules in memory. Rejected: stale after a snapshot reload, and no gain at
this load (a stop event every few tens of seconds per bus).

## R5: Trip lifecycle

**Decision**: table `live_trips`, one row per dated trip that ever became active.

- **Activation**: the first processed position or stop event that names a dated trip which matches the
  active timetable (R4 steps 1 and 2) creates the row as `active`. A position naming an unmatched trip
  is still shown, with `trip_known = false`, and creates no row.
- **(a) last stop**: a matched arrival or departure at the trip's highest `position` ends it
  (`last_stop`).
- **Current vehicle**: `live_trips.vehicle_id` is the vehicle of the message naming the trip with the
  latest `recorded_at`: it changes only when a message's `recorded_at` is strictly greater than
  `last_telemetry_at`, and on a tie the current vehicle stays, because sequences of different
  vehicles are not comparable. With a replacement bus it alternates between the two.
- **(b) vehicle moved on**: `vehicle_live` keeps the vehicle's current trip and the sequence that last
  named it. A message from that vehicle with a higher sequence naming another trip, or a position with
  no trip, ends the previous trip (`vehicle_moved_on`) **only if that vehicle is the trip's current
  vehicle**. Otherwise the trip is left as it is (another bus is running it). A lower sequence changes
  nothing. "Another trip" includes a trip outside the active timetable (owner, 2026-11-13).
- **(c) silence**: a sweeper in each instance runs every 30 seconds and ends active trips whose
  `last_telemetry_at` (the latest `recorded_at` naming them) is more than 30 minutes before now
  (`silence`). The update is guarded by `state = 'active'`, so concurrent sweepers are harmless.
- **Reactivation window**: "new telemetry" in LIV-019 is a processed message naming the trip with
  `recorded_at` within the last 30 minutes. An old message from a backlog is stored in history but
  does not revive a trip that the next sweep would end again.
- **Reactivation**: a trip ended by `silence` becomes active again on any message in the window. A trip
  ended by `vehicle_moved_on` becomes active again only on a message in the window from a vehicle other
  than its `vehicle_id` (which, when it ended, was the vehicle that moved on): a replacement bus. The
  same vehicle's late messages do not revive it. A trip ended by `last_stop` stays ended. Messages that
  do not revive a trip are history only.

Every activation, end and reactivation appends to `trip_delay_log` and notifies the hub in the same
transaction.

The reactivation window is a reading of "new telemetry" in LIV-019; Simão (owner) agreed with it at
plan review on 2026-11-13.

**Locking**: every write for a trip takes its `live_trips` row lock before inserting into
`trip_delay_log`, so per trip the log's `seq` follows commit order (R6). The position and operational
consumers run concurrently and both touch `vehicle_live` and `live_trips`, so one lock order applies
everywhere: the `vehicle_live` row first, then `live_trips` rows in `dated_trip_id` order. The sweeper
locks only `live_trips` rows.

## R6: Delay feed for 005

**Decision**: append-only table `trip_delay_log` with a `bigserial` cursor. Entries: `trip_activated`,
`delay_changed` (new signed value, or null when unknown), `trip_ended` (with reason). An entry is
written only when the trip's state or current delay actually changes, in the transaction of the event
that caused it. 005 reads it by cursor in its own transaction and stores its cursor there; this is the
internal contract in [contracts/delay-feed.md](contracts/delay-feed.md).

**Rationale**: exactly-once exposure (SC-006) follows from writing the entry with the effect and from
the inbox making redelivery a no-op. A table survives crashes; an in-process callback would not.
005 also gets a full history to rebuild from.

**Alternatives**: a core domain event on NATS (`DisruptionChanged`-style). Not needed between two
modules of one service and would need a U3 agreement the spec removed from 004's blockers.

## R7: Live push: Server-Sent Events fed by PostgreSQL NOTIFY

**Decision**:

- Transport: SSE on `GET /api/v1/live` (`axum::response::sse`, already in `axum 0.8`). One-way is
  enough, `EventSource` reconnects by itself, and it passes through nginx without a protocol upgrade.
- Fan-out: each transaction that changes a vehicle or trip calls `pg_notify('live_changes', ...)` with
  `{kind, id}`. PostgreSQL delivers it only on commit, to every `core-api` instance. Each instance runs
  a hub (`sqlx::postgres::PgListener`) that re-reads the changed row and broadcasts it on a
  `tokio::sync::broadcast` channel to its SSE clients.
- Snapshot: on connect the client gets a `snapshot` event built from the hub's in-memory state.
- Resync: when the listener reconnects, the hub reloads all state from the database and sends a new
  `snapshot`, since notifications may have been missed. A subscriber that lags behind the broadcast
  buffer (1024 messages) also gets a fresh `snapshot` instead of the missed messages.
- Vehicles on a changed trip: on a `trip` notification the hub also re-reads every vehicle whose
  `current_trip_id` is that trip and broadcasts each as `vehicle`, so a client that follows only
  `vehicle` events sees the new `delay_seconds` without waiting for a position.
- "Position unknown" without new telemetry: the hub ticks every second and broadcasts a `vehicle` event
  with `stale = true` for each vehicle whose `recorded_at` became more than 30 seconds old. With the
  1-second tick and NFR-12's 10-second freshness, SC-002's 40-second bound holds with margin.
- nginx: the response carries `X-Accel-Buffering: no` and a comment line every 15 seconds, so the
  existing `/api/` location (default 60-second read timeout) neither buffers nor closes the stream. No
  change to `web/nginx.conf`.
- Limits: at most 1000 concurrent streams per instance; beyond that `503 live_unavailable` with
  `Retry-After`. 1000 is ten times NFR-12's target of 100 concurrent passengers. At most 50 open
  streams per client address; beyond that `429 rate_limited` with `Retry-After: 3` and a log line
  with the address. Why a per-address limit: without it one client could take all 1000 slots and
  every other passenger would get `503`. Why per address: the route is public, so there is no
  identity to limit by; the address is the one the 002 sign-in limiter already uses. Why 50: above
  a classroom of passengers behind one shared Wi-Fi, far below 1000, and within the per-address
  connection limits used in practice (about 20 to 64). A client over the limit falls back to polling
  `GET /api/v1/vehicles`. Accepted limits: many users behind one shared NAT count as one address,
  and the address is trustworthy only because core is reachable only through passenger-web's nginx,
  which overwrites `X-Forwarded-For`. A limit in nginx was not chosen because `web/nginx.conf` is not
  004's. The hub is not ready until its first load succeeds; until then the stream answers
  `503 live_unavailable`, and browsing is unaffected (LIV-016). `/vehicles` and `/live/trips` read
  the database directly and do not depend on the hub.

**Rationale**: NOTIFY inside the transaction is exactly "after commit, to all instances". Today Compose
runs one instance, but a durable consumer shared by two instances would split messages between them;
an in-process channel would then miss half the changes.

**Alternatives**: WebSocket (two-way not needed, more proxy configuration); in-process broadcast only
(wrong with more than one instance); clients polling `GET /vehicles` (fails FR-15's push requirement).

## R8: Read API shape and backward compatibility

**Decision**: keep `GET /api/v1/vehicles` and its `VehicleSnapshot`, which 009 already uses
(`web/src/api/types.ts`). Add optional fields only: `status`, `trip_known`, `delay_seconds`.
`trip_id`, `trip_known` and `delay_seconds` all describe the vehicle's current trip
(`vehicle_live.current_trip_id`), so `delay_seconds` is always the delay of the `trip_id` beside it. When
`stale` is true, `lat`/`lon` are the last known position and `recorded_at` is when it was last seen;
the client must show "position unknown" and not the point as current (LIV-002). New routes:
`GET /api/v1/live` (SSE), `GET /api/v1/live/trips` (active trips) and
`GET /api/v1/live/trips/{dated_trip_id}` (one trip with observed stop events, also after it ended).

**Access**: all public (P), like `/vehicles`. They are new rows for the 002 access matrix, reviewed by
Miguel (LIV-012, ASM-06): he approved the two trip routes on #65 (2026-11-14) and `GET /api/v1/live` on
#65 (2026-11-16). Until its row was approved, a route stayed declared in `access.rs` but answered `501`
naming FR-15.

## R9: Vehicle status

**Decision**: `vehicle_live.status` holds the status with the highest sequence; each status event is
kept permanently in `telemetry_inbox` (payload as received), which is its operational history (FR-45).
A vehicle with a status but no position yet is not listed by `/vehicles` (its `lat`/`lon` are required
by the existing contract) but is kept for when its first position arrives.

## R10: Time and testing seams

**Decision**: pure functions take `now: DateTime<Utc>` (staleness, silence, reactivation window); the
hub and sweeper read the clock once per tick. Hub tests use `tokio::time::pause`. Database tests use
`#[sqlx::test]` with the 001 test snapshot fixture already in `tests/fixtures/network`.

CI's Rust job has PostgreSQL but no NATS. Handlers therefore take decoded bytes and a database
transaction, and are tested without NATS. The JetStream wiring is exercised by the Compose job and by
`scripts/live_e2e.py`; if those cannot run, they are reported as unverified.

## R11: Dependency on the 003 branches

The consumer relies on the 003 contract (PR #52 with PR #57), not on 003 code. Retention of operational
events (#57) is needed for FR-45 and NFR-13 claims; until it merges, events older than the stream's
one-day limit can be lost while core is down, and no such claim is made. The end-to-end script needs a
running gateway and simulator; it uses whatever is on `main` and documents the device key it needs.
