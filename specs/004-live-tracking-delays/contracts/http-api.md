# HTTP and live-stream contract (004)

Consumers: passenger web 009 (map, delay display), admin console 010 (fleet map). Rust types go in
`crates/contracts/src/api.rs` with serialisation tests; changes there need review by every affected
owner (team plan 1.2). Times are RFC 3339 UTC; display in Europe/Lisbon belongs to the client (NFR-11).

## Access (002 access-matrix rows, reviewed by Miguel)

| Route | Access | Status |
| --- | --- | --- |
| `GET /api/v1/vehicles` | P | already in the matrix; response extended additively |
| `GET /api/v1/live` | P | approved by Miguel on #65 (2026-11-16) |
| `GET /api/v1/live/trips` | P | approved by Miguel on #65 (2026-11-14) |
| `GET /api/v1/live/trips/{dated_trip_id}` | P | approved by Miguel on #65 (2026-11-14) |

No route accepts or returns device credentials (LIV-012).

## `GET /api/v1/vehicles` (extended, backward compatible)

```text
VehicleSnapshot {
  vehicle_id, trip_id: string|null, lat, lon, recorded_at, stale: bool,   // unchanged
  status: "in_service"|"breakdown"|"out_of_service"|null,                // new, optional
  trip_known: bool,                                                      // new, default true
  delay_seconds: integer|null                                            // new, optional
}
```

- `stale` is true when `now - recorded_at > 30 s` (LIV-002); exactly 30 s is false. When `stale` is
  true, `lat`/`lon` are the **last known** position and `recorded_at` is the last-seen time; the client
  shows "position unknown" and must not present the point as current.
- `trip_id`, `trip_known` and `delay_seconds` all refer to the same trip: the vehicle's current
  trip (`vehicle_live.current_trip_id`), set by the vehicle's highest-sequence message that carries a
  trip field, a position or a stop event (data-model `vehicle_live`). `trip_id` is that trip, or null
  when the vehicle names none.
- `trip_known` is false when `trip_id` does not match the active timetable (spec edge case).
- `delay_seconds` is always the current delay of the `trip_id` in the same object, never of another
  trip: signed, negative when early (LIV-018); null when that delay is unknown (LIV-005), when
  `trip_id` is null, or when that trip is not active. With a replacement bus, both vehicles naming
  an active trip show its delay.
- Vehicles that never reported a position are not listed. Order: `vehicle_id` ascending.
- Old clients that ignore the new fields keep working; the three fields deserialise with defaults.

## `GET /api/v1/live/trips`

Active dated trips (LIV-019), ordered by `dated_trip_id`.

```text
LiveTrip {
  dated_trip_id, line_id, vehicle_id,
  delay_seconds: integer|null,          // signed; null = unknown (no matched stop event yet)
  delay_recorded_at: string|null,       // recorded_at of the stop event the delay came from
  activated_at,
  occupancy_level: "low"|"medium"|"full"|null   // level of the current vehicle; null = unknown
}
```

`occupancy_level` was added by 012, see `specs/012-occupancy/contracts/http-api.md`. It is additive:
it deserialises with a default of null, and clients that ignore it keep working.

## `GET /api/v1/live/trips/{dated_trip_id}`

One trip, active or ended, with its observed stop events (LIV-013). `404 not_found` if the trip never
became active.

```text
LiveTripDetail {
  trip: LiveTrip,
  state: "active"|"ended",
  ended_reason: "last_stop"|"vehicle_moved_on"|"silence"|null,
  stop_events: [ ObservedStopEvent ]    // matched only, ordered by stop_position then kind
}
ObservedStopEvent {
  stop_id, stop_position, kind: "arrival"|"departure",
  recorded_at, scheduled_at, delay_seconds
}
```

`scheduled_at` is the time compared with when the event was processed (FR-44); it can differ from
today's `GET /api/v1/trips/{id}` after a schedule change, by design.

## `GET /api/v1/live` — Server-Sent Events (FR-15, LIV-011)

Response `200 text/event-stream`, header `X-Accel-Buffering: no`, a `: keep-alive` comment every
15 seconds, `retry: 3000`. Events (`event:` name, `data:` one JSON object):

| Event | Data | When |
| --- | --- | --- |
| `snapshot` | `{ vehicles: [VehicleSnapshot], trips: [LiveTrip] }` | first message; again after any resync |
| `vehicle` | `VehicleSnapshot` | position, status or trip change; when `stale` turns true without new telemetry; and, for every vehicle whose current trip is that trip, when a trip's delay changes, it becomes active or it ends |
| `trip` | `LiveTrip` | a trip becomes active or its delay changes |
| `trip_ended` | `{ dated_trip_id, ended_reason }` | a trip stops being active |

Rules:

- A map that follows only `vehicle` events stays correct: when a trip's delay changes, or the trip
  becomes active or ends, every vehicle whose current trip is that trip is sent again as `vehicle`
  with its new `delay_seconds`, even without a new position. The `trip` or `trip_ended` event is
  still sent.
- A client replaces its whole state on `snapshot`. No `id:` is sent and `Last-Event-ID` is ignored:
  every reconnect starts with a `snapshot`, so stale state is never presented as live (US3 scenario 5).
- A `vehicle` event with `stale: true` is sent no later than 40 seconds after that vehicle's
  `recorded_at` (SC-002); never at exactly 30 seconds.
- A slow client that falls behind receives a new `snapshot` instead of the missed events.
- At most **50 open streams per client address**. The address is the one the 002 sign-in limiter
  uses (`client_address`: the last `X-Forwarded-For` entry, which passenger-web's nginx sets). A
  51st stream from the same address answers `429 rate_limited` with `Retry-After: 3`, and core logs
  one line with the address. A client over the limit can poll `GET /api/v1/vehicles` instead.
- `503 live_unavailable` with `Retry-After: 3` when the live state is not loaded yet (database not
  reachable since start) or the instance's stream limit (1000) is reached. Browsing routes are not
  affected (LIV-016).

## Errors

The existing error body and codes of the platform apply. New code: `live_unavailable` (503).
`GET /api/v1/live` also uses the existing `rate_limited` (429) for the per-address stream limit.
