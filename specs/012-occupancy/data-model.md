# Data model: Occupancy

Migration `services/core-api/migrations/0013_occupancy.sql`, `core` database (research R1, R13;
`0011` belongs to 007, #77, and `0012` to 011, #128).
All times are `timestamptz` in UTC (NFR-11). Identifiers follow 001's
[identifiers contract](../001-network-and-schedules/contracts/identifiers.md) and are stored as
text. As in 004, there are no foreign keys to 001's tables: a new snapshot may retire trips, and
history keeps its rows (FR-45).

## Changes to existing tables

| Table | Change | Why |
| --- | --- | --- |
| `telemetry_inbox` (004) | `kind` CHECK widened to `('stop', 'status', 'passenger_count')` | counts share the 003 identity with every telemetry kind (research R2) |
| `audit_log` (013) | none; the new kind `bus_capacity_changed` matches the existing `kind` pattern and uses subject kind `device` | OCC-014, research R10 |
| `stop_events` (004) | new index `stop_events_by_service_date` on `(service_date) WHERE unmatched_reason IS NULL` (added at implementation, US7) | the FR-31 report reads one service date's matched stop events (research R12) |

All are additive, so an instance without 012 keeps working on the same database (blue-green,
ADR 0004).

## `passenger_counts`: every door count, permanent (OCC-001, OCC-005..OCC-007)

| Column | Type | Notes |
| --- | --- | --- |
| `event_id` | uuid PK | references `telemetry_inbox.event_id` |
| `vehicle_id`, `sequence` | text, bigint | the 003 identity |
| `dated_trip_id` | text | as received |
| `planned_trip_id`, `service_date` | text, date, nullable | null when the id does not parse |
| `stop_id` | text | as received |
| `boarded`, `alighted` | bigint | `>= 0`; the message carries `u32` |
| `recorded_at` | timestamptz | from the message |
| `unmatched_reason` | text, nullable | `unknown_trip`, `inactive_timetable`, `retired_trip`, `no_service`, `unknown_stop` (research R4) |
| `created_at` | timestamptz | |

The table is append-only. Triggers refuse `UPDATE`, `DELETE` and `TRUNCATE` with a message
containing `OCC-007` (the `audit_log` pattern; it guards against application statements, not
against a database administrator). The index on
`(dated_trip_id, vehicle_id, recorded_at, sequence) WHERE unmatched_reason IS NULL` serves the
series read (research R3) and the history route. A second index, on `(dated_trip_id) WHERE
unmatched_reason IS NOT NULL`, serves the history route's unmatched counts (added at
implementation, US2). A third, on `(service_date) WHERE unmatched_reason IS NULL`, serves the FR-31
report's read of one service date (added at implementation, US7).

## `trip_occupancy`: current state per trip and bus (OCC-002, OCC-003, OCC-010..OCC-012)

| Column | Type | Notes |
| --- | --- | --- |
| `dated_trip_id`, `vehicle_id` | text, text | composite PK |
| `first_recorded_at` | timestamptz | earliest `recorded_at` of this bus's matched counts on the trip |
| `capacity`, `seated` | integer, integer | in effect at `first_recorded_at` (research R5) |
| `raw_count` | bigint | sum boarded minus sum alighted; may be negative or above capacity |
| `out_of_range` | boolean | `CHECK (out_of_range = (raw_count < 0 OR raw_count > capacity))` |
| `flagged_counts` | integer | counts after which the series was out of range |
| `count_events` | integer | matched counts of this pair |
| `last_recorded_at`, `last_sequence` | timestamptz, bigint | latest count in recorded order; passenger `as_of` |
| `updated_at` | timestamptz | |

The row is created by the first matched count of the pair. After that it is rewritten only from
`occupancy::rules::series` over all of the pair's counts, by the count handler and by a capacity
change. It is never written from anything else, including validations (OCC-016). The primary key's
prefix `dated_trip_id` serves the join with `live_trips`.

The level is not stored. It is computed by `level(raw_count, capacity)` on read (research R6).

### Derived per count (on read, not stored)

`series(counts ordered by (recorded_at, sequence), capacity)` returns, for each count, its
`count_after` (the running sum) and `flagged` (`count_after < 0 OR count_after > capacity`). The
summary columns above are this function's result for the last count and the totals.

## `bus_capacity_changes`: capacity history per bus (OCC-012..OCC-014)

| Column | Type | Notes |
| --- | --- | --- |
| `id` | bigserial PK | breaks ties between changes with the same `effective_from` |
| `device_id` | text | references `devices (id)`; the handler accepts only `device_type = 'bus'`, which a test checks |
| `capacity` | integer | `CHECK (capacity >= 1)` |
| `seated` | integer | `CHECK (seated >= 0 AND seated <= capacity)` |
| `effective_from` | timestamptz | `clock_timestamp()` read in the insert after the exclusive bus lock is held; never `now()`, no default (research R5) |
| `changed_by` | uuid | the admin account |

The table is append-only, with the same triggers as `passenger_counts` and the message `OCC-012`.
The capacity at instant t is the row with the greatest `(effective_from, id)` among those with
`effective_from <= t`. With no such row, it is 136 with 54 seated. The index on
`(device_id, effective_from DESC, id DESC)` serves this lookup.

## Locks (research R11)

| Transaction | Order |
| --- | --- |
| Count | advisory lock of the bus, **shared**; then `telemetry_inbox` insert, `passenger_counts` insert, the `trip_occupancy` row `FOR UPDATE` |
| Capacity change | advisory lock of the bus, **exclusive**; then `bus_capacity_changes` insert, the affected `trip_occupancy` rows `FOR UPDATE` in `dated_trip_id` order, the `audit_log` insert |

The advisory key is `hashtext('occupancy.bus:' || vehicle_id)`; a collision only adds waiting.
Neither transaction locks 004's `vehicle_live` or `live_trips` rows. A deadlock fails the
transaction, and redelivery or the client's retry repeats it.

## Notification

Each count that changes a `trip_occupancy` row, and each capacity change for every trip it
recomputes, calls `pg_notify('live_changes', '{"kind":"trip","id":"<dated_trip_id>"}')`. This is
004's channel and payload, so 004's hub applies it unchanged (research R7).

## Entities in the spec mapped to storage

| Spec entity | Storage |
| --- | --- |
| Door count record | `passenger_counts`, plus `count_after` and `flagged` derived on read |
| Trip occupancy | `trip_occupancy` |
| Bus capacity | `bus_capacity_changes` (the current value is the latest row) |
| Passenger level | computed by `level()`; never stored |
| Telemetry anomaly | 004's `telemetry_anomalies` |
| Fare-evasion indicator | computed on read from `passenger_counts`, `stop_events` and 007's `validations` (research R12) |
