---
description: "Remaining implementation and acceptance tasks for 009c"
---

# Tasks — Passenger Notification Inbox (009c)

**Inputs** [Specification](spec.md), [plan](plan.md), [research](research.md),
[data model](data-model.md), [consumer contract](contracts/inbox.md), and
[validation guide](quickstart.md).

**Baseline** `009c-inbox-integration` at `03ce78c`. The branch already
contains the inbox, subscriptions and initial acceptance evidence.
The review branch is `009c-passenger-notification-inbox` (PR #150). The original phases retain their recorded results. Follow-up work from the review analysis is in Phases 6 to 8. Paths are repository-relative.
[P] identifies tasks that can proceed alongside another path.

## Phase 1 — Setup

- [X] T001 Map each SC-001 through SC-004 observation from revision `03ce78c` to its evidence in `docs/evidence/ai-log.csv`. Complete when the current baseline SHA, inherited passing cases, and cases requiring a new run are recorded.

## Phase 2 — Foundations

- [X] T002 Compare authenticated routing in `web/nginx.conf` and `web/src/api/inbox.ts` with `specs/008-notifications-inbox/contracts/http-api.md`. Record the route, bearer header, ready frame, status handling and any unresolved or agreed deviations in `specs/015-passenger-notification-inbox/contracts/inbox.md` before consumer changes.

## Phase 3 — US1 Follow a Service (P1)

**Independent test** Add and cancel each target kind as a passenger. Submit
the same line twice and verify a single entry. Reload after cancellation
and verify the entry is gone. Pending or failed server cancellation keeps the entry visible. Change a trip date and line and verify the
previous target cannot be submitted.

- [X] T003 [P] [US1] Add targeted cases in `web/src/pages/InboxPage.test.tsx` for repeated create returning one entry, a delayed stale catalog response, and selection reset on changes of trip date or line. Hold the cancellation response pending, then verify the entry is removed only after server success and stays removed after reload. A failed cancellation keeps the entry and offers recovery without a confirmation dialog.
- [X] T004 [P] [US1] Obtain confirmation of the additive dated-instance identity and planned-only policy from at least one of the 005 and 008 owners. Both owners were asked on PR #150. Record the owners, decision and date in `specs/015-passenger-notification-inbox/contracts/inbox.md`. Record the proposed versioned mapping in `specs/005-disruptions/contracts/events.md` and `specs/008-notifications-inbox/contracts/events.md`, preserving planned identities. Complete when the mapping and at least one owner confirmation are documented.
- [X] T005 [US1] Verify or fix subscription reconciliation and catalog invalidation in `web/src/pages/InboxPage.tsx` against T003. Apply `Subscription.id`, `Subscription.target_kind`, `Subscription.target_id`, `Catalog selection.kind`, `Catalog selection.line`, `Catalog selection.date` and `Catalog selection.target` in [data-model.md](data-model.md). Run the page suite and verify all T003 cases pass.
- [X] T006 [US1] Run US1 in `specs/015-passenger-notification-inbox/quickstart.md` with a synthetic passenger. Verify all three target kinds, duplicate submission, catalog reset, and removal only after server success followed by reload. Record pass or failure per case in `docs/evidence/ai-log.csv`.

## Phase 4 — US2 Receive and Read Notifications (P2)

**Independent test** Start with a pre-existing subscription. Create a
matching disruption, mark the notification read, reload, then interrupt
delivery and verify each missed item appears once. Switch or expire the
session and verify the old inbox disappears.

- [X] T007 [P] [US2] In `web/src/api/inbox.test.ts`, exercise split ready and notification frames, multiple valid payloads, malformed frames, stream HTTP `401`, `auth_expired`, and the typed `400 invalid_cursor` response. Assert the exact ready and notification signals, that malformed frames cannot advance a checkpoint, and that expiry stops processing.
- [X] T008 [P] [US2] In `web/src/pages/InboxPage.test.tsx`, use a controlled clock and pre-existing subscription to assert ready-first startup, a startup commit, and replay of a dropped trailing frame. Verify no-ready fallback at 30 s, immediate fallback on early closure, 10 s HTTP timeouts, one non-overlapping pass per 30 s tick, 5 s reconnect, a single invalid-cursor reset per pass and resumption from the confirmed checkpoint on `: ready`. Assert retained items/read state, single-item deduplication, separate HTTP `401` cases for stream and inbox reads, and old-session abort and data isolation on expiry or account switch, including a late response.
- [X] T009 [US2] Implement ready and live-frame handling and typed invalid-cursor detection in `web/src/api/inbox.ts` per T007. Apply `Notification.id`, `Notification.title`, `Notification.body`, `Notification.created_at` and `Notification.read_at` in [data-model.md](data-model.md). Run the protocol suite and verify the T007 cases pass.
- [X] T010 [US2] Align startup, serialized replay, background recovery, bounded fallback and session cleanup in `web/src/pages/InboxPage.tsx`, `web/src/api/inbox.ts` and `web/src/auth/AuthProvider.tsx` per T008 and T009. Apply `Recovery checkpoint.owner`, `Recovery checkpoint.cursor`, `Recovery checkpoint.items` and `Notification.read_at` in [data-model.md](data-model.md). Deduplicate live and persisted items and retain confirmed read state. Run the page suite and verify all T008 assertions pass.
- [X] T011 [US2] After documenting the T004 proposal, define the 005 producer emission test in `services/core-api/tests/disruptions/events.rs`. Set up two dated instances of the same planned trip, trigger a 005 disruption for one and assert the emitted event carries the agreed identity for that instance and preserves the planned identity. Add DTO compatibility and exact-date versus other-date matching cases in `crates/contracts/tests/disruption_events_contract.rs` and `services/notifications/tests/server.rs`. Run the cases against the unchanged implementation and record the targeted failing assertion before T012, plus the legacy behavior baseline.
- [X] T012 [US2] Implement the proposed additive mapping for owner review after defining the T011 producer test against the baseline. Use `crates/contracts/src/core_events.rs`, the emission path under `services/core-api/src/disruptions/`, and matching in `services/notifications/src/events.rs`. Apply `Subscription.target_kind` and `Subscription.target_id` in [data-model.md](data-model.md). Complete when the T011 producer, compatibility and matching tests pass, including the legacy planned path.
- [X] T013 [US2] Run US2 from `specs/015-passenger-notification-inbox/quickstart.md`. Run recovery and session cases after T010. After T012, subscribe two synthetic passengers to different dates of the same planned trip, emit a 005 disruption for one date and inspect both persisted inboxes. Require exactly one matching notification and zero for the other date. Record delivery timing, read persistence, fallback and resume, HTTP `401`, account isolation and the dated result in `docs/evidence/ai-log.csv`.

## Phase 5 — Cross-Cutting Acceptance

- [X] T014 On the final revision run the web checks, Rust formatting, Clippy, unit and doc tests, process integration tests and relevant Compose checks from `README.md` and `specs/015-passenger-notification-inbox/quickstart.md`. Stop only notifications in the disposable stack, verify core continuity, restore notifications and check recovery. Record exit status, revision and any blocked checks in `docs/evidence/ai-log.csv`.
- [ ] T015 After T004 and T021, verify SC-001 through SC-004 and the constitution checks against the final PR SHA. Record the independent reviewer disposition and evidence in `docs/evidence/ai-log.csv`. Update 009c Built in `docs/team-plan.md` only after all acceptance and review gates pass.

## Phase 6 - US1 Review Remediation (P1)

**Independent test** Hold the subscription list response and attempt to
subscribe. Release the response and confirm a single saved entry. Fail listing
while the inbox loads, then retry and confirm the empty state only on success.

- [X] T016 [US1] Add C1 regressions in `web/src/pages/InboxPage.test.tsx` with a deferred initial subscription GET. Verify submit sends zero POSTs until listing succeeds, a confirmed create stays visible exactly once, and a late list response after switching accounts is ignored. Run the tests on the baseline and record observed failures in `docs/evidence/ai-log.csv`.
- [X] T017 [US1] Add U2 regressions in `web/src/pages/InboxPage.test.tsx` for loading, GET failure, dedicated retry, and confirmed empty. Trigger refresh with Atualizar subscrições after a successful GET. Verify refresh and DELETE cannot overlap, failed refresh keeps the confirmed list and list retry preserves the open inbox stream and checkpoint. Run the tests on the baseline and record observed failures in `docs/evidence/ai-log.csv`.
- [X] T018 [US1] In `web/src/pages/InboxPage.tsx`, give listing its own session-scoped loading, confirmed and failed state and retry. Serialize listing and subscription writes with synchronous guards on both actions. Suppress stale responses after navigation or a session change. Apply `Subscription.id`, `Subscription.target_kind`, `Subscription.target_id`, and the Subscription list state from [data-model.md](data-model.md). Verify T016 and T017 plus the existing duplicate-create and confirmed-delete cases.

## Phase 7 - US2 Review Remediation (P2)

**Independent test** Fail the first mark-read request and verify the confirmed
unread state stays visible. Retry and confirm the read state survives replay
and reload.

- [X] T019 [US2] In `web/src/pages/InboxPage.test.tsx`, fail the first mark-read POST, assert feedback and the retained unread control, then retry successfully. Assert the server timestamp survives replay and reload, and that subscription-list loading or failure leaves mark-read available. Record actual baseline results in `docs/evidence/ai-log.csv`.
- [X] T020 [US2] In `web/src/pages/InboxPage.tsx`, verify the mark-read path against T019 and fix any observed deviation. Apply `Notification.id`, `Notification.read_at` and `Recovery checkpoint.items` from [data-model.md](data-model.md). Keep mark-read independent of subscription-list state and preserve the existing 401 session-expiry behavior. Run the focused inbox page and protocol suites.

## Phase 8 - Remediation Acceptance

- [X] T021 Run the review remediation checks in `specs/015-passenger-notification-inbox/quickstart.md` on the candidate SHA. Run lint, typecheck, the full web suite, build and the required checks from `README.md`. Repeat C1, U1 and U2 on disposable Compose and check subscription retry isolation, outage recovery and previously verified dated delivery. Record the SHA, outcomes and any blocked checks in `docs/evidence/ai-log.csv` before T015.

## Dependencies & Execution Order

- T001 precedes the remaining work. T002 precedes branch implementation.
- US1 is T003 → T005 → T006. The subscription and consumer recovery tracks can proceed while T004 is pending.
- US2 recovery is T007 and T008 → T009 → T010. T003 and T008 edit the same page test file, so finish T003 before starting T008.
- Dated producer work follows the T004 proposal and T011 acceptance design. The requester authorized implementation before owner confirmation on 2026-12-08. T004 confirmation remains a final acceptance gate. T013 recovery can start after T010 and dated acceptance follows T012. T014 follows T006 and T013. T015 follows T014, T021 and T004.

- Follow-up order is T016 then T017 then T018 for US1, followed by T019 then T020 for US2. Both tracks touch the same page and test file. T021 follows both tracks. T004 runs independently of the remediation.

## Parallel Examples

- US1 can prepare the page tests (T003) while the producer owners decide the dated mapping (T004).
- US2 can prepare the stream protocol tests (T007) while the page tests (T008) are added in a separate file after T003. The dated event path can advance alongside consumer recovery after the T004 proposal is documented.

- The 005 and 008 contract review (T004) can proceed while US1 and US2 remediation runs locally. The two new page test tasks and the mark-read task share a file and run sequentially.

## Implementation Strategy

Start with the subscriber flow and independently verify saved subscriptions.
Continue the inbox recovery and session handling while the dated contract is
being agreed. Complete real dated-trip delivery and the end-to-end gates before
closing the full 009c increment.

For the follow-up MVP, complete US1 remediation first. Verify delayed listing,
mutation sequencing and retry independently before extending coverage to
mark-read. Run Phase 8 on the final candidate before independent review.
