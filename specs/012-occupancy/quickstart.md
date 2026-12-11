# Quickstart: validating 012

These scenarios show the feature works. Commands follow the README. Results are recorded in
`docs/evidence/ai-log.csv` as they were run, never assumed (constitution II, V).

## Prerequisites

- PostgreSQL reachable at `DATABASE_URL` (as in CI) for the Rust tests.
- For scenarios 11 to 13: Compose with `core-api`, `nats`, `telemetry-gateway` and `passenger-web`,
  started with `--build` from this branch and its own `-p` project and `IMAGE_TAG`. Counts are
  posted through the gateway with a bus device key, as `scripts/live_e2e.py` does, so 003's
  simulator is not needed.

## Checks before declaring code complete

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m unittest discover -s tests -v
python3 scripts/occupancy_e2e.py      # against the running Compose stack
```

## Scenarios

| # | Scenario | Where | Expected | Spec |
| --- | --- | --- | --- | --- |
| 1 | Level at capacity 136 for counts -1, 0, 54, 55, 108, 109, 136, 137; at capacity 100 for 39, 40, 80, 81 | unit (`level`) | low, low, low, medium, medium, full, full, full; low, medium, medium, full | US3 1-3, OCC-008, SC-001 |
| 2 | Series of (10,0), (5,3), (0,4); all 120 orders of a 5-count trip with an out-of-range step | unit (`series`) | 10, 12, 8; identical per-count values, flags and summary in every order | US1 2 and 4, OCC-004, SC-002 |
| 3 | Same count twice; two copies concurrently; same identity with other content; a count reusing a stop event's identity | `#[sqlx::test]` | one count and one inbox row; one anomaly each for the conflicts; occupancy unchanged by copies | US1 3 and 6, OCC-005, SC-002 |
| 4 | Counts of one trip delivered shuffled through the handler; a count below the vehicle's position watermark | `#[sqlx::test]` | same result as recorded order; the low-sequence count is stored and counted | US1 4-5, OCC-004 |
| 5 | Unknown trip, inactive timetable, retired trip, wrong day type, stop not on the trip, empty trip id | `#[sqlx::test]` with the 001 fixture | stored unmatched with each reason; no `trip_occupancy` row | US1 7, OCC-006 |
| 6 | Active trip with no count; counts to -2 and back in range; counts to 140 on 136 | `#[sqlx::test]` and staff HTTP | unknown; raw -2 flagged then `out_of_range` false with `flagged_counts` 1; 140, flagged, full | US1 1, US2 2-4, OCC-011 |
| 7 | Replacement bus: A counts on T, B takes over and counts; A is current again; B is current without counts | `#[sqlx::test]` | per-bus rows from zero; the shown level follows the current vehicle; unknown when it has no count; history shows both | spec edge cases, OCC-002, OCC-003 |
| 8 | Capacity: default 136/54; change to 100/40; trip with first count before the change; a late count recorded before the trip's first; change while a bus clock runs 30 s ahead; invalid values, validator, unknown device; a disabled bus; same values again; two concurrent changes | `#[sqlx::test]` and capacity HTTP | default read; new trips use 100; old trip keeps 136; late first count uses the capacity of its time; trip recomputed at change; `422`/`404` with no change and no audit; disabled bus read and changed like any other; no-op writes nothing; the change committed last is in effect | US5, OCC-012, OCC-013, SC-006 |
| 9 | Audit: one entry per saved change with before/after; a change whose audit write fails (`common::FailingSink`) leaves none | `#[sqlx::test]` | exactly one entry, or none | US5 6, OCC-014, SC-006 |
| 10 | Live: snapshot carries `occupancy_level`; count moving low to medium; count keeping medium; current vehicle switch; reconnect | hub tests with paused time | level in snapshot; one `trip` event; no event; `trip` event with the new vehicle's level; level again in the new snapshot | US4, OCC-015 |
| 11 | Counts through the gateway: level on `/api/v1/live` and `/api/v1/trips/{id}/occupancy`; time from count post to the `trip` event | Compose, `occupancy_e2e.py` | level appears; elapsed time recorded as evidence (SC-007, not an NFR-12 claim) | US3, US4, SC-007 |
| 12 | Core stopped while counts are posted; restart | Compose, `occupancy_e2e.py` | stored counts equal posted counts, no duplicates | US1 8, OCC-017, SC-004 |
| 13 | Another transaction holds an exclusive lock on `passenger_counts`, so the count handler cannot finish; meanwhile 004's position and stop handlers, the browsing routes and the validation route (when 007 is present) are called | `#[sqlx::test]` | the count handler returns an error (redelivery); everything else completes | US6 3, OCC-017, SC-004 |
| 14 | Public answers and events checked for `raw_count`, `capacity`, `seated`, `out_of_range`, `flagged` | HTTP and hub tests | none present | US3 6, OCC-009, SC-003 |
| 15 | Access: passenger, anonymous and device callers on every staff route; operator on capacity `PUT`; `history_visibility` row for `/api/v1/admin/occupancy` | `tests/access_matrix.rs`, `tests/history_visibility.rs`, HTTP tests | refused as the matrix says; the visibility row is `checked`, not pending | US2 6, US5 5, US7 4, OCC-010, OCC-019 |
| 16 | FR-30 with 007: validation on a bus whose trip is full and above capacity; occupancy before and after a batch of validations | `#[sqlx::test]` and `occupancy_e2e.py` | accepted; identical rows | US6, OCC-016, SC-005 |
| 17 | FR-31 report: seeded counts and validations of each kind, some outside every window; read twice | `#[sqlx::test]` | boardings, journeys, difference and unattributed match the seed; counts and validations unchanged; `501` while 007 is absent | US7, OCC-018, SC-008 |

Scenarios 16 and 17 need 007's validations on `develop`. Until then they are reported as **pending**,
never as passed (ASM-10). Scenario 12's backlog relies on retained operational events (PR #57). If
the stream on the stack under test still expires them, the scenario runs inside the retention window
and says so.

## Manual look

```sh
curl http://127.0.0.1:8080/api/v1/live/trips                          # occupancy_level per active trip
curl http://127.0.0.1:8080/api/v1/trips/<dated_trip_id>/occupancy     # passenger view
curl -H "Authorization: Bearer <operator token>" http://127.0.0.1:8080/api/v1/admin/occupancy
```
