# HTTP API v1: network and schedules

Types become `contracts::network::*`, with `NETWORK_CONTRACT_VERSION = 1`. All routes are read-only
(NET-019). Identifiers are in [identifiers.md](identifiers.md). This feature publishes no events.

## Access matrix changes

Confirms the 002 rules for the routes this feature implements and adds three public routes. Consumers
are passenger web (009), admin console (010), simulator (003), and core modules 004 and 012.

| Method and path | Access | Status |
| --- | --- | --- |
| `GET /api/v1/lines` | P | existing, body unchanged |
| `GET /api/v1/lines/{id}` | P | implemented here |
| `GET /api/v1/stops` | P | implemented here |
| `GET /api/v1/stops/{id}` | P | **new** |
| `GET /api/v1/trips` | P | implemented here |
| `GET /api/v1/trips/{id}` | P | **new** |
| `GET /api/v1/network/sources` | P | **new** |

`GET /api/v1/trips/{id}/occupancy` stays with 012.

## Routes

| Route | Query | Success (`200`) |
| --- | --- | --- |
| `GET /lines` | none | `[ LineSummary ]` |
| `GET /lines/{id}` | none | `{ id, code, name, color, variants: [ Variant ] }` |
| `GET /stops` | none | `[ StopSummary ]` |
| `GET /stops/{id}` | none | `StopSummary` |
| `GET /trips` | `date` and exactly one of `line`, `stop` | `TripsAnswer` |
| `GET /trips/{id}` | `date` | `TripAnswer` |
| `GET /network/sources` | none | `SourcesAnswer` |

`date` is a service date, `YYYY-MM-DD` (NET-017). Each item of a list is in service: out-of-service
stops, variants and trips are never listed.

## Bodies

```text
Variant      { id, direction: "outbound"|"inbound", origin_stop_id, destination_stop_id,
               stops: [ VariantStop ], shape: [[lon, lat], ...] }
VariantStop  { position, stop_id, name, lat, lon }           # lat, lon: real position in this direction
StopSummary  { id, name, lat, lon, lines: [ line_id ] }      # lat, lon: representative coordinate

TripsAnswer  { service_date, day_type, availability, timetable, trips: [ Trip ] }
TripAnswer   { service_date, day_type, availability, timetable, trip: Trip | null }

availability "service" | "no_service" | "no_timetable"
day_type     "working_day" | "saturday" | "sunday_holiday"
timetable    { kind: "official"|"derived", valid_from } | null

Trip         { planned_trip_id, dated_trip_id, line_id, variant_id, direction,
               timetable_kind: "official"|"derived", stop_times: [ StopTime ] }
StopTime     { position, stop_id, name, expected_local, expected_at,
               arrival_local, arrival_at }                    # arrival_*: 001b

SourcesAnswer { snapshot_date, active_timetable, attributions: [ text ], validation: Validation,
                sources: [ Source ], gaps: [ Gap ], staff_edits: StaffEdits | null }   # staff_edits: 005
StaffEdits    { count, last_edited_at, last_edited_local, note }
Validation    { area: { min_lat, max_lat, min_lon, max_lon }, shape_tolerance_m }
Source        { id, title, source, url, retrieved_on, licence, attribution, prepared_by, method }
Gap           { id, subject, description, handling, source_id }
```

- `expected_local` is RFC 3339 with the Europe/Lisbon offset and the real calendar date.
  `expected_at` is the same instant in UTC (NET-014).
- (001b) `expected_local` and `expected_at` are the departure at the stop: when the trip is due to
  leave it. Where the source publishes no departure, they hold the arrival, recorded as a gap.
- (001b) `arrival_local` and `arrival_at` are the arrival at the stop, in the same formats. Both are
  always present, and both are `null` when no recorded source publishes an arrival there; never one
  without the other, and never filled from the departure. Arrival and departure may fall on
  different calendar dates, because each has its own day offset.
- (001b) A zero offset is written as `Z`, so in winter `expected_local` and `arrival_local` read, for
  example, `2026-11-30T07:20:00Z`. Both are still RFC 3339.
- (005, additive, NED-010) `staff_edits` is `null` until staff first edit the network through the
  005 network editing routes. Then `count` is the number of applied staff edits, `last_edited_at`
  and `last_edited_local` the time of the latest, and `note` the fixed text "Staff have edited the
  network after the snapshot was loaded; the audit log records each change." Lines and timetables
  retired by staff are not listed, and a retired line answers `404` (005 NED-002).
- Times keep seconds, because the NeTEx publishes them. Rounding for display belongs to the consumer.
- In `StopSummary`, `lines` is sorted by line id, ascending, without duplicates.
- `GET /lines` is ordered by `code`. `GET /stops`, `variants`, `sources` and `gaps` are ordered by `id`.
  `attributions` is ordered alphabetically.
- With `line`, trips are ordered by first departure, and `stop_times` has every stop in travel order.
- With `stop`, trips are ordered by elapsed time at that stop (NET-018), and `stop_times` has one item.
  Trips after midnight come last. `timetable.valid_from` is the earliest among the stop's lines, and
  only lines whose `valid_from` has passed contribute trips.
- With `GET /trips/{id}`, `stop_times` has every stop in travel order.
- `timetable_kind` is on every trip, so a derived trip is always labelled (NET-012).
- There is no field marking urban times as simplified or estimated (NET-011).

## Rules for consumers (001b)

From `specs/001b-arrival-departure/contracts/http-api.md` (NET-036, NET-037).

**One arrival time per stop.** Use `arrival_at` when it is not `null`, else `expected_at`. This is the
rule agreed on issue #64.

**Duration.** From stop A to a later stop B of the same trip in one answer:

```text
duration = (B.arrival_at ?? B.expected_at) − A.expected_at
```

A whole trip runs from its first to its last stop. Never combine stop times of two trips. Use the UTC
fields, so a clock change does not add or remove an hour. Instants follow the GTFS rule (local noon
of the service date minus 12 hours, plus the elapsed time, NET-014), so a later stop time of a trip
is never an earlier instant, and on a clock-change date the duration stays the timetable's: on
2026-03-29 a departure at 01:55 and an arrival at 02:05 are 00:55Z and 01:05Z, 10 minutes. On that
date the local times before the change read an hour off the timetable (00:55 for 01:55). Example: A `expected_at` 07:20:00Z, B
`arrival_at` 08:24:00Z and `expected_at` 08:25:00Z → 64 minutes. With B's arrival `null`, the same
trip gives 65 minutes, and the answer still shows the arrival as unknown. There is no duration field.

**Showing an unknown arrival.** The contract marks it with `null` in both `arrival_local` and
`arrival_at`; the wording shown to passengers belongs to 009.

## Availability

| Case | `availability` | `trips` or `trip` |
| --- | --- | --- |
| Trips exist for that service date | `service` | filled |
| A timetable applies, and has no trip for that line or stop | `no_service` | `[]` or `null` |
| `GET /trips/{id}` for a date of another day type | `no_service` | `null` |
| No timetable for the line or the stop's lines | `no_timetable` | `[]` or `null` |
| The timetable has no in-service trip left | `no_timetable` | `[]` or `null` |
| Date before `valid_from` | `no_timetable` | `[]` or `null` |

## Errors (NET-020)

Body is the existing `ApiError` (`error`, `message`).

| Status | `error` | When |
| --- | --- | --- |
| `400` | `invalid_date` | `date` missing or not a real date |
| `400` | `invalid_query` | both or neither of `line` and `stop` |
| `404` | `not_found` | unknown line; unknown or out-of-service stop; unknown trip; a trip of the timetable that is not active in this environment (NET-013) |
| `410` | `trip_out_of_service` | a planned trip of the active timetable that a later snapshot removed |
| `503` | `network_not_loaded` | no snapshot has been loaded yet |
| `503` | `database_unavailable` | the data store cannot be reached (NET-026) |

An empty list is never returned for `503` cases.

## Versioning

Adding optional fields is compatible. Removing or renaming a field, or changing an identifier's
meaning, is a breaking change: it needs a new contract version and review from every owner in
[plan.md](../plan.md).
