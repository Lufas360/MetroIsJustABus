# Quickstart: validating 004

Validation scenarios that show the feature works. Commands follow the README; results are recorded
in `docs/evidence/ai-log.csv` as run, never assumed (constitution II, V).

## Prerequisites

- PostgreSQL reachable at `DATABASE_URL` (as in CI) for the Rust tests.
- For scenarios 9 to 11: Compose with `core-api`, `nats`, `telemetry-gateway`, `bus-simulator` and
  `passenger-web`, and a bus device key accepted by the gateway on `main` at the time of the run.

## Checks before declaring code complete

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m unittest discover -s tests -v
```

## Scenarios

| # | Scenario | Where | Expected | Spec |
| --- | --- | --- | --- | --- |
| 1 | Position at exactly 30 s, 30 s + 1 ms; newer position after unknown | unit | live, unknown, live again | US1 2-4, LIV-002 |
| 2 | Lower sequence after a higher one; again after rebuilding `AppState` on the same database | `#[sqlx::test]` | position unchanged both times | US1 5-6, LIV-001 |
| 2b | Vehicle whose last position names trip T and whose later stop event (higher sequence) names trip U; a vehicle on an ended trip | `#[sqlx::test]` and `/vehicles` | `trip_id`, `trip_known` and `delay_seconds` all describe U; `delay_seconds` is never the delay of another trip than `trip_id`, and is null once that trip ends | http-api `VehicleSnapshot`, LIV-005 |
| 3 | Departure 200 s late, departure 90 s early, arrival and departure at one stop, after-midnight trip, DST day | `#[sqlx::test]` with the 001 fixture | 200, -90, both stored against one time, own service date, same instant as `expected_at` | US2 1-2, 7, 9 |
| 4 | Reload the snapshot with changed stop times | `#[sqlx::test]` | stored `scheduled_at` and delay unchanged | US2 3, SC-004 |
| 5 | Same stop event twice, two copies concurrently, same identity with other content | `#[sqlx::test]` | one stop event, one inbox row, one anomaly for the conflict, no extra log entry | US2 4, SC-005 |
| 6 | Stop events delivered out of order | `#[sqlx::test]` | each stored once; current delay from the latest `recorded_at` | US2 5 |
| 7 | Unknown trip, inactive timetable, retired trip, wrong day type, stop not on trip, repeated stop | `#[sqlx::test]` | stored unmatched with each reason; trip delay unchanged; no trip activated | US2 6, LIV-008 |
| 8 | Trip lifecycle: no stop event (unknown delay), last stop, vehicle moves on, 30 min silence, reactivation after silence, late event after last stop, sweep before a backlog older than 30 min, two concurrent writers on one trip, `current_trip_id` updates (status, lower sequence, position with no trip, trip outside the active timetable) | `#[sqlx::test]` with injected `now` | `null` delay; ended with each reason; silence reactivates on new telemetry, last stop never (vehicle moves on: 8b); backlog gives `trip_ended(silence)` then `trip_activated`; per trip `seq` follows commit order; log entries exactly once; `current_trip_id` unchanged by status or a lower sequence, null after a position with no trip, and a trip outside the timetable ends the previous one by `vehicle_moved_on` | US2 8, US4, LIV-019, SC-006 |
| 8b | Replacement bus: A and B alternate naming trip T; A then reports no trip while it is T's current vehicle, and again while B is; A's late message naming T after T ended; B's next message | `#[sqlx::test]` with injected `now` | T ends only when A was its current vehicle; A's late message does not revive it; B's message reactivates it; log shows one `trip_ended(vehicle_moved_on)` and one `trip_activated`, delay kept | LIV-019, spec edge case "Replacement bus" |
| 9 | Live stream: snapshot first, position push, unknown transition with no telemetry, delay change, trip end, reconnect | hub tests with paused time, then Compose with `curl -N /api/v1/live` | events in that order; unknown sent within 40 s | US3, SC-002 |
| 9b | Open `/live`; change trip T's delay with a stop event while bus A, whose current trip is T, sends no new position; then end T | hub tests with paused time | after the `trip` event, a `vehicle` event for A with the new `delay_seconds`; after `trip_ended`, a `vehicle` event for A with `delay_seconds` null | http-api SSE rules |
| 9c | 50 streams from one client address, then a 51st; one from another address; close one and retry | hub and HTTP tests | the 51st answers `429 rate_limited` with `Retry-After: 3` and core logs the address; the other address is served; after a close the address is served again | http-api SSE rules |
| 10 | Stop gateway, simulator and NATS; browse lines, stops, trips | Compose | browsing answers; all buses unknown after 30 s; restart restores live data | US3 6, SC-007, LIV-016 |
| 11 | Core killed while the simulator emits stop events; restart | Compose | backlog processed, stop-event count equals emitted count, no duplicates | LIV-017, SC-007 |
| 12 | Access: the three routes are served (rows approved); `/api/v1/live` answers `200 text/event-stream` or `503 live_unavailable`, never `501` | `tests/access_matrix.rs`, `tests/test_services.py` | matrix test matches the reviewed rows | LIV-012 |

Scenarios 10 and 11 depend on 003 code (#54 to #57) and on retained operational events (#57). If they
cannot run, they are reported as unverified, not as passed. NFR-12 load figures (SC-001) are measured
in feature 015; scenario 9's Compose run records the position freshness it observes with the buses
available, as evidence only, not as the NFR-12 claim.

## Manual look

```sh
curl -N http://127.0.0.1:8082/api/v1/live      # through passenger-web's nginx (WEB_PORT)
curl http://127.0.0.1:8080/api/v1/live/trips    # core-api directly (CORE_PORT)
```
