# Identifier contract (NET-021)

For features 003, 004, 008, 009, 010 and 012. Identifiers are opaque strings. Consumers store and
compare them and MUST NOT parse them, with the single exception of building a dated trip id below.

| Item | Guarantee |
| --- | --- |
| Line, stop, variant, planned trip | Unchanged across reloads of unchanged data |
| Planned trip with only its times changed | Same identifier, new times |
| Planned trip removed by a new snapshot | Identifier stays valid in storage, marked out of service |
| Planned trip that moves to another variant or day type | New identifier; the old one is retired |
| Dated trip | `{planned_trip_id}@{service_date}`, with `service_date` as `YYYY-MM-DD` |

Characters are limited to ASCII letters, digits, `-` and `.`, and `@` in dated trip ids.

## What each consumer should know

- A dated trip belongs to the service date of its table, even after midnight (NET-014). Show the real
  time from `expected_local`.
- `expected_local` is the departure at a stop, and `arrival_local` the arrival, or `null` when no
  source publishes one (001b). Each carries its own calendar date, so the two can differ.
- At 00:20, the next departures may belong to the previous service date. A client showing "next
  departures" MUST ask for both the current and the previous service date.
- History MUST keep the scheduled time it compared against (FR-44). `stop_times` of a planned trip can
  be replaced by a new snapshot.
- A subscription to a retired trip remains a valid reference, and `GET /api/v1/trips/{id}` returns
  `410 trip_out_of_service`. What to tell the passenger belongs to 008 and 009.
- The active timetable is set per environment (NET-013). Official and derived trips have different
  identifiers, so changing the setting changes which trips exist for consumers. A trip of the
  timetable that is not active answers `404` on `GET /api/v1/trips/{id}`.
