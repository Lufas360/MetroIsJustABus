# Feature Specification: Passenger Web App (009)

**Branch**: 009-passenger-web-impl
**Updated**: 2026-11-14
**Status**: implementation draft for independent review, stacked on #63.

## Scope and review status

The bounded line/variant/stop plan in #63 was approved by Simao and Solays.
This implementation also contains Andre-authorized follow-ups: static map,
stop schedules, direct searches, optional arrival consumption and preparation for
004 live vehicles. Those extensions need their own review; the earlier approvals
do not approve this larger increment. Development began before the initial
independent review; the actual sequence is preserved in docs/evidence/ai-log.csv.

This document describes the final public passenger interface, superseding the
intermediate below-map layouts. Historical checks, corrections and the withdrawn
out-of-scope backend experiment remain in the evidence log and version history.

Requirements: FR-01, FR-01.2, FR-01.3, FR-01.4, FR-01.5, FR-10, FR-13, FR-15,
NFR-02, NFR-03, NFR-10, NFR-11 and PROC-01. This is not complete 009a or a Dev tick.

## User story 1: browse the real network and stop schedules

Local presentation update (2026-11-15, Andre): the primary menu omits the
duplicate network page; existing /network schedule links remain supported.
Vehicle diagnostics and network source metadata move from the map panel to
/development, a temporary public development page using public endpoints only.
Map vehicle markers and OpenStreetMap map attribution remain in place.
Source metadata is shown only on Development, including when entering the
journey search or legacy network page. The stop board displays minutes only;
exact seconds remain in expandable details, accessible labels and time metadata.
The header brand links to the map and an accessible person icon at the upper
right links to login or the authenticated account. Passenger UI uses yellow,
black and white; API line identifiers keep their own colors. This changes
presentation for FR-01/FR-01.3/FR-01.5 and FR-42 without backend changes.

As a passenger without an account, I can choose a line, route/direction, stop and
service date and read its scheduled departures while keeping the map visible.

Acceptance criteria:

1. Consume 001 lines, line details and source attributions; no hardcoded network.
   Use API colors, visible codes and names. Preserve each variant's ordered stops.
2. On desktop show the map on the left and an independently scrolling right panel.
   On narrow screens stack a shorter map and a readable panel without horizontal overflow.
   Choosing a stop shows schedules in the panel, not below a long page.
3. Draw every available route and stop; filtering uses already-loaded line details.
   GeoJSON uses longitude/latitude. Deduplicate only identical stop-id/coordinate
   points; retain separate platforms and the serving-line/variant links.
   A missing shape is reported and never replaced by an invented straight route.
4. A stop popup contains plain-text names and encoded links to
   /network?line=...&variant=...&stop=.... The network page restores and validates
   these selections on direct navigation, refresh and history navigation.
5. Query trips by stop and service date; filter by the selected line and variant.
   Changing line or variant clears the stop and its schedule. A missing/invalid
   selection never silently queries a different requested variant.
6. Render departures as an accessible Hour/Minutes table. Group by actual
   Europe/Lisbon calendar date and hour, preserve nonzero seconds and every trip,
   and distinguish next-day passages from the queried service date.
   Show the API day type and official/derived timetable metadata.
7. Optional arrival_at/arrival_local, as proposed by the owner in #64, may be
   absent or null. expected_* remains departure. Full timestamps and available
   arrivals remain in expandable details; missing arrivals are explicit.
8. Distinguish loading, empty network/variants/stops, no_service, no_timetable
   and HTTP errors. Show retry actions, preserve 404/503 semantics, cancel
   requests on leaving and ignore obsolete results/errors after selection changes.
9. Source attributions load and retry independently. Vehicle failures must not
   block static browsing. Controls and messages remain usable with a keyboard.

## User story 2: find direct trips

As a passenger, I can enter origin, destination and service date to find direct
options without combining different trips or opposite directions.

Acceptance criteria:

1. Load stop-name suggestions from /stops and candidate lines from /lines.
   Match full unambiguous names ignoring case/accents; reject missing, ambiguous
   or identical selections before requesting trips.
2. Query each common line's complete trips for the date. Within a single dated
   trip, pair an origin with its first later destination by stop position.
   Repeated origins may yield separate boarding occurrences.
3. Sort by origin departure, destination instant and line code. Compute the
   interval from origin expected_at to destination arrival_at when available,
   otherwise destination expected_at. Reject negative or non-finite intervals.
4. Label a supplied arrival as arrival; label fallback as provisional destination
   time. Never turn a missing arrival into a claimed confirmed arrival.
5. Show all direct options for the service date, including next-day passages,
   with official/derived labels and Lisbon dates/times. No transfers, inferred
   live predictions or "next departure" filtering are implemented.
6. A failed candidate-line query makes the search an error, not complete partial
   results. Report missing timetables separately. Input changes cancel and clear
   old results; stale responses cannot replace the current search.

## User story 3: display vehicle updates without blocking browsing

As a passenger, I can distinguish recent and last-known positions and see the
vehicle status and signed delay when the backend supplies them.

Acceptance criteria:

1. Existing VehicleSnapshot fields remain supported. Optional status,
   trip_known and nullable signed delay_seconds follow the 004 contract in
   #65/#66. Zero is on time, negative is early, missing/null is unknown.
2. Use a local yellow SVG bus for recent positions and gray for last-known ones.
   Use the server's stale flag for position unknown. The backend owns the
   30-second age rule; never compare recorded_at with the browser wall clock.
   Preserve the last server state on transport failure and display the update
   error separately. A later snapshot, vehicle event or poll can restore freshness.
3. Connect EventSource to /api/v1/live. Replace all vehicles on every snapshot
   and upsert vehicle events by id, including delay-only changes. 004 promises
   to resend affected vehicles on trip delay/lifecycle changes; this map does
   not need a separate trip-state store.
4. Poll /vehicles until a valid snapshot. After stream failure (including the
   browser error path for 501/503), malformed data or no initial snapshot in
   10 seconds, close the stream and continue bounded polling.
5. Polls time out after 10 seconds and do not overlap in the active polling
   generation; the next poll follows completion by 3 seconds. Retry the stream
   after 30 seconds. A fresh snapshot cancels/invalidates pending polls.
   Without EventSource, polling remains available. Cleanup closes/aborts work.
6. State whether live updates are connected or polling is being used.
   SSE fixture checks do not prove the real 004 service is activated.
   New routes may remain unavailable until the backend owners approve/enable them.

## Future slices and exclusions

009b: passenger registration/session, purchase and QR display after the relevant
002/006/007 contracts. 009c: subscriptions/inbox after 008 Plan.
009d: passes/renewal, occupancy and remaining timezone flows after 011/012 Plan.
These remain future scope; existing ticket, validator and admin placeholders
are not evidence of implemented domain features.

Backend services, imports/data, migrations, shared contracts, other owners' specs
and deployment are outside Andre's implementation scope. #64 and #65/#66 remain
owner dependencies. No performance, GitHub Actions, Dev or production claim is
made from local tests or configuration.
