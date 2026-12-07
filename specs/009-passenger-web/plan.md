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
- Group departure-board rows by actual Lisbon date/hour, retaining exact seconds,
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

## 009b authentication remediation for PR #116

**Scope.** Resolve I1, C1 and G1 from the review of `e3fa1a8`. The branch under
remediation is `009-passenger-web-auth-develop`, targeting `develop`. Keep the
existing React/Vite/TypeScript frontend, nginx proxy, and backend-owned identity.
Purchase, wallet and QR remain in their own increments.

### Phase 0 — Establish the branch and contract baseline

- Record current remote heads, PR bases, reviewer requests and CI status for
  #116, #117 and #118. Read the actual #116 three-dot diff against its current
  base. At the analysed revision the diff included nine 012 occupancy documents
  and public browsing changes alongside authentication.
- Use GitButler to check for updates, inspect diffs and work in the linked
  worktree for #116. Leave unrelated worktree changes in place.
- Use the existing [002 HTTP contract](../002-auth-roles-devices/contracts/http-api.md),
  [identity contract](../002-auth-roles-devices/contracts/identity-contract.md),
  [access matrix](../002-auth-roles-devices/contracts/access-matrix.md) and
  [data model](../002-auth-roles-devices/data-model.md). Scope the frontend
  acceptance to register, login, /me verification and local session handling.
  The existing 009b authentication notes at the analysed PR revision define
  A001–A008 and browser behavior. This repair introduces no new DTO or entity.

### Phase 1 — Repair scope and traceability

1. **I1 — Resolve the integration with develop.** Reconcile #116 against the
   current develop using GitButler. Preserve develop's changes and the existing
   authentication behavior, including the account routes, provider, API client,
   accessibility, protection against duplicate submissions, and tests. Inspect
   shared shell and styles hunk by hunk. The final three-dot diff should contain
   authentication, the shared UI it needs, and relevant documentation/evidence.
   Occupancy artifacts and 009a-specific changes belong to their existing
   branches. Verify the 009a content remains on #117 and the #118 wallet work
   remains intact. Prefer updating #116 with its history preserved. If the
   existing branch cannot safely carry the clean patch without rewriting remote
   history, document the reason and obtain authorization before a replacement
   or rewrite. Do not silently retarget dependent PRs.
2. **C1 — Link the existing artifacts.** Add a 009b authentication subsection to
   the specification and link the existing A001–A008 from the central task list.
   Link FR-42, FR-43, NFR-02, NFR-03 and PROC-01 to the applicable criteria and
   checks. Preserve A006 as the independent review gate. Reuse 002 contract and
   producer test references, and identify the frontend consumer tests and actual
   evidence at the tested SHA. Preserve the historical task results and the
   separate T049/T050 gates for 009a.
3. **G1 — Validate the integrated revision and return it for review.** Follow the
   authentication section of [quickstart.md](quickstart.md). Record the diff,
   exact revision, commands and results in the AI evidence log and update the
   PR description. After publication verify the PR head, conflict status and
   GitHub CI, and ensure the independent review request for Simão covers the
   new revision. Record A006 complete only after actual independent review
   and the required checks pass. Integration proceeds #116, #117, then #118.
   Complete 009b Built requires its separate purchase and QR work as well.

**Constitution check.** The proposed repair preserves independent deployment and
the existing versioned contract. Producer and consumer evidence, network
recovery and independent review remain acceptance gates. A conflict-free diff
or prior test run does not satisfy these gates for the integrated revision.
