# Network editing HTTP API (core-api, version 1)

Requirements: FR-36, FR-41, FR-44; NED-001 to NED-010. Same error body, time formats and versioning
rule as [http-api.md](http-api.md). The 001 consultation contract
(`specs/001-network-and-schedules/contracts/http-api.md`) changes only additively (NED-007).

## Access (002 access matrix rows)

`{kind}` is one of `lines`, `stops`, `variants`, `timetables`, `trips`. Every row is `Op`.

| Method and path | Matrix |
| --- | --- |
| `POST /api/v1/admin/lines` | existing row (scaffold `501` today) |
| `POST /api/v1/admin/{stops,variants,timetables,trips}` | **new** |
| `GET /api/v1/admin/{kind}/{id}` | **new** |
| `PUT /api/v1/admin/{kind}/{id}` | **new** |
| `POST /api/v1/admin/{kind}/{id}/retire` | **new** |
| `POST /api/v1/admin/schedules` | **removed**: replaced by the `trips` and `timetables` routes (research R13) |

The table in `services/core-api/src/access.rs` lists each path explicitly (19 new rows here, 4 more
in [http-api.md](http-api.md)); all need Miguel's review before the Plan gate (DIS-022).

## Bodies

Each body holds the item's editable values. Staff choose IDs under the 001 identifier rules
(NED-007). Creation rejects the complete IDs `.` and `..` with `422 invalid_request` because
clients normalize these URL path segments. An ID such as `linha.1` is valid.

```text
LineInput       { id, code, name, color }
StopInput       { id, name, lat, lon }
VariantInput    { id, line_id, direction: "outbound"|"inbound",
                  stops: [{ stop_id, lat, lon }] (ordered, >= 2), shape: [[lon, lat], ...] }
TimetableInput  { id, line_id, day_type: "working_day"|"saturday"|"sunday_holiday",
                  kind: "official"|"derived", valid_from }
TripInput       { id, timetable_id, variant_id,
                  stop_times: [{ position, departure_local_time, arrival_local_time|null }] }
                  # times as "HH:MM:SS" elapsed from the service date's midnight, 00:00:00 to 36:00:00
                  # (the 001 storage limit, elapsed_seconds 0..129600)

Item            Input + { origin: "snapshot"|"staff", in_service, version }
Edit            Input (without id) + { expected_version }
Problem         { failed, why, how_to_fix }                   # the 001 load's problem shape
```

- Times follow 001 (NET-014) and 001b (NET-029 to NET-033): a departure at every stop, an arrival or
  `null`, an arrival never after its departure, both never decreasing along the trip.
- A variant's stop positions (`lat`, `lon`) are the stop's position in that direction (NET-003).
  A position entered by staff has no OpenStreetMap relation, so it is accepted only in a variant
  created by staff; a variant loaded from the snapshot keeps the positions it was loaded with
  (owner decision 2026-11-30). To serve other stops or positions, create a new variant, move the
  trips to it as new trips, and retire the old ones.
- A trip's `stop_times` list positions 1 to n in order; a malformed time or position order is
  `422 invalid_request`, a time after 36:00:00 is `422 validation_failed`.

## Routes

### `POST /api/v1/admin/{kind}` (create)

| Status | `error` | When |
| --- | --- | --- |
| `201` | | created with `origin = staff`, `version = 1`; body `Item` |
| `200` | | an item with this id exists, created by staff, with identical values: nothing written |
| `409` | `already_exists` | an item with this id exists (in service or retired) with other values |
| `422` | `validation_failed` | the network after the change fails a 001 or 001b check; body `{ error, message, problems: [Problem] }` |
| `422` | `invalid_request` | malformed body or identifier |
| `503` | `database_unavailable` | |

### `GET /api/v1/admin/{kind}/{id}`

`200` with `Item`, in service or retired; `404 not_found` otherwise.

### `PUT /api/v1/admin/{kind}/{id}` (edit)

Overwrites the stored values (FR-44, NED-005); `version` increases by one.

| Status | `error` | When |
| --- | --- | --- |
| `200` | | applied, or values equal to the stored ones (nothing written) |
| `404` | `not_found` | unknown id |
| `409` | `version_conflict` | `expected_version` differs; body carries the current `Item` |
| `422` | `validation_failed`, `invalid_request` | as for create |
| `422` | `invalid_request` | the item is retired; a trip's `timetable_id` or `variant_id` changes; a timetable with trips changes its line, day type or kind (each would change a trip's identity, NET-021) |
| `503` | `database_unavailable` | |

Values equal to the stored ones answer `200` before `expected_version` is compared, so a repeated
request answers as the first did (NED-008).

### `POST /api/v1/admin/{kind}/{id}/retire`

Body `{ expected_version }`. Marks the item out of service, hidden from passengers, kept with its id
(NED-002). Retiring a retired item answers `200` with nothing written.

| Status | `error` | When |
| --- | --- | --- |
| `200` | | retired |
| `409` | `in_use` | in-service items use it (a stop by a variant, a variant by a trip, a line by a variant or a timetable, a timetable by a trip); body `{ error, message, used_by: [{ kind, id }] }` (NED-004) |
| `409` | `version_conflict` | as for edit |
| `404`, `503` | | as for edit |

## Rules

- **Validation** (NED-003, research R11): every create, edit and retire runs the 001 validator over
  the stored network with the change applied. NET-001 and "all five lines are present" are not
  applied to staff edits (Clarifications 2026-11-29); every other check is.
- **All or nothing** (NED-008): one transaction per request, holding the network load lock; readers
  see the whole change or none.
- **Audit** (NED-006, research R8): one `network_item_created`, `network_item_edited` or
  `network_item_retired` entry per applied change, with a summary pointing to the full values in
  `network_edits`. Refused or no-op requests write nothing.
- **Snapshot loads** (NED-009, research R12): a new snapshot overwrites the items it contains, keeps
  items created by staff, and is refused if it would retire an item an in-service staff item uses,
  or put in service a timetable for a line, day type and kind an in-service staff timetable now
  holds (owner decision 2026-11-30); each problem names both items. The network after the load,
  staff items included, must also pass the staff-edit rules. Loading the same snapshot again
  changes nothing.
- **Source record**: timetables created by staff name the source record `staff-edits`, created by
  the first one, so the source list changes only once a staff timetable exists.
- **Effects on other features**: stored stop events and delays keep their scheduled times (FR-44);
  004 compares later stop events with the new times. Retired trips answer `410 trip_out_of_service`
  as in 001; a retired line answers `404` and is not listed.

## Additive change to the 001 contract (NED-010)

`GET /api/v1/network/sources` gains:

```text
staff_edits     { count, last_edited_at, last_edited_local, note } | null
```

`note` is fixed English text: `Staff have edited the network after the snapshot was loaded; the
audit log records each change.` `null` until the first staff edit.
