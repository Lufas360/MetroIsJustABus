# Research and Clarifications: Staff disruption console

Draft source analysis recorded 2026-12-05 on branch `Lufas360/metro-admin-speckit` at `50914df41b4d05354372de08b7843a4a749dded9`. Implementation rechecked against linked-worktree and current live `develop` at `3b7d41dfd5c999f65e2079174c66305d5ddf6211`. The shared plan was read in the planning worktree's `specs/admin-console-integration.md`. [Backend contract reconciliation](contracts/backend.md).

- Read staff DTOs and history instead of inferring lifecycle from public disruptions. Use same-key user retry only for frozen create; reconcile all other writes through detail.
- Use the current staff form, list and rows to explain whether the automatic worker is behind, preserve immutable origin, and present dismiss as final. No optimistic status change.

Review the proposed filter presentation, close/reopen affordance and same-account replay behavior. No producer-side clarification is needed for the planned operations.

The user selected focused reuse of draft #59 on `develop` with its existing fleet and device behavior. A single shared owner ports and adapts the admin change. [Decision and assembly](handoff.md).

On 2026-12-05 the owner approved the slice's scope. That resolves the owner scope question and advances the manual clarification record. [Exact approval and pending gates](plan-review.md).

The drafts apply the local specify, clarify, plan and tasks templates by hand and use the analyze criteria for a draft consistency check. Owner authorization covers this local implementation. Formal workflow execution and independent review remain unrecorded. [Validation](validation.md).
