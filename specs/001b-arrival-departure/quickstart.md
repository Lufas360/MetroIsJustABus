# Quickstart: validating 001b

Run after implementation. None of this has been run yet. Results go in `docs/evidence/ai-log.csv` as
real output, not expectations. Bodies and rules are in [contracts/http-api.md](contracts/http-api.md)
and [data-model.md](data-model.md); decisions in [research.md](research.md).

## Prerequisites

- The README checks (backend and web) and this branch's own Compose stack, for every scenario. First
  stop the usual stack with `docker compose down` (without `-v`, so its `pgdata` volume is kept, and
  because both stacks use the same host ports). Then every Compose command of this branch uses its own
  project and image tag: `IMAGE_TAG=001b docker compose -p metro-001b up --build -d --wait`, and at the
  end `IMAGE_TAG=001b docker compose -p metro-001b down -v`. The project keeps this branch's `0008` out
  of the usual `pgdata` volume, and the tag keeps its images from replacing the `:local` ones the usual
  stack runs. `$CORE` is `http://127.0.0.1:8080`.
- For scenario 1 only: the NeTEx export (SHA-1 `2fbe5b570c139580821dd0046ec9d65b8fccd577`) and the ten
  OSM relation files, outside the repository.
- For scenario 7: the database `core_upgrade` in the `metro-001b` stack's Postgres, on which only
  `main`'s `core-api` has run, from the host with `DATABASE_URL` pointing at it (tasks T027). Never the
  stack's own `core`, which this branch's `core-api` migrates when the stack starts, and never the usual
  local database, because this branch's `0008` may still be renumbered (research R7).

## Scenarios

1. **Rebuild** (NET-030, NET-042, SC-010). Rebuild with the README command. The tool prints no new
   warning. The comparison script (research R12) reports differences only in `schema_version`, the
   `arrivals` lists and the two `method` texts; lines, stops, variants, shapes, trip ids and `times`
   are identical. Every `arrivals` value equals the `times` value at the same position. `SOURCES.md`
   states that arrivals come from `ArrivalTime` with `ArrivalDayOffset` and that the PDFs are compared
   with departures only. The owner reviews this output.
2. **Import rules** (NET-030, NET-031, SC-011, SC-016). Run the tool tests. A fixture passing time with
   an arrival before its departure, one with different day offsets, one with no arrival, one with no
   departure, and one with neither: the first two keep both values, the third has `null`, the fourth
   has a departure equal to its arrival and a gap, and the fifth stops the tool with a message naming
   the trip and stop. A PDF time that replaces a departure clears that arrival and records a gap; a
   PDF-only trip has every arrival `null` and one gap.
3. **Refusal** (NET-032, SC-012). Run the validation tests: an arrival after its departure, an arrival
   before the previous departure, an arrival out of range, an `arrivals` list of the wrong length and a
   version 1 file are each refused; each problem names the trip and, where it applies, the stop.
4. **Answers** (Stories 1 and 2, SC-010, SC-011, SC-013). `GET $CORE/api/v1/trips?line=S1&date=2026-11-30`:
   every `stop_times` item has `arrival_local` and `arrival_at`, equal to `expected_*`. The same with
   `stop=portagem`, and `GET .../trips/{id}`. The database tests with a test snapshot check the answer
   for an arrival before its departure, an arrival on the service date with the departure on the next
   date, and a `null` arrival in both fields. The 001 contract tests pass unchanged except for the
   struct literal, and every field that existed in 001 has the same value as on `main` for the same
   requests.
5. **Duration** (Story 3, SC-015). With the test snapshot, apply the contract's duration rule to the
   terminal pair and to an intermediate pair, with and without the destination arrival; compare with
   the expected minutes.
6. **Derived** (Story 4, SC-014). Run the derived tests: inserted trips shift arrivals with departures,
   `null` stays `null`, and spans end at the destination's arrival. With the current data, the derived
   timetable has the same trip ids, `times` and count (2842) as before. Restart with
   `ACTIVE_TIMETABLE=derived`: answers carry arrivals.
7. **Upgrade** (NET-041, SC-013). On the database from the prerequisites, start the new `core-api`.
   Migration `0008` applies, the new snapshot loads, every identifier listed before the upgrade still
   answers, and arrivals are filled. A database test inserts stop times without an arrival and checks
   that the answer shows `null`, never the departure.
8. **Load safety** (NET-040, NET-025). Run the 001 load tests with arrivals: the same file twice and
   concurrently gives no duplicates; a failure halfway keeps the previous arrivals; a reader sees all
   old or all new arrivals; a snapshot changing only arrivals keeps the trip id and replaces them.
9. **Failure isolation** (001 NET-026). Stop PostgreSQL: answers are `503`, never a trip without
   arrival fields. Start it again: answers recover without a restart.
10. **End to end**. `python3 scripts/network_e2e.py` checks that trip answers carry both arrival fields.

Pass criteria are SC-010 to SC-016 in [spec.md](spec.md). 001's SC-001 to SC-008 must still pass.
