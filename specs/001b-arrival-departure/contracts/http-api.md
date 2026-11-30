# HTTP API v1: arrival and departure (change to 001)

Changes `specs/001-network-and-schedules/contracts/http-api.md`. `NETWORK_CONTRACT_VERSION` stays 1.
Routes, queries, access, availability, errors and identifiers are unchanged.

## `StopTime`

```text
StopTime { position, stop_id, name,
           expected_local, expected_at,          # departure, unchanged
           arrival_local, arrival_at }            # new: arrival, or both null
```

| Field | Type | Meaning |
| --- | --- | --- |
| `expected_local` | RFC 3339, Europe/Lisbon offset, real calendar date | **departure** at this stop: when the trip is due to leave it. Where the source publishes no departure, it is the arrival (001b NET-030, recorded as a gap) |
| `expected_at` | RFC 3339, UTC | the same instant as `expected_local` |
| `arrival_local` | RFC 3339, Europe/Lisbon offset, real calendar date, or `null` | **arrival** at this stop: when the trip is due to reach it |
| `arrival_at` | RFC 3339, UTC, or `null` | the same instant as `arrival_local` |

- `arrival_local` and `arrival_at` are always present. Both are `null` when no recorded source publishes
  an arrival there, and never one without the other. A `null` arrival is never filled from the
  departure by the producer.
- Arrival and departure may fall on different calendar dates, because each has its own day offset.
- Times keep seconds, as for `expected_*`.
- The fields appear in every `stop_times` item: `GET /trips?line=`, `GET /trips?stop=` (one item per
  trip) and `GET /trips/{id}`.
- Ordering is unchanged and uses `expected_*`: by first departure with `line`, by the departure at the
  stop with `stop`.

## Rules for consumers

**One arrival time per stop.** Use `arrival_at` when it is not `null`, else `expected_at`. This is the
rule agreed on issue #64, and equals `destinationTime` in `web/src/api/stopTimes.ts`.

**Duration.** From stop A to a later stop B of the same trip in one answer:

```text
duration = (B.arrival_at ?? B.expected_at) − A.expected_at
```

A whole trip runs from its first to its last stop. Never combine stop times of two trips. Use the UTC
fields, so a clock change does not add or remove an hour. Arrivals and departures follow the 001
GTFS rule (local noon of the service date minus 12 hours, plus the elapsed time, NET-014,
NET-033), so B's arrival is never an earlier instant than A's departure, and the duration across a
clock change is the timetable's: on 2026-03-29 a departure at 01:55 at A and an arrival at 02:05 at
B give 00:55Z and 01:05Z, 10 minutes. On that date the local times before the change read an hour
off the timetable (00:55 for 01:55). Example: A `expected_at` 07:20:00Z, B
`arrival_at` 08:24:00Z and `expected_at` 08:25:00Z → 64 minutes. With B's arrival `null`, the same
trip gives 65 minutes, and the answer still shows the arrival as unknown. There is no duration field.

**Showing an unknown arrival.** The contract marks it with `null`; the wording shown to passengers
belongs to 009.

## Example

A trip whose last stop has an arrival before its departure, and a first stop with no arrival:

```json
"stop_times": [
  { "position": 1, "stop_id": "coimbra-b", "name": "Coimbra B",
    "expected_local": "2026-11-29T07:20:00Z", "expected_at": "2026-11-29T07:20:00Z",
    "arrival_local": null, "arrival_at": null },
  { "position": 2, "stop_id": "serpins", "name": "Serpins",
    "expected_local": "2026-11-29T08:25:00Z", "expected_at": "2026-11-29T08:25:00Z",
    "arrival_local": "2026-11-29T08:24:00Z", "arrival_at": "2026-11-29T08:24:00Z" }
]
```

The values are illustrative. In the current snapshot every arrival equals its departure. In winter
Lisbon is at UTC, and a zero offset is written as `Z`, so `*_local` and `*_at` read the same; in
summer `*_local` carries `+01:00`.

## Compatibility

| Consumer | Effect |
| --- | --- |
| Reads JSON and ignores unknown fields (009 web, scripts) | none; 009's types already declare both fields as optional |
| Deserialises with `contracts::network` (003 simulator) | none; the new fields default to `null` when absent |
| Builds `StopTime` with a Rust struct literal | must add `arrival_local: None, arrival_at: None`; on `main` only `core-api` and the contract tests, changed here; on #56 and #59, the simulator test |
| Reads `stop_times.elapsed_seconds` in `core-api` (004) | none; the column keeps its name and stays the departure |

## Contract tests added (`crates/contracts/tests/network_contract.rs`)

- A `StopTime` with no arrival serialises both fields as `null`, not absent.
- A `StopTime` with an arrival round-trips, and `arrival_local` keeps its offset.
- A `StopTime` JSON without the two fields deserialises with both `None`.
- `NETWORK_CONTRACT_VERSION` is still 1.
