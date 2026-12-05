# Tasks: Administrator audit page

**Input**: [spec.md](spec.md), [plan.md](plan.md), [backend contract](contracts/backend.md)  
**Status**: Implemented locally on 2026-12-05 under the owner direction in [handoff.md](handoff.md). Formal named `review-spec`, contract/constitution Plan review and workflow `review-plan` are pending. [Decision brief](plan-review.md).

## Format and Path Conventions

Use `Tnnn [P?] [USn?]` with repository-relative paths. Tasks in the same feature share state and files, so they are sequenced. Parallelism is across feature packages.

## Phase 1 - Setup

- [ ] T001 Confirm recorded named reviewer approval of the spec at `review-spec`, then Plan contract/constitution review and `review-plan` in `specs/010b-admin-audit/spec.md` and `specs/010b-admin-audit/plan.md`. Resolve open acceptance questions first.

## Phase 2 - Foundation

- [x] T002 In `web/src/admin/audit/api.ts`, type responses/errors, add consumer fixtures and shape the injected authenticated request interface in coordination with the [shared integration owner](handoff.md). Keep this module independently testable.

## Phase 3 - User Story 1 (P1)

**Independent test**: Sign in as admin and view a mixed set of security, disruption and network entries.

- [x] T003 [US1] Fetch and render the typed read model with protected entry and projection privacy. Test both direct and permitted access, optional fields, DST offsets and merged event kinds (F1, F2). Files: `web/src/admin/audit/AuditPage.tsx`, `web/src/admin/audit/api.ts`, `web/src/admin/audit/AuditPage.test.tsx`.

## Phase 4 - User Story 2 (P2)

**Independent test**: Apply combined filters to a multi-page fixture and recover from a failed subsequent fetch.

- [x] T004 [US2] Implement combined filters, reset, cursor traversal and retry. Test late responses, duplicate paging and failed next-page fetches, 422, 503 and session purge (F1, F3). Files: `web/src/admin/audit/AuditFilters.tsx`, `web/src/admin/audit/AuditPage.tsx`, `web/src/admin/audit/api.ts`, `web/src/admin/audit/AuditPage.test.tsx`.

## Final Phase - Integration and validation

- [x] T005 Wire the administrator-only audit page into the focused #59 shell/fleet/device forward-port in the isolated worktree. Run real-router tests for the audit deep link, sign-in and session teardown. Supply the shell and audit review boundaries in [handoff.md](handoff.md).
- [ ] T006 Run [quickstart.md](quickstart.md), cover each acceptance scenario, capture actual command outcomes and supply the evidence row to the owner of `docs/evidence/ai-log.csv`. Complete independent review and record blocked checks explicitly.

## Dependencies and execution order

Owner authorization allowed T002 → feature stories in priority order → shared-app integration → verification. T001 remains open for formal reviews and workflow records. The page module and tests can be exercised against an injected transport while the focused #59 forward-port is in progress. Use a disposable running stack per worker/project or serialize shared fixture mutations. [Handoff](handoff.md).
