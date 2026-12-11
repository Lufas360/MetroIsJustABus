# Tasks: Passenger web closeout

**Inputs**: [spec](spec.md), [plan](plan.md), [research](research.md), [data model](data-model.md), [acceptance contracts](contracts/passenger-acceptance.md), [quickstart](quickstart.md).

**Status**: `[x]` means prior evidence is recorded; `[ ]` means the task remains open. Do not mark an acceptance task complete based on a local health probe or assumed dependency resolution.

## Phase 1 — Setup

- [x] T001 Confirm candidate ancestry and record SHA, PR state, requirement matrix and evidence in `docs/evidence/ai-log.csv`.

## Phase 2 — Foundations

- [x] T002 Start a disposable Compose stack, verify readiness and prepare synthetic passenger accounts and registered validator as documented in `specs/019-passenger-web-closeout/quickstart.md`.
- [x] T003 Pin Playwright and configure the browser runner, disposable fixtures and redacted artifacts in `web/package.json`, `web/package-lock.json`, `web/playwright.config.ts` and `web/e2e/fixtures.ts`.

## Phase 3 — US1 Network, journeys and service alerts

**Goal**: A passenger can interpret schedules and live service conditions, including correctly scoped disruptions (SC-019-01; FR-01, FR-02, FR-15, FR-29, NFR-11).

**Independent test**: Against populated Compose fixtures, verify scheduled travel survives an alert timeout, a confirmed empty refresh clears old alerts, and a real disruption applies only to its matching service variant and time range.

- [x] T004 [P] [US1] Cover timeout, retained schedules and confirmed empty refresh in `web/src/pages/JourneyPage.test.tsx` and `web/src/pages/Schedule.test.tsx`; cover Journey occurrence.Planned ID, Journey occurrence.dated ID, Journey occurrence.line, Journey occurrence.ordered stop calls and Journey occurrence.Lisbon timestamps as defined in `specs/019-passenger-web-closeout/data-model.md`.
- [x] T005 [US1] Fix reproduced disruption presentation or recovery regressions in `web/src/api/disruptions.ts`, `web/src/pages/disruptionApplicability.ts`, `web/src/pages/JourneyPage.tsx` or `web/src/components/StopSchedule.tsx`, preserving Journey occurrence.Planned ID, dated ID, line, ordered stop calls and Lisbon timestamps as defined in `specs/019-passenger-web-closeout/data-model.md`.
- [x] T006 [US1] Verify map position availability, delay and occupancy labels, cancellation/closure, and diversion application to an affected trip while a same-window trip skipping the stop remains unaffected in `web/e2e/journeys.pw.ts`; record fixture and browser results in `docs/evidence/ai-log.csv`.

## Phase 4 — US2 Accounts, checkout, QR and private history

**Goal**: A passenger can buy/recover tickets, present a QR and see only their own ticket history (SC-019-02; FR-03, FR-18–24, FR-42, FR-46, NFR-03, NFR-11).

**Independent test**: Complete ride and pass purchase, retry a lost-response purchase with one ticket issued, display and validate its QR, inspect owner history, switch account/ticket during a delayed response, return through reauthentication and cancel an eligible renewal.

- [x] T007 [P] [US2] Cover delayed ticket/account switching and reauthenticated return in `web/src/pages/TicketPage.test.tsx`, enforcing Passenger session and ticket selection.Account identity, ticket ID, purchase idempotency key and selected route as defined in `specs/019-passenger-web-closeout/data-model.md`.
- [x] T008 [US2] Fix only reproduced session, purchase or history defects in `web/src/pages/TicketPage.tsx` and `web/src/components/TicketValidationHistory.tsx`; preserve Passenger session and ticket selection fields and Validation page.Rows, opaque next cursor, outcome, bus and Lisbon timestamp as defined in `specs/019-passenger-web-closeout/data-model.md`.
- [x] T009 [US2] Exercise registration/sign-in, ride/pass purchase, lost-response recovery, QR, validator/history handoff, account privacy, missing/malformed IDs, session return and renewal cancellation in `web/e2e/wallet.pw.ts`; record results and any physical-equipment-only case in `docs/evidence/ai-log.csv`.

## Phase 5 — US3 Subscriptions, inbox and outage recovery

**Goal**: A passenger can manage line/stop/trip subscriptions and recover inbox delivery while ticketing remains available (SC-019-03; FR-32, FR-33, FR-46, NFR-03, NFR-10).

**Independent test**: Subscribe to each target type, receive and read a real notification, reload to verify read persistence, then interrupt and restore notifications in the disposable stack while wallet/checkout remains reachable and exactly one recovered notification appears.

- [x] T010 [P] [US3] Verify subscription, read persistence, retry, back navigation and stale-response handling in `web/src/pages/InboxPage.test.tsx`, covering Subscription and inbox entry.Target type/ID, notification ID and read timestamp as defined in `specs/019-passenger-web-closeout/data-model.md`.
- [x] T011 [US3] Fix only reproduced inbox state, duplication or recovery regressions in `web/src/pages/InboxPage.tsx` and `web/src/api/InboxProvider.tsx`, preserving Subscription and inbox entry.Target type/ID, notification ID and read timestamp as defined in `specs/019-passenger-web-closeout/data-model.md`.
- [x] T012 [US3] Verify real delivery, persistent read state, service outage, wallet availability and exactly-once recovery in `web/e2e/inbox.pw.ts`; record whether the fault was intercepted or a real service outage in `docs/evidence/ai-log.csv`.

## Phase 6 — US4 Accessibility, browser CI and evidence

**Goal**: Critical passenger journeys work by keyboard and at narrow widths, expose clear recovery states and run in browser CI (SC-019-04; NFR-04, NFR-07, PROC-01).

**Independent test**: At desktop and narrow viewport, traverse shared navigation, map, journeys, wallet and inbox by keyboard; verify visible focus, accessible names, contrast, overflow and loading/empty/error/offline/retry feedback. Run the Chromium workflow against the same candidate SHA after Compose smoke.

- [x] T013 [US4] Audit desktop and 390px layouts, keyboard path from skip link through shared navigation, accessible names and key text contrast on map/journey/wallet/inbox in `web/e2e/accessibility.pw.ts`; existing cases cover retry and recovery. Record results in `docs/evidence/ai-log.csv`.
- [x] T014 [US4] Review the audited passenger screens and recovery flows for reproducible accessibility/resilience defects in `web/src/App.tsx`, `web/src/styles.css` and `web/src/pages/`; no application defect was confirmed, so no UI/API behavior change was needed. Record this result in `docs/evidence/ai-log.csv`.
- [ ] T015 [US4] Run the committed Playwright Chromium job after Compose smoke in `.github/workflows/ci.yml`; tie the passing workflow URL to the candidate SHA and inspect uploaded diagnostics for credentials, signed QR values or private passenger content.

## Phase 7 — Final acceptance and ownership handoffs

- [ ] T016 Reproduce `test_live_routes_answer_without_nats` and `test_the_process_serves_the_configured_timetable` serially from `tests/test_services.py` with CI-built binaries and fresh PostgreSQL; record SHA/image, invocation, readiness, config, migration/seed counts, status and logs in `docs/evidence/ai-log.csv`; compare empty/populated catalog paths, send any network/timetable producer cause to its owner (Simão per `docs/team-plan.md`), and rerun after the owner/environment resolution. Keep it blocked or unverified while the cause is unresolved.
- [ ] T017 After T006 and T013–T016 are resolved, run every README web, Rust format/Clippy/unit/doc/workspace, process, Compose and browser gate on one integrated candidate; record command, exact SHA, actual output and hosted CI links in `docs/evidence/ai-log.csv`, leaving blocked checks unverified.
- [x] T018 Rehearse the full walkthrough from `specs/019-passenger-web-closeout/quickstart.md` using synthetic accounts; the user confirmed the physical displayed-QR scan, validation history and inbox results. See `docs/evidence/ai-log.csv`.
- [ ] T019 Reconcile 017/018 task evidence in `specs/017-portal-navigation-wallet/tasks.md` and `specs/018-passenger-journey-and-validation/tasks.md`; obtain independent review against SC-019-01–04, address findings, and record reviewer, reviewed SHA and actual PR/check status in `docs/evidence/ai-log.csv`.

## Dependencies and execution order

```text
T001 → T002 → T003
T003 → T004 → T005 → T006 (US1)
T003 → T007 → T008 → T009 (US2)
T003 → T010 → T011 → T012 (US3)
T006 + T009 + T012 → T013 → T014 → T015 (US4)
T015 + T016 → T017 → T018 → T019
```

US1–US3 implementation/evidence is already recorded complete locally. Remaining US1, US4 and shared final gates must be evaluated on the integrated candidate. T016 may be diagnosed alongside T013/T014, but T017 waits for its resolution or explicit owner-backed unverified disposition. PR publication, merge, physical scanning and independent review are external actions; report their true state and do not infer completion.

## Parallel opportunities

- T006 and T013 can be performed independently once the same candidate stack is ready.
- T016 root-cause diagnosis can proceed alongside T013/T014 because it belongs to a shared producer/environment path.
- T017 onward is sequential because each stage consumes the same verified candidate SHA and evidence.

## Implementation strategy

There is no new MVP implementation left in US2/US3; their code and local browser evidence already exist. The closeout MVP is US1's real disruption scenario plus US4's accessible core journey and passing hosted browser job. Full acceptance additionally requires T016/T017, the physical handoff in T018 and independent review in T019.
