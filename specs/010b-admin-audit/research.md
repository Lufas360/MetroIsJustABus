# Research and Clarifications: Administrator audit page

Draft source analysis recorded 2026-12-05. Branch `Lufas360/metro-admin-speckit` at verified `origin/develop` SHA `50914df41b4d05354372de08b7843a4a749dded9`. [Backend contract reconciliation](contracts/backend.md) and [read-only draft #59 comparison](handoff.md).

- Use read-only typed projections, handling absent values and merged event kinds. Do not query account/device APIs for audit labels.
- Keep audit filters in memory. Treat privileged denial as a state purge. Preserve Europe/Lisbon offset from the response, and keep server paging order.

Review exact filter presentation and projection privacy. No backend gap blocks the requested admin audit view; full network before/after details would require another producer contract and are excluded.

The user selected focused reuse of draft #59 on `develop` with its existing fleet and device behavior. A single shared owner ports and adapts the reviewed admin change. This scope decision leaves independent Spec and Plan approvals pending. [Decision and integration sequence](handoff.md).

On 2026-12-05 the owner approved the slice's scope. That resolves the owner scope question and advances the manual clarification record. [Exact approval and pending gates](plan-review.md).

The current drafts apply the local specify, clarify, plan and tasks templates by hand and use the analyze criteria for a draft consistency check. Formal workflow execution remains gated. [Review status and analysis](handoff.md).
