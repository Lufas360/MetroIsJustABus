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

T040 passed against pre-001b revision `7658921` through nginx, with both arrival
keys omitted and without response interception. The historical commands and
result are recorded in the evidence log. The fallback below applies when a
compatible backend is unavailable.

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

## 009a remediation for PR #117 after the develop merges

**Technical context.** The analysis compared 009a head `b4974ca` with
`develop` at `396a1ac`. Implement in an isolated GitButler worktree on
current develop. Keep the existing React/Vite/MapLibre frontend, nginx proxy
and Axum backend. Target the existing PR #117 and preserve downstream #118.

### Phase 0 — Establish the baseline

- **I1.** Confirm current remote heads, base, conflict status and CI for
  #117 and #118. Inventory 009a changes across the published history,
  including the public browsing changes in the old authentication commit.
  Start from current develop so the diff retains the merged authentication,
  staff console and validator, and excludes obsolete branch history.
- **V1.** Preserve develop's Rust lockfile and the #139 serde_json fix.
  Reconcile the web manifest with the current validator dependencies.
  Update the frontend lockfile only when necessary to integrate the existing
  009a dependencies. CI #428 failed the Rust audit on the old base.
- **Contracts and data model.** Reuse the
  [001 HTTP API](../001-network-and-schedules/contracts/http-api.md),
  [001 data model](../001-network-and-schedules/data-model.md),
  [001b arrival API](../001b-arrival-departure/contracts/http-api.md) and
  [004 live feed](../004-live-tracking-delays/contracts/delay-feed.md).
  The remediation adds no entities, endpoints or payload fields. By-stop trips
  may include only the selected stop, so the timetable uses the already-loaded
  variant positions to distinguish a terminal from an intermediate occurrence.

### Phase 1 — Reconcile and correct the passenger frontend

1. **I1 — Assemble the 009a diff.** Reconcile App.tsx, shared types, global
   styles and dependency files. Keep the passenger routes and their links,
   the current authentication provider, the real /admin/* sections and
   the real /validator scanner. Preserve develop's Dockerfile, security
   headers and camera policy. Combine evidence and validation notes when
   reconciling the CSV, plan, spec, tasks and quickstart. Check the three-dot
   diff against develop for scope before testing.
2. **V2 — Make the primary map work through nginx.** Inventory the origins
   actually requested by the OpenFreeMap style, metadata, tiles, sprites
   and glyphs in the packaged app. Coordinate the smallest CSP change with
   the nginx owner. Keep restrictions on scripts, workers, forms and framing,
   preserve the validator's same-origin camera permission and retain the OSM
   and SVG fallbacks.
3. **I2 — Restore independent credit recovery.** Keep compact inline credits
   and the existing cancellable request flow. Use one automatic retry for a
   transient failure, with the existing 10-second timeout per attempt.
   Cancel on leaving and ensure credit recovery does not reload the network
   or vehicles. Cover transient failure, bounded persistent failure and
   cancellation. Carry the prior T040 real legacy result at `7658921` into
   the PR description and review evidence.
4. **I3 — Correct terminal departures.** Use ordered trip positions and the
   terminal rule used by StationDepartures. Exclude the terminal occurrence
   from StopSchedule's next departures. Keep its arrival and timestamp in
   the details and retain earlier departures when a trip visits the same
   stop again. Add a regression for both occurrences.

### Publication and acceptance

- **V1.** Run the [integrated validation guide](quickstart.md#pr-117-integrated-validation).
  Verify the diff and tested SHA. Update PR #117 to target develop after the
  scope and checks are verified. Preserve its discussion and original head.
  If publication requires rewriting remote history, obtain authorization
  and use force-push protection. Check the resulting base and CI and verify
  the downstream #118 refs without silently rewriting or retargeting them.
- **C1 — Constitution III and V.** Bring the completed T037 chronology and
  revision-linked T047–T048 results to Simão, André and Miguel for documented
  disposition. Record any deviation in the PR and any lasting deviation in
  an ADR. Obtain independent compliance review of the final diff and
  evidence under T049. Earlier tests and reviews do not establish prior
  agreement. Keep merge blocked until the human decision, review and CI pass.
- **T050.** Reconcile the team-plan status with evidence for this revision.
  Record Built after the required merge and checks, and Dev after actual
  development verification. Record exact source/image revisions, commands,
  results and limitations in the AI evidence log.

## 009b purchase and wallet remediation for PR #118

**Scope.** FR-03, FR-42, FR-46 and NFR-03. Preserve the existing React
frontend, the 002 authentication flow and the 006/006b producer APIs.
This increment covers single-ride demonstration purchases and the
authenticated passenger wallet. QR stays in its own increment.

**Technical context.** The checkout stores the unresolved intent per
passenger in session storage. It queries the order by its idempotency
key, sends the original purchase when the query returns 404 and refreshes
the wallet on issuance. Keep the 12-second purchase request timeout and
4-second polling interval. The wallet paginates locally over the newest
100 tickets returned by the existing API.

### Phase 0 — Establish the baseline

1. Recheck the live PR metadata, approvals, CI and remote refs before
   integration. The analysis observed head `43b91cd`, the old 009a base
   `a876a36`, merged develop `e45908c`, conflicts and successful CI
   `47542320544` on the old head. Preserve the existing PR discussion.
2. Use GitButler and an isolated checkout of current develop. Reconcile
   the purchase and wallet changes from the scoped commit with the merged
   auth, map, staff and validator code. Inspect the resulting diff against
   develop. Record the original head and check the remote before publishing.
   If a protected rewrite is needed, obtain authorization for #118.

### Phase 1 — Correct and verify purchase recovery

1. If saving the pending intent fails, display an accessible error and
   withhold order requests. Keep purchase available for a later attempt.
   Test the error, zero order requests and recovery when storage works.
2. Preserve same-key retries after a missing order. Add the complementary
   lost-response regression where the order exists. Assert the original
   key, no second POST, eventual issuance, wallet refresh and one displayed
   ticket. Cover the pending and paid states on the path to issuance.
3. Execute the [PR #118 validation guide](quickstart-pr118.md) against the
   integrated revision. Run the existing auth and access regressions.
   Verify successful, declined and slow purchases against real core and
   mock payment services. Record the checks in the evidence log.

**Design references.** See [research](research-pr118.md),
[consumer data model](data-model-pr118.md) and
[contract mapping](contracts/pr118-purchase-wallet.md).

**Constitution and merge gate.** Principles I and III are satisfied by
retaining deployment boundaries and consuming the existing contracts.
Principles II, IV and V require linked acceptance evidence, recovery tests
and independent human review on the integrated revision. Change the
existing PR target to develop during authorized publication, verify the
final diff and mergeability, and require green CI and an independent
approval covering that revision. Earlier approvals and CI are historical
evidence. Record the wallet limit in the acceptance evidence. The merge
of this PR alone does not complete the entire 009b milestone.
