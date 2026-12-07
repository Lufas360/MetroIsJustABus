# Implementation Plan: Passenger Web App (009)

**Branch**: 009-passenger-web-impl
**Date**: 2026-11-14
**Spec**: spec.md
**Dependency**: documentation PR #63 (009-passenger-web).

## Architecture and ownership

Follow ADR 0002: React/Vite/TypeScript passenger web is independently deployable;
nginx proxies /api to core-api. The frontend never reads PostgreSQL directly.
Only web/, this feature's documents, explanation documents and required evidence
are changed. Backend requests go to their owners through GitHub.

The initial browsing review is recorded on #63. The implementation's added
schedule/search/live-preparation scope remains a draft for affected-owner review.
Do not infer complete 009a Plan/Built/Dev approval from those initial approvals.

## Existing interfaces consumed

- 001: GET /lines, /lines/{id}, /stops, /trips?stop=...&date=...,
  /trips?line=...&date=..., /network/sources under /api/v1.
- Existing GET /vehicles for polling. Additive optional 004 vehicle fields and
  snapshot/vehicle SSE events on /live follow #65/#66.
- Optional nullable arrival_at/arrival_local follow Simao's #64 handover;
  expected_* stays departure. Missing arrivals retain provisional labels.

No shared Rust DTO, backend route, migration, import or source data changes.

## Contract compliance

- **#64, Network Contract v1 under `/api/v1` (FR-01, FR-01.4, NFR-02, NFR-11).**
  Simão Cavaleiro owns the producer and André Fonseca Ramos owns the 009 consumer.
  Simão recorded the additive agreement with André on 2026-11-14.
  `expected_local` and `expected_at` retain departure semantics. The revised producer
  emits both arrival keys, with both null when the source has no arrival. The consumer
  also accepts omitted keys from older responses. This agreement covers field semantics.
  The affected-owner review of the broader producer implementation is a separate gate.
  [Issue agreement](https://github.com/Lufas360/MetroIsJustABus/issues/64#issuecomment-6870289034)
  · [Canonical contract](../001b-arrival-departure/contracts/http-api.md)
- **#65/#66, 004 HTTP/SSE under `/api/v1` (FR-10, FR-13, FR-15, NFR-02).**
  Simão owns the producer, André owns the passenger consumer, and Miguel (Solays)
  owns access review. On 2026-11-14 André approved the 009 contract for additive vehicle
  fields, signed or null delay tied to the current trip, server-owned staleness,
  snapshot replacement and affected-vehicle updates on delay or lifecycle changes.
  Miguel approved the two trip access rows on 2026-11-14 and the stream access row on
  2026-11-16 after the per-address limit was documented. #66 records producer implementation
  review and follow-up. These dates establish the scope of the reviews. André's #65
  review refers to prepared frontend consumption, so pre-implementation 009 approval
  remains unverified. The #66 review and producer tests are separate from T029's
  browser integration through nginx.
  [Contract reviews](https://github.com/Lufas360/MetroIsJustABus/pull/65)
  · [Stream access approval](https://github.com/Lufas360/MetroIsJustABus/pull/65#issuecomment-6915151611)
  · [Producer review](https://github.com/Lufas360/MetroIsJustABus/pull/66)
  · [Canonical contract](../004-live-tracking-delays/contracts/http-api.md)

The [validation guide](quickstart.md) identifies producer and consumer test sources.

### T037 chronology audit

The #65 patch dates the initial HTTP/SSE contract to 2026-11-13 22:40:09 UTC
(`9e5b1c3`) and its same-trip field and delay-only update revision to
23:48:53 UTC (`8236cb0`). #66 records producer implementation and scoped review.
The 2026-11-14 evidence row for frontend live preparation records André's
authorization to begin after Simão's handover, with contract/access review pending.
The #69 patch already contains the vehicle hook and fixtures at 17:36:22 UTC
(`c350411`). André's #65 approval followed at 17:45:29 UTC and expressly reviewed
the prepared frontend. Miguel's earlier 2026-11-14 access review covered the two
trip routes. He approved stream access on 2026-11-16. Simão's #69 review followed
on 2026-11-15. #63 covers original browsing, and #64 covers arrival fields.
[Contract revisions](https://github.com/Lufas360/MetroIsJustABus/pull/65)
· [Producer review](https://github.com/Lufas360/MetroIsJustABus/pull/66)
· [Frontend patch and reviews](https://github.com/Lufas360/MetroIsJustABus/pull/69)
· [Browsing review](https://github.com/Lufas360/MetroIsJustABus/pull/63)

The documented consumer approval postdates implementation. The exact local start
time and a dated producer–consumer agreement covering the specific HTTP/SSE
revision before that start remain unverified. Under Constitution III and Governance,
T049 must route the deviation to Simão (producer), André (009 consumer) and Miguel
(access owner), justify the chronology and proposed disposition in the PR
description, and obtain independent compliance review. Record any lasting
deviation in an ADR. A change to the constitution itself requires a separate
reviewed amendment PR with rationale, any migration, and agreement from affected
owners. The audit records no owner disposition. Acceptance remains open, and
T047–T048 remain pending until results are linked to both tested revisions.

## Frontend structure

| Area | Responsibility |
| --- | --- |
| api/client.ts, types.ts | Encode HTTP parameters; preserve response status/error and consumed DTO fields |
| api/useRequest.ts | Shared loading/error/retry, 10-second fetch cancellation and obsolete-result guard |
| api/stopTimes.ts | Choose supplied destination arrival, otherwise existing expected departure |
| api/useVehicles.ts | SSE lifecycle, snapshot replacement, vehicle upsert, bounded polling fallback, server-owned freshness |
| pages/networkGeometry.ts | API colors, directional platforms, GeoJSON, bounds, safe encoded schedule links |
| components/NetworkMap.tsx | MapLibre lifetime/readiness, bundled worker, static layers and local SVG bus symbols |
| pages/MapPage.tsx, components/MapStopBrowser.tsx | Desktop map-left/right-panel layout; line, route, stop and date selections |
| components/StopSchedule.tsx, DepartureBoard.tsx | Filter selected line/variant; hour/minute board and expandable arrival details |
| pages/NetworkPage.tsx, scheduleLinks.ts | Separate network browsing and validated URL restoration |
| pages/JourneyPage.tsx, directJourneys.ts | Direct same-trip search with explicit date and honest fallback time labels |
| components/NetworkSources.tsx | Independently requested source attribution |

Only development testing dependencies (Testing Library/jsdom) are added; the map
and runtime stack remain the existing React/MapLibre/Vite stack. Keep package-lock.

## Data and state rules

- Load all line details before showing a complete network. Filtering is local.
  Wait for MapLibre readiness before applying data; clean up map/listeners/popups.
- Never merge stop order across variants. Stop coordinates are [lon, lat];
  missing route shapes are omitted with a notice.
- Reset stop state on line/variant changes. Key schedules by variant/stop/date.
  Validate URL values against the loaded API before querying schedules.
- Group departure-board rows by actual Lisbon date/hour, retaining exact seconds,
  duplicate instants and derived markers. Optional arrivals remain available in details.
- Search every candidate line completely or fail the query. Pair within each dated
  trip using position order; never cross-match trips/directions. No transfer search.
- Keep vehicle transport independent from static data. Use EventSource snapshot
  before stopping polling, guard generations, recover on errors and retry explicitly
  because 501 can leave native EventSource permanently closed.
- Only render API names as text/DOM nodes; never interpolate them into HTML.

## Browsing and search resilience

For FR-01, NFR-03 and the schedule-browsing portion of NFR-10, each active
`useRequest` attempt has a 10-second budget, shared by every fetch in a fan-out.
At timeout abort the attempt and show a timeout with a manual retry. Changing the
request selection or leaving the view aborts outstanding work and invalidates its
results and errors. Only the current attempt may publish a result. A retry creates
a fresh attempt with a new signal and budget. Duplicate or late completions must
leave the current result intact.

For map browsing, a failed line detail fails the full network load. Retry reloads
the catalog and required details. On the network page, retry the failing selected
detail or stop/date schedule. Keep the 404 and 503 error paths and distinguish
valid empty or no-service results. Source attribution and vehicles have independent
request state, so their outage leaves successful static browsing available.

For direct search, a failed or timed-out candidate-line fetch fails the entire
submitted search. Withhold partial options even when other candidates succeeded.
Retry requests every candidate line again for the same submitted origin,
destination and service date. A `no_timetable` response is a successful domain
outcome. After all candidate requests succeed, display available valid trips and
a separate notice naming the lines with `no_timetable`. Editing an input
invalidates the submitted search and clears its results.

## Validation and publication

Run README web lint/typecheck/tests/build and required workspace checks. Database
tests use a disposable PostgreSQL, not Andre's existing core database. Relevant
container checks build/restart passenger-web and smoke-test the existing local
stack. Full service integration must name the exact environment tested.

DOM tests cover empty/error/retry, obsolete responses, selection reset, encoded
links, Lisbon midnight/seconds, arrival fallback, direct matching and vehicle
recovery. Chrome checks complement mocks with real map rendering/API comparisons.
Native SSE fixture checks cover the consumer separately from the producer and the
real enabled 004 integration. Follow T029 in [tasks.md](tasks.md) for the recorded
local live results and T050 for the CI and Dev gates.

The 2026-12-05 T026 evidence records six matching Chrome and local Compose API
arrival/departure pairs for S1 Coimbra B to Serpins. It does not record the raw
values or establish that a pair was distinct, null, or omitted. The producer's
embedded-snapshot test expects equal known times on its current snapshot.
Producer HTTP tests exercise distinct and null times with controlled PostgreSQL
data. Consumer fixtures exercise arrival selection, provisional labels and legacy
omission. T039 and T040 record the real-backend checks for distinct, null and
omitted arrival fields in [tasks.md](tasks.md). The [validation guide](quickstart.md)
describes how to reproduce them in disposable environments.

### T040 evidence at independent review

Prefer a real pre-001b backend through nginx whenever a compatible build is
available. If unavailable, record the attempted revision and blocker. Constitution
III requires two-sided contract tests and Principle V requires accurate evidence.
T038's producer-side legacy decoding check and a revision-linked intercepted JSON
check in T040/T046 can substantiate omitted-field compatibility at T049 if the
reviewer verifies the blocker and both results. The decoder proves the Rust DTO
accepts a legacy payload. The browser check proves the UI handles that payload.
Record real legacy-backend integration as unverified. Refer any separately
required real integration or proposed waiver to affected owners through the PR
compliance review. T039's real revised-backend validation remains required.

Record actual checks/failures in docs/evidence/ai-log.csv. Keep the implementation
on a dependent branch above #63 and publish as a draft through GitButler; preserve
unrelated local agent settings. Known local migration-history issues belong to the
backend owners (#64), not to this frontend PR.
