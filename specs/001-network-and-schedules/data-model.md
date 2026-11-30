# Data model: Network and Schedules

PostgreSQL, `core` database, new migration `0004_network_schedules.sql`. Applied migrations are not
edited. Decisions are in [research.md](research.md). Identifier forms are in
[contracts/identifiers.md](contracts/identifiers.md).

## Changes to existing tables

| Table | Change |
| --- | --- |
| `lines` | No new columns. Colours are replaced by the snapshot load |
| `stops` | Add `in_service BOOLEAN NOT NULL DEFAULT true`. `lat` and `lon` hold the representative coordinate |
| `line_stops`, `line_shapes` | Dropped (R16) |

## New tables

### `network_snapshot`

One row at most: what is currently loaded.

| Column | Type | Rule |
| --- | --- | --- |
| `singleton` | boolean, primary key | always `true` |
| `content_sha256` | text | hash of the embedded file; equal hash means no-op |
| `schema_version` | integer | snapshot format version |
| `snapshot_date` | date | date of the data (A-01) |
| `area` | JSONB | `{min_lat, max_lat, min_lon, max_lon}`; part of the source record (NET-004, ASM-16) |
| `shape_tolerance_m` | integer | part of the source record (NET-004, ASM-16) |
| `loaded_at` | timestamptz | UTC |

### `source_records`

| Column | Type | Rule |
| --- | --- | --- |
| `id` | text, primary key | for example `osm-network`, `netex-metro-mondego` |
| `title`, `source` | text | identification of the dataset |
| `url`, `checksum` | text, nullable | |
| `retrieved_on` | date | snapshot or retrieval date |
| `licence` | text | as stated, or `not stated` (NET-007) |
| `attribution` | text, nullable | required for display when the licence needs it |
| `prepared_by` | text | |
| `method` | text, nullable | required for derived data and for choices such as R5 |

### `data_gaps`

| Column | Type | Rule |
| --- | --- | --- |
| `id` | text, primary key | |
| `subject` | text | for example `stop:alto-de-sao-joao` |
| `description`, `handling` | text | what is missing or disputed, and what was done |
| `source_record_id` | text | references `source_records` |

### `route_variants`

| Column | Type | Rule |
| --- | --- | --- |
| `id` | text, primary key | stable (NET-021) |
| `line_id` | text | references `lines` |
| `direction` | text | `outbound` or `inbound`, as the NeTEx states |
| `origin_stop_id`, `destination_stop_id` | text | reference `stops` |
| `shape` | JSONB | GeoJSON-order `[[lon, lat], ...]` |
| `in_service` | boolean | false when absent from the current snapshot |

### `variant_stops`

| Column | Type | Rule |
| --- | --- | --- |
| `variant_id`, `position` | text, integer | composite primary key; positions start at 1 with no gaps |
| `stop_id` | text | references `stops` |
| `lat`, `lon` | double precision | real position in this variant's direction (NET-003) |
| `position_relation` | bigint | OSM relation the position came from, which differs from the variant's own when borrowed |

### `timetables`

| Column | Type | Rule |
| --- | --- | --- |
| `id` | text, primary key | line, day type and kind |
| `line_id` | text | references `lines` |
| `day_type` | text | `working_day`, `saturday`, `sunday_holiday` |
| `kind` | text | `official` or `derived` |
| `valid_from` | date | from the PDFs (NET-028) |
| `source_record_id` | text | references `source_records` |

Unique on `(line_id, day_type, kind)`. A timetable with no in-service trip counts as absent, and
consultation answers `no_timetable`.

### `planned_trips`

| Column | Type | Rule |
| --- | --- | --- |
| `id` | text, primary key | stable (NET-021) |
| `timetable_id` | text | references `timetables` |
| `variant_id` | text | references `route_variants` |
| `source_ref` | text, nullable | NeTEx `gtfs:trip_id`, or `p` and the PDF table position for a trip only in the PDFs; null for inserted derived trips |
| `in_service` | boolean | false when absent from the current snapshot |

Index on `(timetable_id) WHERE in_service`.

### `stop_times`

| Column | Type | Rule |
| --- | --- | --- |
| `planned_trip_id`, `position` | text, integer | composite primary key |
| `stop_id` | text | references `stops`; duplicated from the variant for stop queries |
| `elapsed_seconds` | integer | the departure, since local midnight of the service date; 0 to 129600 |
| `arrival_elapsed_seconds` | integer, nullable | (001b, migration `0008`) the arrival, same origin and unit; null when unknown; checks: null or 0 to 129600, and null or not after `elapsed_seconds` |

Index on `(stop_id, planned_trip_id)`.

(001b) The order of a trip's times (arrival, departure, arrival, departure, ..., unknown arrivals
skipped) spans rows, so the validator checks it, not the table. Arrival gaps use the ids
`trip:{ref}:arrival:{position}` (a PDF time replaced the departure), `trip:{ref}:arrivals` (a trip from
the PDFs only) and `trip:{ref}:departure:{position}` (the NeTEx publishes no departure).

## Not stored

| Item | Why |
| --- | --- |
| Dated trips | Computed as planned trip plus service date (NET-021). 004 stores what it needs |
| Holiday calendar | Computed for any year (R11) |
| Alto de São João | Only a `data_gaps` row: no OSM coordinate, part of no variant (ASM-20) |

## State transitions

Applies to `planned_trips`, `route_variants` and `stops`, and is set only by a snapshot load.

```text
in service --absent from the new snapshot--> out of service (row and identifier kept)
out of service --present in a later snapshot--> in service
```

A trip whose only change is its times stays in service with the same identifier, and its `stop_times`
are replaced (FR-44). Rows are never deleted by a load, because subscriptions and history may use them
(FR-32, FR-45).

## Validation on load (NET-004)

The whole snapshot is refused, with a report naming every problem, unless:

- Exactly the five lines are present.
- Every variant has at least two stops, with positions gap-free from 1.
- Every variant has a shape with at least two points.
- Every coordinate is valid and inside the snapshot's area.
- Every stop position in a variant is within the snapshot's tolerance of that variant's shape, and
  stops occur in strictly increasing order along the shape.
- Every variant stop has a position. A missing one refuses the snapshot (NET-003).
- Every trip follows an existing variant and has one time per variant stop.
- Times never decrease along a trip, counted in elapsed seconds.
- Each timetable has a valid-from date and an existing source record.
- Every source record has a source, date, licence and author, and a method where required.

Timetables may be absent, so geometry can be delivered first (NET-023).

The Rust validator is the only implementation of these rules (R2). Each problem says what failed, why
and how to fix it, without needing knowledge of the code. Its test of the embedded snapshot in CI is
the gate.

## Day type of a date

Evaluated on the local date, in this order: national holiday gives `sunday_holiday`; Sunday gives
`sunday_holiday`; Saturday gives `saturday`; anything else gives `working_day`.
