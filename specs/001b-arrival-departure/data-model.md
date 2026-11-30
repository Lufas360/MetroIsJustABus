# Data Model: Separate Arrival and Departure Times

Changes to `specs/001-network-and-schedules/data-model.md`. Everything not named here is unchanged.

## Migration `0008_stop_time_arrivals.sql`

Number chosen in [research.md](research.md) R7: `0007` is held by #66 and #77, and the later of the two
to merge renumbers. If `0008` is taken on `main` before 001b merges, 001b renumbers first.

### `stop_times` (changed)

| Column | Type | Rule |
| --- | --- | --- |
| `planned_trip_id`, `position` | text, integer | composite primary key (unchanged) |
| `stop_id` | text | unchanged |
| `elapsed_seconds` | integer | unchanged: the **departure**, since local midnight of the service date; 0 to 129600 |
| `arrival_elapsed_seconds` | integer, **nullable**, new | the arrival, same origin and unit; null when unknown; 0 to 129600 |

New checks:

- `arrival_elapsed_seconds IS NULL OR arrival_elapsed_seconds BETWEEN 0 AND 129600`
- `arrival_elapsed_seconds IS NULL OR arrival_elapsed_seconds <= elapsed_seconds`

The migration only adds the column and its checks. Existing rows keep every value and get
`arrival_elapsed_seconds = NULL` (NET-041). Adding a nullable column with no default does not rewrite
the table in PostgreSQL. No index is added: arrivals are read with their trip and never searched.

The order check against the previous stop's departure spans two rows, so it belongs to the validator
(NET-032), not to the table.

## Stop time (entity)

| Attribute | Meaning | Source | Unknown |
| --- | --- | --- | --- |
| departure | when the trip is due to leave the stop | NeTEx `DepartureTime` + `DepartureDayOffset`; the PDF time where 001 NET-006 makes it prevail; the arrival where the source publishes no departure (NET-030) | never |
| arrival | when the trip is due to reach the stop | NeTEx `ArrivalTime` + `ArrivalDayOffset` | no `ArrivalTime`; the departure was replaced by a PDF time; the trip comes from the PDFs only |

Both are local times of the service date, held as elapsed seconds. Instants follow 001 R10 for each
time separately.

## Validation on load (extends NET-004)

Added to the 001 list, all reported together as before:

| Check | Problem names |
| --- | --- |
| `schema_version` is 2 | the file |
| `arrivals` has one value per variant stop | trip |
| each known arrival is 0 to 129600 | trip, stop id, position |
| arrival₁, departure₁, arrival₂, departure₂, … with unknown arrivals skipped never decreases | trip, stop id, position, and which two times |

## Gaps (extends NET-008)

| Gap id | When | Handling text |
| --- | --- | --- |
| `trip:{ref}:arrival:{position}` | a PDF time replaced the departure at that stop | arrival unknown (NET-031) |
| `trip:{ref}:arrivals` | the trip comes from the PDFs only | every arrival unknown (NET-031) |
| `trip:{ref}:departure:{position}` | the NeTEx passing time has an arrival and no departure | departure takes the arrival (NET-030) |

`{ref}` is the trip's `source_ref`, as in the existing `trip:{ref}:times` gaps. The current data
produces none of these.

## State transitions

Unchanged. A change limited to arrivals is a change of times: the trip keeps its id and its stop
times are replaced (NET-040).
