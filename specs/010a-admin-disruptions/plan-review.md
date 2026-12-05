# Plan Decision Brief — Staff disruption console

**Prepared** 2026-12-05. Owner-authorized implementation. Teammate review on the implementation PR is pending. [Specification](spec.md) · [Plan](plan.md).

## Scope approval recorded

> disruptions: operators and admins can list, create, edit, close, and dismiss disruptions using the merged API — Approve

Source is the owner approval relayed from the Orca coordinator chat on 2026-12-05. In dispatch `ctx_5b17f7a47b72` the coordinator relayed the 010 owner's instruction to begin all three implementation scopes now, with teammate review on the implementation PRs. This replaces separate pre-implementation reviewer scheduling for this task. The team tracker and checklist remain pending for independent review. No formal `review-spec` or `review-plan` submission was recorded.

## Implementation PR review

Review the consumer use of the merged 005/PR #93 staff API for operator and administrator roles. Check collection/detail, `POST` with a stable idempotency key and payload across retries, versioned `PUT`/close/dismiss, conflict reconciliation and failure/privacy tests. Confirm the constitution check and the shared #59 shell transport, including the idempotency header.

## Reviewers and dispatch

Simão (005 and network/core owner) is a suitable candidate for the named spec reviewer and the 010a Plan review. Miguel can check the 002 staff access seam if needed. These are suggested reviewers. The team names the actual reviewer.

The [focused #59 prerequisite](handoff.md#shared-shell-assembly) preserves the fleet/device work and the original draft and ports the relevant shell changes onto `develop`. One shared owner carries routing, role and session behavior, shared transport and parity tests. André (web) is a suitable reviewer for the shell. Miguel (002) can verify the access seam.

The 010a module uses injected transport against the merged contract. Its real-route acceptance follows the shell and module integration and has no dependency on the 010c search producer. [Execution handoff](handoff.md).
