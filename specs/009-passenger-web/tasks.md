# Tasks: passenger web public browsing implementation

Implementation record started 2026-11-14 and reconciled 2026-12-06.
Implementation branch is 009-passenger-web-impl, stacked on #63.
The earlier append-only development notes are consolidated here; their actual
checks, corrections and human steering remain in docs/evidence/ai-log.csv and Git
history. Completed local tasks are not complete feature Built/Dev approvals.

## Implementation history and local checks

- [x] T001 Inspect scaffold, 001 contract and dependency tracker.
- [x] T002 Specify the bounded first browsing increment.
- [x] T003 Initial browsing review: Simao and Solays approved #63 on 2026-11-14.
  This does not approve later implementation extensions or resolve other owners' gates.
- [x] T004 Mirror consumed network DTOs and extend the HTTP client.
- [x] T005 Implement public line/variant/ordered-stop browsing with attributions.
- [x] T006 Test selection, errors, retries, obsolete responses and empty states.
- [x] T007 Run local web/workspace/container/browser checks; see evidence for each
  source state, failures, environmental limits and checks not run.
- [x] T008 Record Andre's actual interface feedback and corrections. Independent
  code review is still pending and is not inferred from his steering.
- [x] T009-T014 Add stop/date schedules, static map geometry and readiness handling,
  API colors, safe stop popups, directional platforms and Portuguese explanation.
- [x] T015-T021 Add encoded map-to-schedule links, URL validation/restoration and
  actual-browser checks, with line/variant/stop selection reset.
- [x] T022-T025 Add direct origin/destination service-date search; match ordered
  stops within one dated trip, preserve midnight dates and distinguish missing data.
- [x] T026 Record the 2026-12-05 Chrome comparison at Coimbra B for S1 Coimbra B
  to Serpins. All six displayed arrival/departure pairs matched the local Compose
  API. The evidence records the row count and comparison result. Raw values and
  classifications as distinct, null or omitted are unverified. Separate frontend
  fixtures for distinct and missing arrivals are recorded in
  `docs/evidence/ai-log.csv`. See T038–T040 and T046 for the remaining checks.
- [x] T027 Prepare 004 vehicle fields, native SSE snapshots/upserts, polling recovery,
  signed-delay labels, stale aging and yellow/gray SVG bus symbols.
  The #69 correction below supersedes browser-clock aging.
- [x] T028 Validate transport errors, duplicate updates, obsolete polls, reconnect,
  missing snapshot, strict 30-second threshold and unmount against frontend fixtures.
  The threshold fixture describes the historical frontend approach. The #69
  correction and T048 verify rendering from the server flag, and T047 tracks
  the producer threshold.
- [x] T030 Use a local SVG bus instead of circles; retain gray last-known positions.
- [x] T031-T032 Implement and check Andre's intermediate below-map flow; superseded
  by the right-panel layout below, not a second active design.
- [x] T033 Replace that layout with map-left/right-panel browsing and an accessible
  hour/minute departure board; retain arrival details, seconds and next-day dates.
- [x] T034 Validate the final board and reset behavior: 78 frontend tests; Chrome/API
  comparison for 9 Coimbra B to Serpins departures; desktop no page scroll, mobile
  390px no horizontal overflow. Source state and full checks are in the evidence log.
- [x] T035 Consolidate spec, plan and defense guide around the final implementation;
  preserve historical evidence and keep backend/agent settings out of this PR.
- [x] T036 Validate the updated-main source state, commit the selected frontend
  files/evidence and publish a dependent draft PR with actual check results.

## Review history

### PR #69 review corrections (2026-11-16)

- [x] Follow Simao's suggestion: render server-owned stale from polls and SSE;
  remove browser wall-clock aging. Tests cover fast/slow clocks, clock changes,
  stale-only events and failed polling followed by recovery.
- [x] Address Miguel's ambiguity feedback with an explicit duplicate-name message
  asking for another uniquely named stop. DOM tests cover both inputs, no trip
  request on ambiguity and recovery. Choosing between duplicate names by ID remains
  outside this correction; the frontend never chooses an arbitrary match.
### Targeted verification on 2026-12-06

The six suites listed in [quickstart.md](quickstart.md) passed 65 frontend tests.
Their coverage includes network and search timeout/retry, cancellation and stale
responses, candidate HTTP failure and recovery, existing arrival fixtures, schedule
and geometry cases, and vehicle fixtures. The run did not establish exact retry
request counts, the dedicated mixed-timetable case, real-backend arrival variants,
the producer staleness boundary or real 004 browser integration.

## Contract evidence and ownership

- [x] T037 Audit the chronology and scope of #64, #65, #66 and #69
  (NFR-02, Constitution III). The documented 009 approval follows the frontend
  patch. Earlier agreement is unverified. The
  [chronology audit](plan.md#t037-chronology-audit) and `docs/evidence/ai-log.csv`
  record sources and missing evidence. Owner disposition and independent
  compliance review remain pending under T049.

## US1 — Network browsing and stop schedules

- [x] T038 [P] [US1] With the #64 producer owner, run
  `crates/contracts/tests/network_contract.rs` and
  `services/core-api/tests/network_trips.rs` as described in
  [quickstart.md](quickstart.md#producer-tests). Record revision and results for
  distinct arrivals, explicit null keys, legacy omission on decode, and the unchanged
  departure fields on the trip routes (FR-01, FR-01.4, NFR-02, NFR-11).
- [x] T039 [US1] Using an owner-approved controlled dataset in disposable Compose,
  capture real `/api/v1/trips` responses by stop and line for a distinct arrival
  and a null arrival (FR-01, FR-01.4, NFR-02, NFR-11). Record raw fields, revisions,
  trip and stop IDs, service date and browser comparison through nginx using
  [quickstart.md](quickstart.md#remaining-browser-integration). Confirm the board
  keeps departure and shows distinct arrival separately, and direct search uses
  arrival for duration. Confirm both unknown arrival keys are present and null,
  and the board shows arrival unavailable while search uses a provisional
  departure-based destination time and duration.
- [x] T040 [US1] Run the same browser checks against a compatible older backend
  revision that omits both arrival keys (FR-01.4, NFR-02). Capture the real response
  and confirm the same behavior as explicit null. Start with the #89 revision
  in [quickstart.md](quickstart.md#remaining-browser-integration). If a compatible
  revision is unavailable, record the attempted revision and blocker. Submit
  the intercepted browser result and T038's distinct producer-side decoding
  result to T049 for omitted-field compatibility review. Record real
  legacy-backend integration as unverified in `docs/evidence/ai-log.csv`.
  The real pre-001b revision `7658921` passed through nginx without response
  interception. See `docs/evidence/ai-log.csv`.
- [x] T041 [P] [US1] Run and extend where needed
  `web/src/pages/MapPage.test.tsx` and `web/src/pages/NetworkPage.test.tsx`
  (FR-01, NFR-03, NFR-10, Constitution IV). Assert a stalled load aborts at
  10 seconds, selection changes and unmount abort outstanding work, and late
  responses cannot replace current results. Verify a failed line detail withholds
  the full map, retry restores it, and attribution or vehicle failure leaves
  successful static browsing available.
- [x] T042 [US1] Run a keyboard-only browser walkthrough and record results in
  `docs/evidence/ai-log.csv` (FR-01, FR-01.3, FR-01.4). Reach and operate the
  line, variant, stop, date, retry and details controls, verify visible focus and
  accessible names, and inspect accessible loading and error messages. Verify the
  departure table exposes Hour and Minutes headers and the expanded details can be
  reached and operated by keyboard.
- [x] T043 [US1] Verify acceptance in `web/src/pages/MapPage.test.tsx` and
  `web/src/pages/Schedule.test.tsx` (FR-01.2, FR-01.3, FR-01.4, FR-01.5). Provide a variant with a
  missing shape and confirm the notice, retention of available geometry and stops,
  and absence of an invented route. Provide API day-type and official/derived
  timetable values and assert the corresponding labels are visible.

## US2 — Direct search

When a candidate succeeds with valid trips and another succeeds with
`no_timetable`, display the valid trips and name the unavailable lines separately.
An HTTP or transport failure fails the search as a whole.

- [x] T044 [US2] Extend `web/src/pages/JourneyPage.test.tsx` for direct-search
  resilience (FR-01, NFR-03, Constitution IV). Submit a search with N candidates.
  Let at least one return trips and fail another with HTTP 503 or a transport
  error. Assert a retryable error and no results list. On retry, restore the failing
  route and assert exactly N additional candidate requests, one per line for the
  original submitted search date, with results still scoped to the original
  origin and destination. After all requests succeed, assert the complete list.
  Cover a candidate stalled at 10 seconds and successful retry, and changing the
  input or leaving while requests are pending, including ignored late completions.
- [x] T045 [US2] Add a dedicated mixed-success case in
  `web/src/pages/JourneyPage.test.tsx` (FR-01, FR-01.4). Return valid direct trips
  for one line and a successful `no_timetable` response for another. Assert the
  valid trips appear, the notice names the unavailable line, and the search shows
  no request error. Keep it separate from T044's failure cases.
- [x] T046 [US2] Run the #64 consumer checks in `web/src/pages/Schedule.test.tsx`,
  `web/src/pages/JourneyPage.test.tsx` and `web/src/pages/directJourneys.test.ts`
  (FR-01.4, NFR-02, NFR-11). Verify distinct, explicit null and omitted arrival
  pairs at the serialized JSON boundary, including the provisional label and duration
  when arrival is missing. Add any missing assertions and record fixture results
  independently of T039–T040.

## US3 — Live vehicles

- [x] T047 [P] [US3] With the 004 producer owner, run the revision-matched
  `services/core-api/tests/live/` suite on disposable PostgreSQL (FR-10, FR-13,
  FR-15, NFR-02, NFR-03). Record initial snapshot, vehicle updates, resync and
  HTTP error contract results. Verify that the producer's `stale` flag is false
  at 30 seconds and true just beyond 30 seconds. Obtain owner-side coverage if the
  exact boundary is missing. Record the producer revision and results in
  `docs/evidence/ai-log.csv`.
- [x] T048 [US3] Run the 004 consumer tests in
  `web/src/api/useVehicles.test.tsx` and `web/src/pages/MapPage.test.tsx`
  (FR-10, FR-13, FR-15, NFR-02, NFR-03, NFR-10). Verify snapshot replacement,
  duplicate upserts, signed delay updates, and rendering of server-supplied
  `stale` from SSE and polling even when the browser clock changes. Confirm
  transport failure preserves the latest server flag and marker, and a fresh
  poll or snapshot restores updates. Record fixture revision and results.
- [x] T029 [US3] Validate activated #65/#66 routes through nginx on a named
  Compose stack after T047–T048 (FR-10, FR-13, FR-15, NFR-02, NFR-03, NFR-10).
  Follow [quickstart.md](quickstart.md#remaining-browser-integration) and record
  revisions and browser/network observations for the initial snapshot, a delay-only
  vehicle update, server staleness, fallback polling and fresh-snapshot recovery.
  The isolated `metro-009-validation` run and revisions are recorded in
  `docs/evidence/ai-log.csv`.

## Acceptance, dependencies and later scope

- [ ] T049 Obtain independent review of the implementation and extended 009 scope
  (PROC-01, Constitution I–V). Verify independent deployment, contract chronology and owner evidence
  from T037, results for T038–T048 and T029, requirement linkage and actual checks
  in `docs/evidence/ai-log.csv`. Obtain affected-owner disposition for the live
  chronology, justify the deviation in the PR description and record any
  lasting deviation in an ADR. For T040, review real integration evidence when
  available. Otherwise verify the documented blocker and revision-linked T038
  and intercepted browser results for omitted-field compatibility. Keep actual
  legacy integration unverified and refer any separate real-integration
  requirement to affected owners. The initial #63 approvals cover the original
  browsing increment.
- [ ] T050 Record 009a Built only after the full required implementation is merged
  with required checks, CI and evidence, including T049. Record actual formatting,
  Clippy, unit/doc, process integration and relevant container results from
  `README.md`, including any environment-blocked checks as unverified. Record Dev only after
  verification on the actual development deployment. Link actual runs and probes
  in `docs/evidence/ai-log.csv` (PROC-01, Constitution II and V).

US1 static browsing can be validated independently as the original browsing
increment. US2 uses the same network catalog, and US3 transport can be validated
independently of static browsing. Tasks marked [P] use separate test files and
can run in parallel. Use the actual producer results and consumer results when
reviewing integration evidence. T049 gates acceptance and precedes T050.

Future scope remains 009b account, purchase and QR after 002/006/007, 009c
subscriptions and inbox after 008 Plan, and 009d passes, occupancy and remaining
timezone flows after 011/012 Plan.

No backend, source data, migration, shared contract, deployment or teammate-owned
feature change is part of this implementation.

Publication validation:395 Rust tests and workspace build passed on updated main;
Python76 produced71 passes,1 failure3 errors in the Windows/Bash deployment
harness, and1 skipped opt-in persistence case. All12 service tests passed.
These limitations are disclosed in the draft; no teammate-owned fix is attempted.

## 009b — Authentication increment

The authoritative A001–A008 history and the FR-42, FR-43, NFR-02 and NFR-03
checks are linked from [authentication.md](authentication.md#local-progress).

- [x] A006 Independent review of the authentication increment. Simão approved
  the reconciled PR #116 revision 699ef51 on 2026-12-07. GitHub Actions #451
  passed and the PR was merged into develop at 980beec. This closes the
  authentication review only. Purchase, wallet and QR have separate acceptance.

Evidence: [review](https://github.com/Lufas360/MetroIsJustABus/pull/116#pullrequestreview-6225262135),
[CI](https://github.com/Lufas360/MetroIsJustABus/actions/runs/47864079060), and
[merged PR](https://github.com/Lufas360/MetroIsJustABus/pull/116).

## PR #117 integration remediation

- [x] T051 Reconcile the passenger changes on develop while preserving the
  authentication, staff console, validator and audited dependency fixes (I1).
- [x] T052 Restore bounded credit recovery and exclude terminal occurrences
  from upcoming departures. Preserve the real T040 evidence (I2, I3).
- [x] T053 Apply the targeted CSP change and verify the integrated frontend
  build and Rust/process checks (V2, V1). See the evidence log for browser
  results and limitations.
- [ ] T054 Verify the required CI checks on the published revision and record
  independent review and the affected-owner disposition under T049 (C1).

## 009b — PR #118 purchase and wallet remediation

- [x] T055 Port the scoped checkout and wallet changes to develop and inspect the resulting diff (FR-03, FR-42, FR-46).
- [x] T056 Guard order submission when storage fails and verify recovery of an existing order after a lost response (NFR-03).
- [ ] T057 Complete the integrated validation in [the PR #118 guide](quickstart-pr118.md) and record results (FR-03, FR-42, FR-46, NFR-03).
- [ ] T058 Verify develop as PR base, mergeability, green CI and independent approval covering the final revision (PROC-01).
