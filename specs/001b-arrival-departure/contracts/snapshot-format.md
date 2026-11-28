# Snapshot format, version 2 (change to 001)

Changes `specs/001-network-and-schedules/contracts/snapshot-format.md`. Internal contract between the
offline tool and the `core-api` loader; not a public interface.

```text
timetables: [ { id, line_id, day_type, kind, valid_from, source_id,
                trips: [ { id, variant_id, source_ref,
                           times:    [ elapsed_seconds, ... ],            # departures, unchanged
                           arrivals: [ elapsed_seconds | null, ... ] } ]  # new
              } ]
schema_version: 2
```

- `arrivals` has one value per stop of the variant, in travel order, like `times`. `null` is an unknown
  arrival. The field is required: a version 2 file without it is refused by the parser.
- `times` keeps its meaning and stays the key the tool uses to recognise a trip whose source number
  changed (001 R7). Arrivals never take part in it.
- `schema_version` 1 files are refused by the validator, with a message to rebuild with the tool of
  this version. The loader and the embedded file always ship together.
- The NeTEx source's `method` states that arrivals come from `ArrivalTime` with `ArrivalDayOffset` and
  that the PDFs are compared with departures only (research R12).
- Gaps added by the rules in research R4 and R5 use the ids in [data-model.md](../data-model.md).

## Build

Same command and inputs as 001 (README, "Network data"). The tool:

1. reads `ArrivalTime` and `ArrivalDayOffset` next to the departure (research R4);
2. stops, with a message naming the trip and stop, on a passing time with neither time;
3. clears the arrival where a PDF time replaces a departure, and for trips from the PDFs only (R5);
4. shifts arrivals with departures in derived trips (R10).

The tool still does not check NET-004; the Rust validator does.
