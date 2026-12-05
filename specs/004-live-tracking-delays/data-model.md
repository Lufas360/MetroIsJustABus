# Data model: Live Tracking and Delays

Migration `services/core-api/migrations/0007_live_tracking.sql`, `core` database (research R1). All
times are `timestamptz` in UTC (NFR-11). Identifiers follow 001's
[identifiers contract](../001-network-and-schedules/contracts/identifiers.md); they are stored as text
and never parsed, except the dated trip id split in research R4.

No foreign keys to 001's tables: a new snapshot may retire planned trips, and history must keep its
rows (LIV-004). `planned_trip_id` is kept as text.

## `vehicle_live` — latest state per vehicle (LIV-001, LIV-002, LIV-010, LIV-019 b)

| Column | Type | Notes |
| --- | --- | --- |
| `vehicle_id` | text PK | |
| `position_sequence` | bigint, nullable | the persisted watermark; null until the first position |
| `lat`, `lon` | double precision, nullable | last known position |
| `recorded_at` | timestamptz, nullable | of that position; staleness is measured from it |
| `position_trip_id` | text, nullable | the trip the last position named; diagnostic only, `VehicleSnapshot.trip_id` comes from `current_trip_id` |
| `trip_known` | boolean | false when `current_trip_id` does not match the active timetable; set with it |
| `status` | text, nullable | `in_service`, `breakdown`, `out_of_service` |
| `status_sequence` | bigint, nullable | status with the highest sequence wins |
| `current_trip_id` | text, nullable | trip this vehicle is running, for rule (b) and `VehicleSnapshot.trip_id`, `trip_known` and `delay_seconds`, which all refer to it |
| `current_trip_sequence` | bigint, nullable | sequence of the message that last set `current_trip_id` |
| `updated_at` | timestamptz | |

Rules: a position is applied only with `WHERE position_sequence IS NULL OR position_sequence < $seq`.
Status likewise with `status_sequence`. `current_trip_id` is updated only by messages that carry
a trip field (positions and stop events; status messages never touch it), and only when the message's
sequence is greater than `current_trip_sequence` (or that is null): it becomes the message's trip,
or null for a position with no trip, and `current_trip_sequence` becomes the message's sequence. It is
updated whether or not the trip matches the active timetable, and `trip_known` is set in the same
update from the same lookup (true when there is no trip). Positions are not kept historically (FR-45: raw pings live
only in the stream).

## `telemetry_inbox` — processed operational events, permanent (LIV-006, LIV-007, FR-45)

| Column | Type | Notes |
| --- | --- | --- |
| `vehicle_id`, `sequence` | text, bigint | composite PK: the 003 identity |
| `event_id` | uuid, unique | `UUIDv5(vehicle_id:sequence)` |
| `kind` | text | `stop` or `status`; also `passenger_count` since 012 (migration `0012_occupancy.sql`) |
| `payload` | jsonb | `data` as received |
| `payload_sha256` | bytea | of the canonical JSON of `data` |
| `recorded_at` | timestamptz | from the message |
| `processed_at` | timestamptz | |

## `stop_events` — observed arrivals and departures, permanent (LIV-003, LIV-004, LIV-008)

| Column | Type | Notes |
| --- | --- | --- |
| `event_id` | uuid PK | references `telemetry_inbox.event_id` |
| `vehicle_id`, `sequence` | text, bigint | |
| `dated_trip_id` | text | as received |
| `planned_trip_id`, `service_date` | text, date, nullable | null when the id does not parse |
| `stop_id` | text | as received |
| `kind` | text | `arrival` or `departure` |
| `recorded_at` | timestamptz | actual time |
| `stop_position` | integer, nullable | matched position on the trip |
| `scheduled_at` | timestamptz, nullable | scheduled time used (FR-44); never updated |
| `delay_seconds` | integer, nullable | signed; never recalculated |
| `unmatched_reason` | text, nullable | `unknown_trip`, `inactive_timetable`, `retired_trip`, `no_service`, `unknown_stop`, `stop_already_recorded` |
| `created_at` | timestamptz | |

Checks: either `unmatched_reason` is null and `stop_position`, `scheduled_at`, `delay_seconds` are all
set, or `unmatched_reason` is set and those three are null. Partial unique index on
`(dated_trip_id, stop_position, kind) WHERE unmatched_reason IS NULL`. Index on `(dated_trip_id,
recorded_at)` for the trip detail route. No `UPDATE` is ever issued on this table.

## `live_trips` — dated trips that became active (LIV-005, LIV-019)

| Column | Type | Notes |
| --- | --- | --- |
| `dated_trip_id` | text PK | |
| `planned_trip_id`, `service_date` | text, date | |
| `line_id` | text | copied at activation, for the live list |
| `vehicle_id` | text | current vehicle: changes to the vehicle of a message naming the trip only when its `recorded_at` is strictly greater than `last_telemetry_at`; on a tie the current vehicle stays, because sequences of different vehicles are not comparable; alternates with a replacement bus; not changed by messages that do not revive an ended trip |
| `state` | text | `active` or `ended` |
| `ended_reason` | text, nullable | `last_stop`, `vehicle_moved_on`, `silence`; set only when `ended` |
| `activated_at`, `ended_at` | timestamptz | `ended_at` nullable |
| `last_telemetry_at` | timestamptz | latest `recorded_at` of a message naming it |
| `delay_seconds` | integer, nullable | current delay; null means unknown |
| `delay_event_id` | uuid, nullable | stop event it came from |
| `delay_recorded_at`, `delay_sequence` | timestamptz, bigint, nullable | ordering key for LIV-005 |
| `updated_at` | timestamptz | |

Index on `(state) WHERE state = 'active'` for the sweeper and the live list.

### State transitions

```text
(none) --first matching telemetry--> active
active --arrival/departure at last stop--> ended(last_stop)
active --its current vehicle names another trip or none, higher sequence--> ended(vehicle_moved_on)
active --another vehicle names another trip or none--> unchanged
active --last_telemetry_at older than 30 min--> ended(silence)
ended(silence) --message naming it, recorded within the last 30 min--> active
ended(vehicle_moved_on) --message naming it from a different vehicle, recorded within the last 30 min--> active
ended(vehicle_moved_on) --message from the same vehicle, or recorded earlier--> unchanged (history only)
ended(last_stop) --any message--> unchanged (history only)
```

Current delay rule (LIV-005): a matched stop event replaces the trip's delay only if
`(recorded_at, sequence)` is greater than `(delay_recorded_at, delay_sequence)`. A trip with no matched
event has `delay_seconds` null. Matched events of an ended trip are stored but do not change the row.

## `trip_delay_log` — feed for 005, append-only (LIV-014)

| Column | Type | Notes |
| --- | --- | --- |
| `seq` | bigserial PK | cursor |
| `dated_trip_id` | text | |
| `change` | text | `trip_activated`, `delay_changed`, `trip_ended` |
| `delay_seconds` | integer, nullable | the trip's current delay after the change |
| `ended_reason` | text, nullable | with `trip_ended` |
| `cause_event_id` | uuid, nullable | stop event or message that caused it; null for `silence` |
| `created_at` | timestamptz | |

Index on `(dated_trip_id, seq)`: 005 reads each trip after its own cursor (contracts/delay-feed.md).

Written only when the state or the current delay actually changes, in the same transaction. Every
transaction that writes an entry for a trip first holds that trip's `live_trips` row lock (taken by the
`UPDATE`, by `SELECT ... FOR UPDATE`, or by the insert that creates the row), and only then inserts
into this table, so `seq` is drawn under the lock.

**Lock order** (all transactions, both consumers and the sweeper): first the `vehicle_live` row of the
message's vehicle, if the transaction touches it; then `live_trips` rows in `dated_trip_id` order.
The sweeper touches only `live_trips`. A deadlock that still happens fails the transaction, which is
retried by redelivery.

## `telemetry_anomalies` (LIV-007)

| Column | Type | Notes |
| --- | --- | --- |
| `id` | bigserial PK | |
| `reason` | text | `conflicting_copy`, `identity_mismatch`, `undecodable` |
| `vehicle_id`, `sequence`, `event_id` | nullable | when decodable |
| `payload_sha256` | bytea | of the bytes received |
| `payload_bytes` | integer | size |
| `seen_at` | timestamptz | |

No subject column: `platform::messaging::run_consumer` hands the handler the payload only, and 004
does not change the platform crate. The payload itself is not stored: undecodable bytes may be anything. Telemetry carries no credentials,
and nothing here is logged with keys (constitution V).

Mapping to the spec's "Telemetry anomaly" entity: conflicting copies are here; unknown trips and stops
are recorded on the stop event itself (`unmatched_reason`).

## Notification channel

`pg_notify('live_changes', '{"kind":"vehicle"|"trip","id":"..."}')` inside each changing transaction
(research R7). Payloads stay far below PostgreSQL's 8000-byte limit.
