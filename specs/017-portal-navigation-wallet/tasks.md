# Tasks: Portal Navigation, Wallet and Inbox

**Inputs** [Specification](spec.md), [plan](plan.md), [research](research.md), [data model](data-model.md), [route contract](contracts/portal-routes.md) and [validation quickstart](quickstart.md).

## Format

Use sequential task IDs and story labels. `[P]` marks work that can proceed alongside another task after its prerequisites.

## Path Conventions

Paths are repository-relative. References to data-model.md mean the model in this feature directory.

## Phase 1: Setup

- [X] T001 Confirm a `develop` candidate containing PR #154 and the integrated 009d wallet and renewal controls, following `specs/017-portal-navigation-wallet/plan.md`. Use a focused GitButler branch if changes are needed and record the candidate SHA in `docs/evidence/ai-log.csv`.

## Phase 2: Foundational Preconditions

- [X] T002 Compare the candidate's producer contracts for order and ticket identity, wallet list bounds, inbox read confirmation, subscriptions and device authorization with `specs/017-portal-navigation-wallet/contracts/portal-routes.md`. Check guards in `web/src/App.tsx` and `web/src/admin/AdminPage.tsx` and confirm the fixtures described in `specs/017-portal-navigation-wallet/quickstart.md`. Record relevant contract revisions and test entry points in `docs/evidence/ai-log.csv`. Resolve any producer contract discrepancy with its owner before changing the affected integration.

## Phase 3: User Story 1 - Buy a Fare and Open the Wallet (P1, MVP)

**Goal** Verify the integrated checkout and wallet, including pass actions and the agreed history limit.

**Independent test** Open the 100th newest ticket after sign-in and verify that older, missing and foreign IDs share the unavailable result. Buy a new fare with the list already at its limit and follow the issued link. Simulate a lost purchase response and verify one purchase after navigation and reload (SC-001).

- [ ] T003 [P] [US1] Run the existing tests in `web/src/pages/TicketPage.test.tsx` and add missing cases for SC-001. Use a fixture with the 100 returned tickets and a known 101st ID outside the response. Cover the same unavailable result for older, missing and foreign IDs, the issued-ticket link when the list is full, pass controls and recovery of one purchase across navigation and reload. Reuse the producer ownership, ordering and limit test in `services/core-api/tests/purchase_buy.rs`.
- [X] T004 [US1] Verify the existing checkout and wallet implementation in `web/src/pages/TicketPage.tsx` against [Purchase outcome.ticket_id](data-model.md), [Purchase outcome.state](data-model.md) and [Wallet selection.ticket_id](data-model.md). Correct failures exposed by T003, preserving account-scoped purchase recovery, the view after sign-in and the existing 009d pass and renewal actions.
- [ ] T005 [US1] Run the wallet browser and Compose steps in `specs/017-portal-navigation-wallet/quickstart.md` through the routes in `web/src/App.tsx`. Use at least 101 test tickets to verify the API list window and the boundary links. Record the sign-in return, new purchase link and recovery results for SC-001 in `docs/evidence/ai-log.csv`.

## Phase 4: User Story 2 - Read Notifications and Manage Subscriptions (P2)

**Goal** Verify inbox filters, subscriptions and continued live delivery across navigation.

**Independent test** Open the bell with one read and one unread notification. Verify both filters, recover a failed mark-read and reload. Visit subscriptions, return to the same filter and switch accounts while a request is pending (SC-002).

- [X] T006 [P] [US2] Run the existing tests in `web/src/pages/InboxPage.test.tsx` and add missing SC-002 coverage for the default bell destination, **Por ler** and **Todas** counts, confirmed read state after reload, filter restoration, incoming updates during subscription navigation and stale responses after account change.
- [X] T007 [US2] Verify the existing `web/src/api/InboxProvider.tsx` and `web/src/pages/InboxPage.tsx` behavior against [Inbox notification.id](data-model.md), [Inbox notification.read_at](data-model.md) and [Inbox view.filter](data-model.md). Correct inbox failures exposed by T006, keeping the account-scoped provider mounted across both destinations and preserving confirmed read state on failure.
- [X] T008 [US2] Verify subscription listing, creation, removal, failure recovery and return navigation in `web/src/pages/InboxPage.tsx` against [Subscription.id](data-model.md), [Subscription.target_kind](data-model.md) and [Subscription.target_id](data-model.md). Correct subscription failures exposed by T006 while retaining the existing routes in `web/src/App.tsx` and the inbox filter on return.
- [ ] T009 [US2] Run the inbox and subscription browser steps in `specs/017-portal-navigation-wallet/quickstart.md`. Record the read and unread counts, recovery on retry, filter restoration, live delivery and account isolation for SC-002 in `docs/evidence/ai-log.csv`.

## Phase 5: User Story 3 - Reach the Validator from Operations (P3)

**Goal** Verify staff navigation and the device-only authorization required to submit validations.

**Independent test** Follow the staff link to `/admin/validator` and verify the operations navigation remains visible. Open `/validator` separately as a registered device. Verify accepted and rejected results and zero successful submissions without valid device credentials at either entry (SC-003).

- [X] T010 [P] [US3] Run `web/src/admin/AdminPage.test.tsx` and `web/src/validator/ValidatorPage.test.tsx`. Add missing regressions for following **Validador** into the operations panel, direct device access and refusal without a valid device credential through either entry.
- [X] T011 [US3] Verify that the existing operations route in `web/src/admin/AdminPage.tsx` and the direct route in `web/src/App.tsx` share `web/src/validator/ValidatorPage.tsx` and enforce [Validator access.device credential](data-model.md). Correct any failure exposed by T010 while retaining the staff navigation and independent device entry.
- [ ] T012 [US3] Run the validator browser steps in `specs/017-portal-navigation-wallet/quickstart.md` using separate fresh test tickets and a registered device. Record the staff menu destination, direct device result and unauthorized refusals for SC-003 in `docs/evidence/ai-log.csv`.

## Phase 6: Cross-Cutting Acceptance

- [ ] T013 Run the web, Rust, process and relevant Compose checks from `README.md`. Verify keyboard and narrow-viewport navigation, notification outage and recovery, and record actual results and blocked checks in `docs/evidence/ai-log.csv`.
- [ ] T014 Verify the final diff and SC-001 through SC-003 evidence against `specs/017-portal-navigation-wallet/spec.md` and the constitution. Record the candidate SHA and independent review in `docs/evidence/ai-log.csv`.

## Dependencies & Execution Order

T001 → T002. After T002, the independent paths are US1 (T003 → T004 → T005), US2 (T006 → T007 → T008 → T009) and US3 (T010 → T011 → T012). T013 follows T005, T009 and T012. T014 follows T013. Coordinate any edits to `web/src/App.tsx` and evidence log writes.

## Parallel Opportunities

- **US1** — T003 can exercise the wallet and purchase boundary while the notification and validator tests are prepared.
- **US2** — T006 can exercise inbox filters and subscription navigation while the wallet and validator tests are prepared.
- **US3** — T010 can exercise the staff and device entry points while the wallet and inbox tests are prepared.

## Implementation Strategy

Validate the existing checkout and wallet first as the MVP. Close the inbox and validator acceptance independently, then run the combined checks on the final candidate. Apply and commit focused corrections for any verified gaps.
