# HTTP and live-stream contract (012)

Consumers: passenger web 009d (occupancy label), admin console 010 (occupancy dashboard, bus
capacity). Rust types go in `crates/contracts/src/api.rs` with serialisation tests. Changes there
need review by every affected owner (team plan 1.2). Times are RFC 3339 UTC; display in
Europe/Lisbon belongs to the client (NFR-11).

## Access (002 access-matrix rows)

| Route | Access | Status |
| --- | --- | --- |
| `GET /api/v1/trips/{id}/occupancy` | P | in the matrix ("012, coarse label only"); `{id}` is a dated trip id |
| `GET /api/v1/admin/occupancy` | Op | in the matrix ("012, FR-29 exact view") |
| `GET /api/v1/admin/occupancy/trips/{dated_trip_id}` | Op | **new** (OCC-019) |
| `GET /api/v1/admin/devices/{id}/capacity` | Ad | **new** (OCC-019) |
| `PUT /api/v1/admin/devices/{id}/capacity` | Ad | **new** (OCC-019, ASM-03) |
| `GET /api/v1/admin/occupancy/report` | Op | **new** (OCC-019); `501` naming FR-31 until 007 is on `develop` |

The new rows are approved with the Plan gate's one approving review (team plan H4, owner decision
2026-12-05); Miguel, the 002 contract owner, is asked to check them, and his own approval is not
required. Nothing merges before that review. Refusals follow the matrix: `401` without a valid
session, and `403` for a session or device of the wrong kind.

## Level

```text
OccupancyLevel = "low" | "medium" | "full"
```

The level is computed from the raw count clamped to `0..capacity`: `low` below 40% of capacity,
`medium` from 40% to 80% inclusive, `full` above 80%. The comparisons use integers (research R6):
for capacity 136, `low` is 0–54, `medium` 55–108 and `full` 109–136. Wherever a level can be
unknown, the field is `null`.

## Passenger-facing data (OCC-009)

No passenger-facing answer or live event contains a count, a capacity, seated places or an anomaly
flag.

### `GET /api/v1/trips/{id}/occupancy`

```text
TripOccupancy {
  dated_trip_id,
  active: bool,                       // the trip is active in 004's sense (LIV-019)
  level: OccupancyLevel|null,         // null when not active, or active with unknown occupancy
  as_of: string|null                  // recorded_at of the latest count of the current vehicle; null with level
}
```

- `404 not_found` when `{id}` is not a well-formed dated trip id (001 identifiers).
- A well-formed id of a trip that is not active answers `200` with `active: false`, `level: null`.
- `503 occupancy_unavailable` with `Retry-After: 3` when the database cannot be read. A level is
  never invented.

### Live data: `LiveTrip` extended (004 contract, backward compatible)

```text
LiveTrip {
  dated_trip_id, line_id, vehicle_id, delay_seconds, delay_recorded_at, activated_at,   // unchanged
  occupancy_level: OccupancyLevel|null                                                  // new
}
```

- The field appears wherever `LiveTrip` does: `GET /api/v1/live/trips`, the `trip` field of
  `GET /api/v1/live/trips/{dated_trip_id}`, and the SSE `snapshot` and `trip` events.
- It is the level of the trip's current vehicle (`LiveTrip.vehicle_id`). It is null when that
  vehicle has no matched count on the trip.
- A `trip` event is sent when the level becomes known or changes, as for a delay change. A count
  that leaves the level unchanged sends no event (OCC-015).
- Clients that ignore the field keep working. The field deserialises with a default of null.

## Staff data (OCC-010, OCC-011)

### `GET /api/v1/admin/occupancy`

All active trips (004's `live_trips` with state `active`), ordered by `dated_trip_id`:

```text
[ StaffTripOccupancy {
    dated_trip_id, line_id, vehicle_id,             // vehicle_id: the trip's current vehicle
    raw_count: integer|null,                        // null = unknown (no count of that vehicle yet)
    capacity: integer|null, seated: integer|null,   // used by the trip (OCC-012); null with raw_count
    level: OccupancyLevel|null,
    out_of_range: bool,                             // raw_count < 0 or > capacity
    flagged_counts: integer,                        // of the current vehicle on this trip
    last_recorded_at: string|null
} ]
```

### `GET /api/v1/admin/occupancy/trips/{dated_trip_id}`

Any trip with at least one stored count, matched or not, whether active or ended:

```text
StaffTripHistory {
  dated_trip_id,
  active: bool,
  current_vehicle_id: string|null,                 // null when the trip never became active
  buses: [ BusOnTrip {                             // ordered by first_recorded_at
      vehicle_id, capacity, seated, first_recorded_at,
      raw_count, level, out_of_range, flagged_counts,
      counts: [ CountRow {                         // recorded order: recorded_at, then sequence
          stop_id, boarded, alighted, count_after, flagged, recorded_at, sequence
      } ]
  } ],
  unmatched: [ { vehicle_id, stop_id, boarded, alighted, recorded_at, sequence, reason } ]
}
```

`404 not_found` when no count was ever stored for the id.

## Bus capacity (OCC-012..OCC-014)

### `GET /api/v1/admin/devices/{id}/capacity`

```text
BusCapacity {
  device_id, capacity, seated,
  default: bool,                                   // true when no change was ever saved (136 / 54)
  changes: [ { capacity, seated, effective_from, changed_by } ]   // newest first
}
```

`404 not_found` when `{id}` is not a registered device of type bus. A disabled bus is a registered
bus: it is read and changed like any other (owner decision 2026-12-05). `503 database_unavailable`
when the database cannot be read.

### `PUT /api/v1/admin/devices/{id}/capacity`

The body is `{ "capacity": integer, "seated": integer }`. On success it answers `200` with
`BusCapacity`.

| Case | Answer | Stored | Audit |
| --- | --- | --- | --- |
| `capacity >= 1`, `0 <= seated <= capacity`, values differ from those in effect | `200` | new change, effective from `clock_timestamp()` after the bus lock (research R5) | one `bus_capacity_changed` entry, same transaction |
| same values as those in effect | `200` | nothing | none |
| `capacity < 1`, `seated < 0`, `seated > capacity`, missing or non-integer field | `422 invalid_request` | nothing | none |
| unknown device, or a validator | `404 not_found` | nothing | none |
| database unavailable, or the audit entry cannot be stored | `503 database_unavailable` | nothing | none |

The `503` answer fails closed, as 002's device routes do (013 AUD-004): a change is never saved
without its audit entry.

A change applies to trips whose bus's first count on them is recorded at or after its
`effective_from`. Trips already in that position are recomputed in the same transaction
(research R5).

### The capacity in 002's device item

Owner decision (2026-12-05, Luís's suggestion on #112): `DeviceItem`, the item of
`GET /api/v1/admin/devices` and the `201` of `POST /api/v1/admin/devices`, gains two optional
fields, `capacity` and `seated`. A bus item carries the values in effect, 136 and 54 when no change
was saved. A validator item omits both, as a bus item omits `bus_id`. They are read-only there:
capacity changes only through the `PUT` above. The fields are additive, so 002's
`AUTH_CONTRACT_VERSION` does not change. Miguel, the 002 owner, reviews this part.

## Fare-evasion indicator (OCC-018, stretch)

### `GET /api/v1/admin/occupancy/report?date=YYYY-MM-DD[&line=<line_id>]`

```text
OccupancyReport {
  service_date, line_id: string|null,
  trips: [ { dated_trip_id, line_id, boardings, validated_journeys, difference } ],  // difference = boardings - validated_journeys
  unattributed: [ { bus_id, validations } ]
}
```

- `validated_journeys` counts 007 validations of kind `first` or `transfer` attributed to the trip
  (research R12). Rescans and rejections are not journeys.
- The report is read in a read-only transaction and changes nothing.
- `422 invalid_request` when `date` is missing or malformed.
- The route answers `501` naming FR-31 until 007's `validations` table is on `develop`.

## Errors

The platform's existing error body and codes apply. There is one new code:
`occupancy_unavailable` (503).
