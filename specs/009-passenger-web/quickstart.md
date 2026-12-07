# Passenger-web contract and resilience validation

Use the [implementation plan](plan.md) for the acceptance gates and the linked
producer contracts for wire semantics. Record the source revision, environment,
command, actual outcome and any blocked cases in `docs/evidence/ai-log.csv`.

## Consumer tests

From `web/`, with Node.js 22+ and dependencies installed via `npm ci`, run:

```sh
npm test -- src/pages/MapPage.test.tsx src/pages/NetworkPage.test.tsx src/pages/JourneyPage.test.tsx src/pages/Schedule.test.tsx src/pages/directJourneys.test.ts src/api/useVehicles.test.tsx
```

| Scenario | Stimulus and expected result |
| --- | --- |
| Network timeout and recovery | Hold the catalog or detail request until the 10-second timer expires. Confirm abort and a retryable timeout. Restore the API, click retry and confirm the network renders. |
| Partial network failure | Let one line detail succeed and fail another. Confirm the full network is withheld until a successful retry. Fail attributions or vehicles independently and confirm static browsing remains available. |
| Candidate-line failure and recovery | Return trips for line A and 503 for line B. Expect an error and no results list. Restore B and retry. Confirm both lines are fetched for the original service date and the complete results render. |
| Mixed timetable availability (T045) | Return valid direct trips for line A and a successful `no_timetable` response for line B. Expect A's trips and a separate notice naming B. Confirm the search completes without a request error. |
| Stalled search and cancellation | Hold candidate fetches until 10 seconds, then verify timeout and successful retry. In a separate attempt edit the date while requests are in flight. Check their signals abort, then release late success and error responses after the new search completes and verify the current result stays visible. |
| #64 arrivals | Schedule and journey fixtures cover distinct and null values, and the journey calculation covers an undefined arrival. Verify that distinct arrival is displayed and used for duration, while missing arrival leaves schedule arrival unavailable and uses the provisional destination departure for duration. Verify omission on the wire by returning a JSON response with both arrival keys absent. |
| #65/#66 vehicles | Fixture tests cover snapshot replacement, duplicate upserts, delay-only updates, server-owned staleness, fallback polling and fresh-snapshot recovery. |

During acceptance, inspect request counts for the candidate retry and explicitly
check the two-key omission at the browser/API boundary. Those assertions go beyond
the current evidence for a successful retry and the undefined arrival calculation.

## Producer tests

From the repository root, use the README prerequisites and a disposable
PostgreSQL instance with `DATABASE_URL` configured for the SQLx tests.

```sh
cargo test -p contracts --locked --test network_contract
cargo test -p core-api --locked --test network_trips
cargo test -p core-api --locked --test live
```

- #64 serialization checks cover explicit null, offset-preserving round trip and
  reading a legacy payload with both keys omitted. The `network_trips` HTTP suite
  checks distinct and null values on all three trip routes, Lisbon date rollover,
  departure ordering and duration.
- #65/#66 producer coverage lives under `services/core-api/tests/live/`.
  The `sse_http` tests check the initial snapshot and retry hint and the 429/503
  paths. The `hub` tests cover resync, updates and listener recovery. Inspect
  producer coverage for the strict staleness boundary alongside the consumer's
  server-flag tests.

## Remaining browser integration

1. Start the disposable Compose stack using the README. Record the core and web
   revisions, image identifiers, timetable snapshot, service date, route, and
   trip/stop identifiers. Use a controlled test snapshot with distinct known
   arrival/departure and with unknown arrival, following the producer's
   `network_trips` fixtures. Preserve the normal production data sources.
2. Capture the raw stop and line trip API responses, then compare them through
   nginx with the departure board and direct search. For distinct values, verify
   the board still lists the departure, the arrival is shown separately, and the
   duration uses destination arrival. For null, assert both keys are present and
   null and check the provisional label and departure-based duration. The
   2026-12-05 six-row Compose comparison is historical evidence for its own data.
3. For T040, prefer a legacy backend through nginx. Start with `7658921` from #89,
   the documentation commit preceding the arrival implementation `c3cbb92`.
   Verify build and API compatibility in disposable Compose. Capture the response
   omitting both arrival keys and confirm the same browser behavior as for explicit
   nulls. If a compatible backend is unavailable, record the attempted revision
   and blocker. Pair T038's producer-side legacy decoding result with a browser
   test intercepting a JSON response without either key. Record revisions and
   results separately and mark real legacy-backend integration unverified for
   T049. The revised producer must emit explicit nulls for unknown arrivals.
   [001b history](https://github.com/Lufas360/MetroIsJustABus/pull/89)
4. For T029, follow the [004 quickstart](../004-live-tracking-delays/quickstart.md)
   for the enabled service. Open the passenger map through nginx and observe the
   initial snapshot, delay-only vehicle updates and server-owned stale state.
   Interrupt the stream, confirm polling keeps the map usable, and verify that
   reconnection replaces the displayed fleet with the new snapshot. Record the
   browser/network observations independently of the producer suite and fixtures.
