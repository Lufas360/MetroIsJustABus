# Tasks: Staff disruption console

**Input**: [spec.md](spec.md), [plan.md](plan.md), [backend contract](contracts/backend.md)  
**Status**: Local module implemented under the 2026-12-05 owner authorization. Shared assembly and independent implementation PR review remain pending. [Decision brief](plan-review.md).

## Format and Path Conventions

Use `Tnnn [P?] [USn?]` with repository-relative paths. Tasks in the same feature share state and files, so they are sequenced. Parallelism is across feature packages.

## Phase 1 - Setup

- [x] T001 Record the owner's implementation authorization and recheck the draft against the current backend and constitution. Record independent PR review and formal workflow approvals as pending.

## Phase 2 - Foundation

- [x] T002 In `web/src/admin/disruptions/api.ts`, type responses/errors, add consumer fixtures and shape the injected authenticated request interface in coordination with the [shared integration owner](handoff.md#shared-shell-assembly). Keep this module independently testable.

## Phase 3 - User Story 1 (P1)

**Independent test**: Open a staff list seeded with both origins and multiple statuses, filter, page and open detail.

- [x] T003 [US1] Add staff list, filters, lag, opaque paging and detail/history with stale read protection and authorization/error coverage (F1). Files: `web/src/admin/disruptions/DisruptionsPage.tsx`, `web/src/admin/disruptions/api.ts`, `web/src/admin/disruptions/DisruptionsPage.test.tsx`.

## Phase 4 - User Story 2 (P2)

**Independent test**: Create an operator disruption with two scopes, then inspect staff detail and passenger visibility.

- [x] T004 [US2] Add create with planned-ID lookup, offset-aware period and frozen same-account create intent. Cover duplicate-click, reply loss, key conflict and validation (F2). Files: `web/src/admin/disruptions/DisruptionForm.tsx`, `web/src/admin/disruptions/api.ts`, `web/src/admin/disruptions/DisruptionsPage.test.tsx`.

## Phase 5 - User Story 3 (P3)

**Independent test**: Use an automatic and a closed record plus two clients with the same version.

- [x] T005 [US3] Add versioned edit, explicit reopening, close/dismiss, current/newer detail links and timeout reconciliation. Test takeover, draft retention and repeated transitions (F3). Files: `web/src/admin/disruptions/DisruptionForm.tsx`, `web/src/admin/disruptions/DisruptionDetail.tsx`, `web/src/admin/disruptions/api.ts`, `web/src/admin/disruptions/DisruptionsPage.test.tsx`.

## Final Phase - Integration and validation

- [ ] T006 After the focused #59 shell/fleet/device forward-port is integrated, give that shared owner the module entry, minimum role and proposed path. The shared owner wires `web/src/App.tsx` and `web/src/admin/` shell files once, and runs its real-router tests for deep links, sign-in and logout.
- [ ] T007 Run [quickstart.md](quickstart.md), cover each acceptance scenario, capture actual command outcomes and supply the evidence row to the owner of `docs/evidence/ai-log.csv`. Complete independent review and record blocked checks explicitly.

## Dependencies and execution order

T001 → T002 → feature stories in priority order → shared-app integration → verification. The page module and tests can be exercised against an injected transport while the focused #59 forward-port is in progress. Use a disposable running stack per worker/project or serialize shared fixture mutations. [Handoff](handoff.md).
