# Tasks: Staff network and schedule editing

**Input**: [spec.md](spec.md), [plan.md](plan.md), [merged detail/mutations](contracts/backend.md), [staff search proposal](contracts/staff-search-proposal.md), [producer dependency](backend-dependency.md)  
**Status**: Implementation authorized on 2026-12-05. Independent review will take place on the implementation PRs. [Handoff](handoff.md).

## Format and Path Conventions

Use `Tnnn [P?] [USn?]` with repository-relative paths. Tasks in the same feature share state and files, so they are sequenced. Parallelism is across feature packages.

## Phase 1 - Setup

- [x] T001 Record the owner’s instruction to begin implementation and confirm the search contract and shared transport seam. Independent spec, Plan, contract and implementation PR review remain pending.

## Phase 2 - Foundation

- [x] T002 In `web/src/admin/network/api.ts`, type merged detail/write and newly approved search responses/errors, add shared producer-consumer fixtures and shape the injected authenticated request interface in coordination with the [shared integration owner](handoff.md). Keep this module independently testable.

## Phase 3 - User Story 1 (P1)

**Independent test**: Find publicly visible, retired and otherwise unlisted examples across all five kinds without an ID, browse over multiple pages and open detail.

- [x] T003 [US1] Build inventory browsing, text and structured filters, cursor traversal and authenticated detail. Exercise retired and otherwise unlisted records, query reset, stale responses, same-cursor retry, empty/unavailable/invalid states and permission coverage (F1). Files: `web/src/admin/network/NetworkPage.tsx`, `web/src/admin/network/api.ts`, `web/src/admin/network/NetworkPage.test.tsx`.

## Phase 4 - User Story 2 (P2)

**Independent test**: Create a line and stops, edit them and create a valid staff variant, then exercise stale and invalid edits.

- [x] T004 [US2] Add shared mutation/reconciliation state and the line, stop and variant editors. Verify version conflicts, duplicate and timeout recovery, and structured validation/geometry rules (F2). Files: `web/src/admin/network/NetworkForm.tsx`, `web/src/admin/network/api.ts`, `web/src/admin/network/NetworkPage.test.tsx`.

## Phase 5 - User Story 3 (P3)

**Independent test**: Use a trip with nullable arrival and an after-midnight departure, then retire it and check dependent records.

- [x] T005 [US3] Add timetable and trip editing, 24+ hour/null-arrival inputs, dependency links, retirement and explicit replacement progress. Reuse typed mutation state and cover in-use, timeout and schedule identity rules (F2, F3). Files: `web/src/admin/network/NetworkForm.tsx` and `ReplacementSteps.tsx`, `web/src/admin/network/NetworkPage.tsx`, `web/src/admin/network/api.ts`, `web/src/admin/network/NetworkPage.test.tsx`.

## Final Phase - Integration and validation

- [ ] T006 Once B004 and the focused #59 forward-port are in the integration base, give the shared integration owner the module entry, minimum role and proposed path. The shared owner wires `web/src/App.tsx` and `web/src/admin/` shell files once, and runs its real-router tests for deep links, sign-in and logout.
- [ ] T007 Run [quickstart.md](quickstart.md), run real browser-to-core search against disposable complete and paginated fixtures, cover each acceptance scenario, capture actual command outcomes and supply the evidence row to the owner of `docs/evidence/ai-log.csv`. Complete independent review and record blocked checks explicitly.

## Dependencies and execution order

T001 → T002 → feature stories in priority order → T006 → T007. After contract freeze, B002–B004 and the #59 forward-port proceed alongside T002–T005. Exercise the web module against an injected transport while the producer implements the approved search contract. Complete T006/T007 only with both producer and shell prerequisites integrated. Use a disposable running stack per worker/project or serialize shared fixture mutations. [Handoff](handoff.md).
