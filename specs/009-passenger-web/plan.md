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
- Group departure-board rows by actual Lisbon date/hour, showing minute labels
  in the main board and retaining exact seconds in details and time metadata,
  duplicate instants and derived markers. Optional arrivals remain available in details.
- Search every candidate line completely or fail the query. Pair within each dated
  trip using position order; never cross-match trips/directions. No transfer search.
- Keep vehicle transport independent from static data. Use EventSource snapshot
  before stopping polling, guard generations, recover on errors and retry explicitly
  because 501 can leave native EventSource permanently closed.
- Only render API names as text/DOM nodes; never interpolate them into HTML.

## Validation and publication

Run README web lint/typecheck/tests/build and required workspace checks. Database
tests use a disposable PostgreSQL, not Andre's existing core database. Relevant
container checks build/restart passenger-web and smoke-test the existing local
stack. Full service integration must name the exact environment tested.

DOM tests cover empty/error/retry, obsolete responses, selection reset, encoded
links, Lisbon midnight/seconds, arrival fallback, direct matching and vehicle
recovery. Chrome checks complement mocks with real map rendering/API comparisons.
Native SSE fixture checks cover future 004 behavior separately from actual-backend
fallback. The real enabled 004 integration, CI and Dev gates remain pending.

Record actual checks/failures in docs/evidence/ai-log.csv. Keep the implementation
on a dependent branch above #63 and publish as a draft through GitButler; preserve
unrelated local agent settings. Known local migration-history issues belong to the
backend owners (#64), not to this frontend PR.
