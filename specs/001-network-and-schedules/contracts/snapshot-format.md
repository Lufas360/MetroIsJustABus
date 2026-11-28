# Snapshot format, version 2

Internal contract between the offline tool (`scripts/network/`) and the `core-api` loader. It is not
a public interface. The file is `services/core-api/data/network/snapshot.json`, UTF-8 JSON with stable
key and item order, so that diffs are reviewable and the hash is reproducible.

```text
{
  schema_version: 2,                                   # 001b: was 1
  snapshot_date: "YYYY-MM-DD",
  area: { min_lat, max_lat, min_lon, max_lon },
  shape_tolerance_m: 10,
  sources: [ { id, title, source, url, checksum, retrieved_on, licence, attribution,
               prepared_by, method } ],
  gaps: [ { id, subject, description, handling, source_id } ],
  lines: [ { id, code, name, color } ],
  stops: [ { id, name, lat, lon } ],
  variants: [ { id, line_id, direction, shape: [[lon, lat], ...],
                stops: [ { stop_id, lat, lon, relation } ] } ],
  timetables: [ { id, line_id, day_type, kind, valid_from, source_id,
                  trips: [ { id, variant_id, source_ref, times: [ elapsed_seconds, ... ],
                             arrivals: [ elapsed_seconds | null, ... ] } ] } ]   # arrivals: 001b
}
```

- `times` has one value per stop of the variant, in travel order. They are the departures, and stay
  the key the tool uses to recognise a trip whose source number changed (R7).
- (001b) `arrivals` has one value per stop of the variant, parallel to `times`; `null` is an unknown
  arrival. The tool reads `ArrivalTime` with `ArrivalDayOffset`; a passing time with no `ArrivalTime`
  gives `null`; one with no `DepartureTime` takes the arrival as its departure and is recorded as a
  gap; one with neither stops the tool. Where a PDF time replaces a departure, that arrival becomes
  `null`, and a trip from the PDFs only has every arrival `null`, each recorded as a gap. Derived
  trips shift arrivals with their departures. Only version 2 files are accepted.
- `timetables` may be empty (NET-023).
- `lat`, `lon` and `relation` in `variants[].stops`, and `lat` and `lon` in `stops`, are null when the
  sources give no position. The tool warns, and the validator refuses the snapshot (NET-003, NET-004).
- `shape` is empty when no shape could be built (R3). The tool warns, and the validator refuses the
  snapshot.
- A stop, variant or trip absent from the file is treated as removed from service by the load. A line
  cannot be absent, because validation requires exactly the five lines.
- `area` and `shape_tolerance_m` are part of the source record (NET-004, ASM-16).

## Build inputs

| Input | Where | In the repository |
| --- | --- | --- |
| NeTEx zip | path argument; checksum compared with the configuration, and a different file warns and is recorded | No |
| OSM relation JSON | directory argument; versions compared with the configuration, and a different version warns and is recorded | No |
| PDF values | `data/network/pdf-reference/` | Yes (values only) |
| Configuration | `data/network/build-config.json`: relation mapping, service to day type, stop aliases, source metadata, relation versions and gaps (R3) | Yes |
| Previous snapshot | the committed file, to keep identifiers | Yes |

The tool also writes `services/core-api/data/network/SOURCES.md`, the readable source record, from the
same `sources`, `gaps`, `area` and `shape_tolerance_m`. A disagreement between sources never stops the
build: it is resolved by the rules in R3, prints a warning and is recorded in `gaps`. The tool stops
and writes no file only when an input cannot be read, and its message says what failed, why and how
to fix it, without needing knowledge of the code. The tool does not check NET-004: the Rust validator
is the only implementation, and its test of the embedded snapshot in CI is the gate.
