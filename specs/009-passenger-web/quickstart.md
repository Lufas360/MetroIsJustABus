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

## PR #116 authentication validation

Run on the integrated #116 worktree and record the full SHA and base SHA. Use
only disposable local passenger fixtures for write scenarios. Keep credentials,
tokens and sensitive account data out of output and evidence.

1. Inspect the worktree using GitButler and compare the prospective PR diff
   against its actual develop base. Verify the authentication scope in the plan,
   the 002 contract links, and the A001–A008 references.
2. Run `npm.cmd --prefix web run lint`, `npm.cmd --prefix web run typecheck`,
   `npm.cmd --prefix web test -- --maxWorkers 3` and
   `npm.cmd --prefix web run build`. Confirm the relevant consumer tests in
   `web/src/auth/AuthProvider.test.tsx` and `web/src/pages/RegisterPage.test.tsx`
   execute. Cover duplicate submission, 10-second timeout, cancellation, retry
   after a recoverable /me outage, 401, 429 with Retry-After, expiry and a late
   response after logout. An uncertain registration outcome must permit manual
   recovery without automatically submitting the password again.
3. Run the README backend, process and container checks, including
   `cargo test -p contracts --locked --test auth_contract` and the 002
   `core-api` access-matrix test with its required test database. Record any
   environment blockers. In a disposable Compose stack, use the browser through
   nginx to register a synthetic passenger, sign in, reload, sign out, and
   confirm anonymous browsing and rejection of an invalid session. Verify that
   role controls reflect /me and that the backend remains authoritative.
4. After the updated head is published, confirm the PR points to that SHA,
   has the intended base and scope, and check required CI. Review the
   evidence and constitution checklist independently under A006.

## PR #117 integrated validation

Use the isolated 009a worktree on current develop and a disposable Compose
project with a distinct name, image tag and unused localhost ports. Record
the base and tested SHAs and built image IDs. Keep sample credentials out
of evidence.

1. Run `npm.cmd --prefix web ci`, `npm.cmd --prefix web run lint`,
   `npm.cmd --prefix web run typecheck`,
   `npm.cmd --prefix web test -- --maxWorkers 3` and
   `npm.cmd --prefix web run build`. Run the README Rust formatting, Clippy,
   workspace and doc tests, process tests and relevant Compose/smoke checks.
   Record environment blockers. Keep T039, T040 and T047–T048 results tied
   to their actual historical revisions.
2. Through nginx in Chrome, confirm the OpenFreeMap style and tiles load
   without blocking CSP errors. Check Coimbra's initial zoom, route separation,
   recentering and attribution. Block the vector provider and verify the OSM
   fallback. Verify the SVG fallback with WebGL unavailable.
3. Inject a transient 503 for `/api/v1/network/sources` before a successful
   response. Confirm the footer recovers and only the credit request repeats.
   Verify cancellation on navigation and bounded persistent failure. Check
   that terminal arrivals remain in details and out of next departures, and
   confirm departures and timetable metadata remain visible for intermediate
   stops.
4. Through the integrated frontend, check passenger login and reload,
   accessible staff sections with an authorized test role, and the actual
   validator route. Confirm the nginx headers preserve the same-origin
   camera policy and unauthorized roles cannot use protected routes.
5. Confirm the published revision, PR base and required CI on GitHub. Include
   the integrated checks, T040 real legacy evidence and the T049 disposition
   and independent review in the PR.
