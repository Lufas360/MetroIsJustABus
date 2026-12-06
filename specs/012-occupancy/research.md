# Research: Occupancy

Decisions for [plan.md](plan.md). Each one names the spec requirements it serves. Code facts below
were read on `develop` at 18555c9 (2026-12-05).

## R1. Where occupancy lives

**Decision**: a new `occupancy` module in `core-api`, with its tables in the `core` database. No new
service.

**Rationale**: occupancy needs 004's dated trip state (`live_trips`, current vehicle), 001's
schedule (`planned_trips`, `stop_times`), the 002 bus registry (`devices`), the audit sink and, for
FR-31, 007's `validations`, all of them in `core`. The team plan places occupancy in `core-api`
(ownership table, Simão). 004 made the same choice (004 research R1).

**Alternatives considered**: a separate occupancy service. Rejected: it would need copies of trips,
devices and validations, which is more contracts and more consistency problems for no isolation gain.
Isolation inside core comes from a separate consumer (R2), not from a separate process.

## R2. Consumer and identity

**Decision**: a new JetStream durable `core-api-occupancy`, filter `telemetry.v1.passenger_count.>`,
`DeliverPolicy::All`, run with `platform::messaging::run_consumer` like 004's consumers. Each count
is recorded in 004's `telemetry_inbox` with a new kind `passenger_count` (the `kind` CHECK widened),
in the same transaction as its effect, and acknowledged after commit (OCC-005). Conflicting copies,
identity mismatches and undecodable messages go to 004's `telemetry_anomalies`.

**Rationale**:

- 004's `core-api-operational` durable cannot simply take the new subject: `get_or_create_consumer`
  keeps an existing durable's configuration (004 research R2), so its filters are fixed where it is
  deployed.
- A separate durable keeps occupancy failures away from delays and positions (OCC-017, NFR-10): a
  count that keeps failing is redelivered on its own durable and never blocks stop events.
- The 003 identity `(vehicle_id, sequence)` is shared by every telemetry kind. Using the same inbox
  table means a count that reuses the identity of a stop or status event is caught as a conflicting
  copy, which a separate inbox would miss.
- `DeliverPolicy::All` processes the counts retained in the stream once, including those produced
  before 012 was deployed (ASM-05).

**Alternatives considered**: a separate inbox table for counts (misses cross-kind identity
conflicts); widening the operational durable (not possible in place, and it couples failures).

## R3. Deriving occupancy without depending on delivery order

**Decision**: raw counts are stored unchanged in `passenger_counts` and never updated. After each
new count, the transaction locks the `trip_occupancy` row of that `(dated_trip_id, vehicle_id)`,
reads all matched counts of that pair ordered by `(recorded_at, sequence)`, and runs one pure
function, `occupancy::rules::series(counts, capacity)`. The function returns, per count, the count
after that stop and whether it is out of range, plus the summary: raw count, number of flagged
counts, and whether the current count is out of range. The summary is written to
`trip_occupancy`. The staff history route runs the same function on read (OCC-002, OCC-004,
OCC-011).

**Rationale**: the final raw count is a sum, so it never depends on order. The count after each stop
and the flags do depend on order, so they are recomputed from the recorded order every time. A late
count then simply takes its place (OCC-004). A trip has a few dozen counts per bus, so recomputing
is cheap. Because the derived values are never stored on the history rows, history stays
append-only.

**Alternatives considered**: an incremental running total updated per message. Rejected: its flags
would follow delivery order. Storing the count after each stop on each row was also rejected: a late
count would require updating earlier history rows.

**Test consequence**: SC-002's 120 delivery orders of 5 counts are a unit test of `series` plus one
database test that delivers a shuffled order through the handler.

## R4. Matching a count to a trip and stop

**Decision**: reuse 004's `live::matching::lookup_trip` (dated trip id split, active timetable,
retired, service date and day type), then require the stop to be in `stop_times` of the planned
trip, as 004 does. Unmatched reasons: `unknown_trip`, `inactive_timetable`, `retired_trip`,
`no_service`, `unknown_stop`. Match or no match is decided when the count is processed, stored, and
never re-evaluated (OCC-006, like 004 LIV-008). A count does not need the trip to be active in
`live_trips`. It may arrive before 004 activates the trip.

**Rationale**: one definition of "the trip exists today" for delays and occupancy. A stop visited
twice needs no position matching: counts are summed and ordered by time (spec edge case).
`stop_already_recorded` does not apply to counts: two counts at the same stop are both real.

## R5. Capacity per bus and over time

**Decision**: an append-only table `bus_capacity_changes` (bus, capacity, seated, `effective_from`,
changed by). The capacity of bus B at instant t is the latest change of B with
`effective_from <= t`, or 136 with 54 seated when there is none. A trip uses the capacity in effect
at the `recorded_at` of that bus's earliest count on it (OCC-012, owner decision 2026-12-05).
`trip_occupancy` stores that capacity and the `first_recorded_at` it came from.

- A late count recorded before the stored `first_recorded_at` becomes the first count. The capacity
  is looked up again at its time, and the series is recomputed (spec edge case "Late first count").
- A capacity change saved at T recomputes, in the same transaction, the summaries of that bus's
  trips whose `first_recorded_at >= T`. Without this, a bus whose clock runs ahead, up to the 60 s
  the gateway accepts (003), could have stored a count "after" T under the old capacity.
- `effective_from` is `clock_timestamp()` read in the insert, after the exclusive bus lock is held,
  never `now()` (the transaction start). With `now()`, of two concurrent changes the one that waited
  for the lock could get the earlier `effective_from`, and the change committed first would stay in
  effect. Reading the clock after the lock gives the change that commits last the latest
  `effective_from`. This is the 005 pattern (`outbox::enqueue_now`).

**Concurrency**: a count transaction takes `pg_advisory_xact_lock_shared` on a key derived from the
bus id before it reads the capacity. A capacity change takes the exclusive lock on the same key. A
change therefore never commits between a count's capacity read and its summary write.

**Alternatives considered**: a capacity column on `devices`. Rejected: it has no history, so OCC-012
could not be answered for a count delivered late, and it changes 002's table more than needed. The
capacity in effect at processing time, the spec's first wording, was replaced by the owner because
it depends on delivery order.

## R6. Level and current vehicle

**Decision**: a pure function `level(raw, capacity)` clamps raw to `0..=capacity`, then uses integer
arithmetic only: `low` when `5 * c < 2 * capacity`, `full` when `5 * c > 4 * capacity`, otherwise
`medium`. For capacity 136 that gives 0–54, 55–108 and 109–136; for capacity 100 it gives 0–39,
40–80 and 81–100 (OCC-008). A trip's level comes from the `trip_occupancy` row of
`(dated_trip_id, live_trips.vehicle_id)` (OCC-003). No row means unknown.

**Rationale**: integer comparisons have no rounding edge (54.4 and 108.8 for 136). Using 004's
current vehicle follows a replacement bus without any new rule.

## R7. Live push of the level

**Decision**: `LiveTrip` (004 contract) gets an additive field `occupancy_level`:
`"low"|"medium"|"full"|null`, where null means unknown. 004's `LIVE_TRIP_COLUMNS` query joins
`trip_occupancy` on the trip's current vehicle, so `GET /api/v1/live/trips`, the trip detail and the
SSE `snapshot` and `trip` events all carry it. The count transaction sends
`pg_notify('live_changes', {"kind":"trip","id":<dated_trip_id>})`. The hub re-reads the trip and
sends a `trip` event only if the `LiveTrip` differs from what it holds. A count that leaves the
level unchanged therefore sends nothing (OCC-015). 004 already sends a `trip` notification for every
message that names a trip, so a change of current vehicle also refreshes the level.

**Rationale**: no new SSE event name or client logic. 009 already handles `trip` events and applies
whole `LiveTrip` objects, and old clients ignore an unknown field. The exact count and the time are
not in `LiveTrip` (OCC-009).

**Known effect**: the hub re-sends the vehicles of a trip after any `trip` change (004 contract). A
level change therefore also re-sends that trip's vehicle. This is existing, documented behaviour.

**Alternatives considered**: a new `occupancy` SSE event. Rejected: it would need a client change in
009 and a new event in 004's contract for the same information. Including `as_of` in `LiveTrip` was
rejected too: one update per count.

## R8. Passenger route

**Decision**: `GET /api/v1/trips/{id}/occupancy` (existing matrix row, P), where `{id}` is the
**dated** trip id. It answers
`200 { dated_trip_id, active, level, as_of }`. `level` and `as_of` are null when the trip is not
active or has unknown occupancy. A malformed id answers `404 not_found`, and a database failure
answers `503`.

**Rationale**: occupancy belongs to a trip on a date. The dated id is what 009 receives from the live
stream, and a client holding a planned id and a date may build it (001 identifiers contract).
Answering 200 with `active: false` for a well-formed id avoids revealing which trips exist beyond
what 001's public timetable already shows.

**Alternatives considered**: planned id plus a `date` query, like `GET /trips/{id}`. Rejected: a
client holding a dated id from the stream would have to split it, which the 001 contract forbids.

## R9. Staff routes

**Decision**:

| Route | Access | Matrix |
| --- | --- | --- |
| `GET /api/v1/admin/occupancy` | Op | existing row: active trips, exact view (OCC-010) |
| `GET /api/v1/admin/occupancy/trips/{dated_trip_id}` | Op | **new row**: history per bus, active or ended |
| `GET /api/v1/admin/devices/{id}/capacity` | Ad | **new row**: configured capacity and its changes |
| `PUT /api/v1/admin/devices/{id}/capacity` | Ad | **new row**: change it (ASM-03) |
| `GET /api/v1/admin/occupancy/report?date=YYYY-MM-DD[&line=]` | Op | **new row**: FR-31, stretch |

The capacity routes sit under `/admin/devices/{id}` because the bus is a 002 device (`device_id`
equals `vehicle_id`). The report is limited to one service date, optionally one line, so it needs
no paging. The trip history lists every bus that counted on the trip.

**Alternatives considered**: a query parameter on the existing staff route for history. Rejected:
one route with two response shapes. Extending `GET /admin/devices` with capacity was also rejected:
that is Miguel's 002 response, and admins already have the per-bus route.

## R10. Audit of capacity changes

**Decision**: a new `SecurityEventKind::BusCapacityChanged` in `crates/contracts/src/auth.rs`,
subject kind `device` (already allowed by `audit_log`), `before` and `after` as
`{capacity, seated}`. It is written through the existing `SecurityEventSink` in the same
transaction as the change (OCC-014). A refused request writes nothing. A request with the values
already in effect changes nothing and writes no entry.

**Rationale**: the 005 pattern (disruption and network edits) and the 013 reader work unchanged.
Miguel (002/013 owner) is asked to check the new kind in `crates/contracts`; the gate is the one
approving review (H4).

## R11. Lock order and concurrency

**Decision**:

- Count transaction: the shared advisory lock of the bus, then the inbox insert, the
  `passenger_counts` insert, the `trip_occupancy` row (`INSERT ... ON CONFLICT DO NOTHING`, then
  `SELECT ... FOR UPDATE`), the recompute and update, and `pg_notify`.
- Capacity transaction: the exclusive advisory lock of the bus, then the change insert (with
  `effective_from = clock_timestamp()`, R5), the
  affected `trip_occupancy` rows `FOR UPDATE` in `dated_trip_id` order, the recompute, the audit
  entry, and one `pg_notify` per affected trip.
- Neither transaction locks `vehicle_live` or `live_trips`; they only read them, so they never
  interleave with 004's lock order (004 data model).

**Rationale**: blue-green may run two instances on one durable, so two counts of one trip and bus
can be processed concurrently. The row lock serialises them, and the recompute after the lock sees
both. Duplicate copies collide on the inbox primary key, and the second one sees a duplicate (004
`record_inbox`).

## R12. FR-31 attribution (stretch)

**Decision**: computed on read in a `READ ONLY` transaction. Per dated trip:

- **Boardings**: the sum of `boarded` over the matched counts of every bus on the trip.
- **Validated journeys**: 007 validations with `kind IN ('first','transfer')` on a bus B whose
  `occurred_at` falls within B's window on the trip. The window runs from the first to the last
  `recorded_at` of B's matched operational telemetry on that trip (stop events and counts).
- A validation outside every window of its bus is **unattributed**, listed per bus.
- If windows of one bus overlap, which only happens with bad data, the trip whose window starts
  later wins.

The route stays `501` naming FR-31 until 007's `validations` table is on `develop`.

**Rationale**: 007 records the bus, not the trip (QRV-008). Positions are not kept (FR-45), so
permanent stop events and counts are the trip history available. A `READ ONLY` transaction makes
"the report changes neither value" a database guarantee as well as a test.

**Known limits**:

- Validation time is database time, while telemetry time is the bus clock. Skew moves validations
  at a window's edges.
- Boardings during the bus's last stop are counted, but a validation just after the last count
  falls outside the window.
- The report is an indicator, not proof (ASM-09).

## R13. Migration and blue-green

**Decision**: one migration, `0013_occupancy.sql`: the new tables, triggers that refuse `UPDATE`,
`DELETE` and `TRUNCATE` on `passenger_counts` and `bus_capacity_changes` (the audit and validations
pattern), and the widened `telemetry_inbox.kind` CHECK. Everything is additive, so an older instance
running on the same database during a blue-green switch keeps working (ADR 0004).

**Numbering** (owner decision, plan review 2026-12-05): `0011` was given to 007 (#77,
`0011_ticket_validation.sql`) on 4 Dec, so 012 takes `0012`. On 2026-12-05 no remote branch held a
`0012` file. The two migrations touch different tables: 007's alters `devices` and `tickets` and
adds `validations`, while 012's only references `devices (id)`. They can therefore merge in either
order. `platform::run_migrations` (sqlx 0.8, `ignore_missing`) applies a missing lower version even
after a higher one, so a database that ran `0012` first still gets `0011` later.

**Renumbered to `0013`** (owner decision with Miguel, 2026-12-05): #128 (011, passes) also added a
`0012` migration, `0012_passes_renewal.sql`, which keeps that number, so 012's file is
`0013_occupancy.sql`. 011's migration changes `ticket_types`, `orders` and `tickets` and adds
`pass_renewals` and `renewal_attempts`; 012's touches none of them, so the two also merge in either
order, and a database that ran `0013` first still gets `0012` later (`ignore_missing`, above).
The numbering paragraph above is the plan-time decision, kept as history.

## R14. Validation of FR-30 before and after 007

**Decision**: before 007 merges, 012 shows that it adds no input from occupancy to validation. It
writes nothing outside its own tables, `telemetry_inbox`, `telemetry_anomalies` and `audit_log`, and
the append-only triggers keep validations from changing history. SC-005 is reported as **pending**.
After 007 merges, two database tests run:

- a validation on a bus whose trip is full, or above capacity, is accepted;
- the occupancy rows are identical before and after a batch of validations.

`occupancy_e2e.py` also runs the full-bus validation through HTTP when the validation route answers
something other than `501`, and otherwise prints "not verified".

## R15. Testing layout

**Decision**:

- Pure rules (`series`, `level`, capacity lookup, attribution windows) have unit tests in
  `occupancy/rules.rs`.
- Database and HTTP behaviour live in one test binary, `services/core-api/tests/occupancy/`, with
  the modules `counts`, `ordering`, `matching`, `durability`, `staff_http`, `passenger_http`, `hub`,
  `capacity`, `independence` and `report`, all declared in its `main.rs` from the start (T013).
- The access rows are checked in `tests/access_matrix.rs`. `tests/history_visibility.rs` flips
  `/api/v1/admin/occupancy` from pending to checked by itself once the route stops answering `501`.
- Process tests go in `tests/test_services.py`.
- `scripts/occupancy_e2e.py` runs against Compose: counts through the gateway, the level on the live
  stream, a stop and restart of core with a backlog, and FR-30 when 007 is present.
- CI's Rust job has no NATS (004 research R10), so the durable wiring is checked only by the e2e
  script and the Compose job.

The 003 simulator's door fixtures are not needed by these tests. The tests post their own counts,
including the anomaly fixtures that 003's plan leaves to 012.
