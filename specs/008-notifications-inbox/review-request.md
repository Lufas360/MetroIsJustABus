# Review Request: 008 Notifications Inbox

**Status**: Draft; no approval is claimed.
**Feature owner**: Ivo
**Requirements**: FR-06, FR-07, FR-32..35, FR-43, NFR-01/02/03/09/10/13

## Shared Decision Record Requires Approval

Only proposed D-19, D-20, D-21, and D-22 are in the shared
[`docs/requirements.md`](../../docs/requirements.md) decision log. They are Ivo's 008 proposals,
not approved decisions; 005 producer semantics for D-20 are specified in PR #90, while affected-
owner approval remains pending; D-22 is pending 011. Their rationale is in
[research.md](research.md). **Affected owners must review and approve these shared proposals
before the Plan gate.** The read-state, canonical-route, and duplicate-subscription choices remain
in this feature's `spec.md` Clarifications and `research.md`, labelled **extra decisions, not in the shared decision log**; review them as
part of the 008 API/consumer contract, not as shared requirements decisions. Please record
disagreement or revisions; the feature spec restating a proposal is not approval.

| Reviewer / feature | Proposal or feature-level decision | Required review |
| --- | --- | --- |
| Simão / 005 | Proposed D-20; producer contract in PR #90 | Review/approve published active, closed, and dismissed changes, optional `starts_at`/`ends_at`, and trip-scope IDs against 001; confirm the 008 notification copy. |
| Miguel / 011 | Proposed D-22 (pending 011) | Confirm `Renewed`, `RetryScheduled`, and `Expired` event meanings and whether retry notices are user-visible. |
| Miguel / 002 | Feature-level extra decisions | Review the mark-read route, passenger-only access and ownership behavior, canonical route families, and duplicate subscribe/delete semantics in the access matrix. |
| André / 009c | Proposed D-19, D-21; feature-level extra decisions | Confirm subscription-only preferences, that read-state UI timing is 009c-owned, stream-first catch-up and separate recovery checkpoint, HTTP/SSE deduplication, periodic reconciliation, commit-safe cursor ordering, bearer-authenticated SSE expiry/sign-in behavior, existing route paths, and idempotent retry expectations. |
| Affected owners / team | Proposed D-19, D-20, D-21, D-22 | Review the recorded rationales and approve or request changes to the shared requirements proposals. |

## Contract and Plan Reviews

1. **Simão / 005 producer**: Review the 005 contract in PR #90 for `DisruptionChanged` active
   creation/edits, `Closed`/`Dismissed` publication, optional timing fields, and exact 001 trip
   scope identifiers. Approve proposed D-20 and the notification-copy rules in
   `contracts/events.md`.
2. **Miguel / 011 producer**: Confirm `PassRenewal` ownership and outcome semantics. The 008
   draft notifies on `Renewed` and `Expired`, not `RetryScheduled`; decide explicitly if a
   retry event should be passenger-visible. Approve proposed D-22 and `contracts/events.md`.
3. **Miguel / 002 access contract**: Review the changed
   `specs/002-auth-roles-devices/contracts/access-matrix.md`, including
   `POST /api/v1/notifications/{id}/read`, passenger-only role check, verified session `sub`,
   and same `404` result for absent/non-owned items. Review the feature-level extra decisions.
4. **André / 009c consumer**: Review the inbox response, account-bound `delivery_sequence`
   cursor, stream-first catch-up, separate recovery checkpoint, HTTP/SSE deduplication, periodic
   reconciliation, SSE expiry/401 sign-in behavior, bearer-header-capable browser client,
   subscription-only preferences, and read-state UI boundary. Add 009c client tests for catch-up
   during pagination, notification-id deduplication, checkpoint advancement/empty pages,
   connected-stream dropped-frame recovery, and terminal retry/sign-in behavior on expiry.
   Review proposed D-19 and D-21 plus the feature-level extra decisions.
5. **Independent reviewer**: Check constitution compliance, transaction/idempotency behavior,
   outage/recovery tests, and evidence-log accuracy.

## Feature-Owner Clarifications

The [008 spec](spec.md) and [research](research.md) explain the effect of each proposal and
feature-level decision on behavior and contracts. Reviewers should approve proposed shared
decisions D-19, D-20, D-21, and D-22 in `docs/requirements.md`; the extra decisions are not
shared decision-log entries. The team-plan file was intentionally left unchanged. Its
Spec/Plan/Built boxes remain governed by their existing definitions.

## Review Checklist

- [ ] Review each FR and success criterion against `docs/requirements.md`.
- [ ] Approve proposed D-19, D-20, D-21, and D-22 in `docs/requirements.md`; review
  the feature-level extra decisions in the 008 contracts.
- [ ] Confirm producer/consumer event contract versions and payloads.
- [ ] Confirm API paths/access rules against the changed 002 matrix and nginx proxy.
- [ ] Confirm event transaction, redelivery, and failure behavior.
- [ ] Confirm implementation dependencies and whether any scope item needs to change; the
  team plan remains unchanged.
