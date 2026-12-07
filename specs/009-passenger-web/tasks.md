# Tasks: passenger web public browsing implementation

Updated 2026-11-14. Implementation branch: 009-passenger-web-impl, stacked on #63.
The earlier append-only development notes are consolidated here; their actual
checks, corrections and human steering remain in docs/evidence/ai-log.csv and Git
history. Completed local tasks are not complete feature Built/Dev approvals.

## Delivered locally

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
- [ ] T026 Validate separate arrival fields against the owners' real #64 backend
  after delivery; frontend optional fields/fallback are prepared without backend edits.
- [x] T027 Prepare 004 vehicle fields, native SSE snapshots/upserts, polling recovery,
  signed-delay labels, stale aging and yellow/gray SVG bus symbols.
- [x] T028 Validate transport errors, duplicate updates, obsolete polls, reconnect,
  missing snapshot, strict 30-second threshold and unmount against frontend fixtures.
- [ ] T029 Validate against real activated 004 routes after owners deliver #65/#66.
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

## Review and later work

### PR #69 review corrections (2026-11-16)

- [x] Follow Simao's suggestion: render server-owned stale from polls and SSE;
  remove browser wall-clock aging. Tests cover fast/slow clocks, clock changes,
  stale-only events and failed polling followed by recovery.
- [x] Address Miguel's ambiguity feedback with an explicit duplicate-name message
  asking for another uniquely named stop. DOM tests cover both inputs, no trip
  request on ambiguity and recovery. Choosing between duplicate names by ID remains
  outside this correction; the frontend never chooses an arbitrary match.
- [ ] T026/T029 remain pending real owner-delivered arrival/live routes. Review of
  projected DTO shapes is not runtime integration evidence.

- [ ] Independent review of the implementation and extended 009 scope; do not reuse
  #63's initial document approvals as blanket approval of this PR.
- [ ] Complete the applicable 004 contract/access review before calling live
  integration delivered. Optional arrival source semantics remain owner work in #64.
- [ ] Tick 009a Built only after the full required implementation is merged with
  tests/CI/evidence; Dev only after verification on the actual development deployment.
- [ ] 009b: account, purchase, QR after the corresponding 002/006/007 contracts.
- [ ] 009c: subscriptions and inbox after 008 Plan.
- [ ] 009d: passes, occupancy and remaining timezone flows after 011/012 Plan.

No backend, source data, migration, shared contract, deployment or teammate-owned
feature change is part of this implementation.

Publication validation:395 Rust tests and workspace build passed on updated main;
Python76 produced71 passes,1 failure3 errors in the Windows/Bash deployment
harness, and1 skipped opt-in persistence case. All12 service tests passed.
These limitations are disclosed in the draft; no teammate-owned fix is attempted.

## 009b authentication

The authoritative A001�A008 checklist and validation history are in
[authentication.md](authentication.md#local-progress). A001 links the 002
producer contract and access tests to the consumer. A002�A005 and A007�A008
cover FR-42, FR-43, NFR-02 and NFR-03. A006 gates independent review under
PROC-01. Use the #116 checks in [quickstart.md](quickstart.md) for the integrated
revision. Preserve the existing review gates for the public browsing slice.

### PR #116 remediation status

- [x] I1 Prepare the auth-only change on develop with the existing admin routes preserved.
- [x] C1 Link the 009b acceptance criteria and A001-A008 to requirements and the 002 contract.
- [x] G1 Run branch-local web checks and isolated browser/nginx validation.
- [ ] G1 Confirm the published revision, required CI and independent A006 review before acceptance.
