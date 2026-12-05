# Existing HTTP v1 network and schedule contracts

Sources: [001 read API](../../001-network-and-schedules/contracts/http-api.md), [identifiers](../../001-network-and-schedules/contracts/identifiers.md), [001b times](../../001b-arrival-departure/contracts/http-api.md), [005 staff API](../../005-disruptions/contracts/network-editing.md), [#93](https://github.com/Lufas360/MetroIsJustABus/pull/93), [route table](../../../services/core-api/src/access.rs), [staff handlers](../../../services/core-api/src/network/handlers.rs), [validation/transactions](../../../services/core-api/src/network/edit.rs), [public queries](../../../services/core-api/src/network/query.rs), [DTOs](../../../crates/contracts/src/network_edit.rs).

## Existing detail and public lookup boundaries

The merged 005 API provided staff detail and mutations. The 010c producer adds staff collection GETs for all five kinds. Public line and stop lists expose in-service records. Public line detail includes its in-service variants. Public trips require a line or stop and a service date, use the active timetable kind, and return `planned_trip_id` for staff identity plus a date-specific ID for passenger use. Their timetable summary omits the timetable ID. Staff trip detail returns `timetable_id`. These public boundaries explain why 010c requires the separate [staff search contract](staff-search-proposal.md) for all five kinds in the first release.

Staff detail opens known IDs, including retained retired items, and remains the authoritative source for versions, editable values and service state when opening a search result or resolving `used_by`. Use `GET /api/v1/network/sources` for source attributions where presenting network data. [Producer dependency and join point](../backend-dependency.md).

## Staff detail and mutations

`/api/v1/admin/{kind}` where kind is `lines|stops|variants|timetables|trips`. Operator and admin sessions (both), `401` for absent/invalid session, `403` for valid passenger/device credentials. The removed `/admin/schedules` route is outside the API.

| Method | Input | Success |
| --- | --- | --- |
| GET `/{id}` | Known ID, including retired | `200 Item` |
| POST collection | `{id, ...values}` | `201 Item`, `200` if same staff ID and values already exist |
| PUT `/{id}` | `{...values, expected_version}` | `200 Item` (including same values before version check) |
| POST `/{id}/retire` | `{expected_version}` | `200 Item` (including already retired before version check) |

`Item = {id, ...values, origin: "staff"|"snapshot", in_service, version}`. Create IDs permit 1–64 ASCII letters, digits, hyphens or dots. IDs cannot be reused. Values are flat.

| Kind | Values |
| --- | --- |
| Line | `code, name, color` |
| Stop | `name, lat, lon` (representative) |
| Variant | `line_id, direction: outbound/inbound, stops: [{stop_id,lat,lon}], shape: [[lon,lat],...]`; ordered stops, at least two |
| Timetable | `line_id, day_type: working_day/saturday/sunday_holiday, kind: official/derived, valid_from: YYYY-MM-DD` |
| Trip | `timetable_id, variant_id, stop_times: [{position,departure_local_time,arrival_local_time}]`; one per variant position 1..n. Arrival nullable. |

Timing fields are elapsed `HH:MM:SS` (00:00:00 through 36:00:00), including hours above 23, without browser timezone conversion. Departures required, arrival at or before departure and known times nondecreasing. Date-based public projections use 001/001b. Keep official and derived visibly distinct. Server validates prospective network, including positions, shapes/coordinates, references, timetable uniqueness and identity, and line code uniqueness (including retired lines). Preserve snapshot variant's imported positions/stop set per validator. Changes requiring new stop/position geometry use a new staff variant and new trip identities, with explicit review of each step. Staff variants can change under validator rules, including effect on existing in-service trips at matching positions. Trip cannot change timetable or variant. A timetable with any trip, even retired, cannot change its line/day type/kind.

- `404 not_found` for unknown detail, `409 already_exists` for incompatible create ID, `409 version_conflict` with `current`, `409 in_use` with `used_by: [{kind,id}]`, `422 invalid_request` for malformed/invalid body or forbidden edit, `422 validation_failed` with `problems: [{failed,why,how_to_fix}]`, `503 database_unavailable` or `network_not_loaded` where applicable (oversized JSON can be `413`). Preserve structured data. Refetch on conflict, compare with draft and require explicit resubmission using the reviewed version. Distinguish outage/no dataset from empty discovery and unknown IDs.
- Retire is final, retains identity/history, and excludes record from passenger reads. In-service dependencies: line ← variants/timetables, stop ← variants, variant/timetable ← trips. No cascade. Use `used_by` to navigate and resolve real dependencies first. Plan each call separately and reconcile partial progress after any failed replacement sequence. Public retired lines produce `404`; trips in the active timetable can return `410 trip_out_of_service`. Prior observed times and delays remain preserved.
- After timeout, read staff detail by the same kind/ID first. Same staff ID and values can replay create with no new write, even if the record is now retired. Use returned service state. If missing and the read succeeded, a user can retry with the same ID and payload. After ambiguous edit or retire, compare values and service state. Never auto-replay writes or overwrite newer values. Match successful responses and reload dependent lists. The server serializes edits under network load lock and audits actual changes in the same transaction. No browser event producer.
