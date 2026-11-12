# Tasks: passenger web first increment

Status: proposed 2026-11-12; no implementation or human approval is claimed.
Scope: FR-01, FR-01.3 and NET-022 attribution consumption. See `spec.md` and `plan.md`.

- [x] T001 Inspect current web scaffold, network contract and project dependency tracker.
- [x] T002 Draft bounded acceptance criteria and implementation plan for line/stop browsing.
- [ ] T003 Obtain 009 spec/plan review under `docs/team-plan.md`; resolve the 001 Plan
  tracker inconsistency using the merged PR evidence. Record reviewer and actual decision.
- [ ] T004 After T003, mirror consumed network DTOs and extend the existing HTTP client.
- [ ] T005 Implement `/network`: line selection, variant selection, ordered stops,
  attributions, accessible loading/empty/error states and independent retry actions.
- [ ] T006 Validate UI interactions, including fast switching A to B with reversed
  response order, stale errors, unmount cleanup, 404, 503, empty results and retry.
  Verify that line markers use the API-provided colors and code/name remain visible.
- [ ] T007 Run the required README checks and a real Compose browser walkthrough;
  record results honestly, with unavailable checks marked unverified.
- [ ] T008 Review the diff with André, record actual human feedback in the evidence
  log, and prepare a focused PR through GitButler. Do not tick complete 009a or Dev.

Consistency review (document inspection, 2026-11-12): each proposed UI behavior is
covered by T004-T006; unchanged backend contracts supply the required fields; 004
is outside this increment. Human gates and runtime checks remain pending. No measured
performance or deployment result is claimed.
