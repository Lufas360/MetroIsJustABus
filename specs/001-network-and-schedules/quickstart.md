# Quickstart: validating 001

Run after implementation. None of this has been run yet. Results go in `docs/evidence/ai-log.csv` as
real output, not expectations. The stack can load only the embedded snapshot, so scenarios 3, 7, 8 and
9 run through their `#[sqlx::test]` tests, and the others on the Compose stack.

## Prerequisites

- Compose stack from the README: `docker compose up --build -d --wait`. `$CORE` is
  `http://127.0.0.1:8080`.
- Bodies and answer states are in [contracts/http-api.md](contracts/http-api.md). Validation rules are
  in [data-model.md](data-model.md).
- For scenario 1 only: the NeTEx zip and the OSM relation files, outside the repository.

## Scenarios

1. **Snapshot build** (NET-005, NET-006). Run the tool with the same archived raw inputs. Expect the
   committed `snapshot.json` reproduced byte for byte, and `SOURCES.md` listing each difference from
   the spec's table. A fixture with a source disagreement prints a warning, records it and still
   writes the files. An input that cannot be read stops the tool, writes no file, and the message
   says what failed, why and how to fix it.
2. **Network** (Stories 1 and 2, SC-001). `GET $CORE/api/v1/lines`: five lines. `GET .../lines/S1`:
   six variants, each with ordered stops and a shape. `GET .../stops`: 36 stops, with no Alto de São
   João and each stop once. `GET .../stops/portagem`: all lines serving it. An unknown id: `404`.
3. **Geometry first** (NET-023). Load a snapshot with no timetables: shapes and stops are served, and
   `GET .../trips?line=S1&date=2026-11-10` answers `no_timetable`.
4. **Day types** (Story 3, SC-005). Query S1 for `2026-11-10` (working day), `2026-11-14` (Saturday),
   `2026-11-15` (Sunday), and `2026-12-08` (holiday on a working day). Each returns only its own day
   type's trips, and the holiday returns `sunday_holiday`.
5. **After midnight** (NET-014, NET-018). Query U1 for a working day. Coimbra B to Vale das Flores has
   its last trip at the end of the list, with `expected_local` on the next calendar date.
6. **Clock changes** (Edge Cases, SC-005). Run the unit tests for both change dates; on the database,
   query a Saturday timetable on each side.
7. **Refusal** (SC-002). Run the validation tests, one for each rule in the data model. Each problem
   names the offending item and says what failed, why and how to fix it, and data previously loaded
   is unchanged.
8. **Load safety** (SC-006). Load the same snapshot twice and concurrently: no duplicates and no
   identifier changes. Force a failure halfway: previous data remains and a retry succeeds. Read during
   a load: each answer is entirely old or entirely new.
9. **New snapshot** (NET-021). Load a snapshot without one trip and with another's times changed. The
   first is out of service, unlisted, and answers `410`. The second keeps its identifier with the new
   times.
10. **Provenance** (Story 4, SC-003, SC-004). `GET .../network/sources`: every dataset has source, date,
    licence and author, attributions name OpenStreetMap and AGIT, and the area and tolerance are
    present. A person, not the AI, who may be the feature owner, does the SC-003 spot check against the
    official PDFs: the first departure of each line and day type, and one arrival per day type on S1
    and S2. The full comparison with the PDFs is the automated one.
11. **Derived timetable** (Story 5, SC-008). Restart with `ACTIVE_TIMETABLE=derived`. Every trip answer
    has `timetable_kind: "derived"`, and an official trip id answers `404`. The density test passes for
    all 15 combinations of line and day type. Any other value of the setting stops the process at
    startup.
12. **Failure isolation** (NET-024, NET-026, SC-007). Stop notifications, telemetry and payment:
    consultation still works. Stop PostgreSQL: consultation answers `503`, never an empty list. Start
    it again: consultation and `/readyz` recover without restarting `core-api`.

Pass criteria are SC-001 to SC-008 in [spec.md](spec.md). SC-009 is reported as not measured until
feature 015.
