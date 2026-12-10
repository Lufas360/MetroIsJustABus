# Tasks — Passenger journey alerts and ticket validation history

**Inputs** [Specification](spec.md), [plan](plan.md), [research](research.md), [data model](data-model.md), [contracts](contracts/passenger-integrations.md), [quickstart](quickstart.md).

## Phase 1 — Setup

- [x] T001 Confirm the current develop SHA and establish a focused GitButler branch carrying the integrated QR and both producer routes. Record the base in `docs/evidence/ai-log.csv` using `specs/018-passenger-journey-and-validation/plan.md`.

## Phase 2 — Foundations

- [x] T002 Compare the deployed interfaces on that revision with `specs/018-passenger-journey-and-validation/contracts/passenger-integrations.md`. Verify 005 scope and period semantics, 007 owner-only authorization and cursor behavior, and the available journey occurrence data. Record producer and consumer test entry points in `docs/evidence/ai-log.csv`.

## Phase 3 — US1 Cancelamentos e desvios (P1, MVP)

**Independent acceptance** A dated cancellation affects only its own occurrence. A stop diversion applies only to a stop call within its period. In a timeout the base timetable remains usable, and closed alerts clear on refresh.

- [ ] T003 [P] [US1] Cover SC-001 in `web/src/pages/JourneyPage.test.tsx` and `web/src/pages/Schedule.test.tsx` with changed service dates, an overnight trip, a skipped stop, a stale producer response, timeout, empty refresh and closure.
- [x] T004 [US1] Implement the paginated, abortable public feed in `web/src/api/disruptions.ts`. Use [Disruption candidate.id](data-model.md), [Disruption candidate.kind](data-model.md), [Disruption candidate.scopes](data-model.md), [Disruption candidate.starts_at](data-model.md), [Disruption candidate.ends_at](data-model.md) and [Disruption feed.automatic_may_be_out_of_date](data-model.md). Deduplicate repeated results and separate stale, failed and confirmed empty loads.
- [x] T005 [US1] Implement applicability in `web/src/pages/disruptionApplicability.ts` using [Journey occurrence.plannedTripId](data-model.md), [Journey occurrence.datedTripId](data-model.md), [Journey occurrence.lineId](data-model.md), [Journey occurrence.calls](data-model.md). Reuse the published scope and period rules and the current Lisbon date utilities.
- [x] T006 [US1] Connect the feed and matching to `web/src/pages/NetworkPage.tsx` and `web/src/pages/JourneyPage.tsx`. Mark cancellations without offering those occurrences as runnable journeys, display the applicable diversion description and preserve ordinary schedules and live delays.
- [ ] T007 [US1] Run the SC-001 Compose and browser cases in `specs/018-passenger-journey-and-validation/quickstart.md` and record applicability, timeout and recovery evidence in `docs/evidence/ai-log.csv`.

## Phase 4 — US2 Histórico de validações (P2)

**Independent acceptance** The owner sees signed-in ticket history with Lisbon times and two pages without duplicates. Other accounts see the same unavailable result as for a missing ID. Late responses do not leak across tickets or accounts.

- [ ] T008 [P] [US2] Cover SC-002 in `web/src/pages/TicketPage.test.tsx` and `web/src/api/ticketValidations.test.ts` with owner, foreign, malformed and empty results, repeated Lisbon hour, two pages, later-page retry, and session or ticket changes during a delayed response.
- [x] T009 [US2] Add the authenticated, abortable owner history client in `web/src/api/ticketValidations.ts` using [Validation page.items](data-model.md), [Validation page.next_cursor](data-model.md) and [Validation item.id](data-model.md), [Validation item.occurred_at_local](data-model.md), [Validation item.kind](data-model.md), [Validation item.outcome](data-model.md), [Validation item.reason](data-model.md), [Validation item.bus_id](data-model.md). Map 404 and 401 to distinct consumer outcomes and keep cursor handling opaque.
- [x] T010 [US2] Add the history view to the selected ticket in `web/src/pages/TicketPage.tsx`. Render producer order and Lisbon offset, keep loaded rows on later-page failure, scope requests and state to the active ticket and account, and return to the same selection after sign-in. Preserve QR and renewal controls.
- [ ] T011 [US2] Run SC-002 in the browser with two real test accounts and repeat the wallet, QR and renewal regressions from `specs/018-passenger-journey-and-validation/quickstart.md`. Record validation and privacy results in `docs/evidence/ai-log.csv`.

## Phase 5 — Cross-cutting validation

- [ ] T012 Run final web checks, Rust formatting and Clippy, workspace unit and doc tests, process tests and relevant Compose acceptance from `README.md`. Record actual results, blocked checks and independent review in `docs/evidence/ai-log.csv`.

## Dependencies and parallel work

T001 → T002 → { US1 T003 → T004 → T005 → T006 → T007, US2 T008 → T009 → T010 → T011 } → T012.

T003 and T008 can run together after T002. Use separate files and fixtures for the two stories, then coordinate any shared evidence log edits. Either story can be demonstrated independently.

## Delivery

Deliver US1 as the MVP. Validate and commit each story as a focused change. Complete both stories before the combined validation gate.

## Implementation validation

- T003 covers dated cancellations, an overnight trip, a skipped stop, a stale producer response and use of full stop times. The request timeout and empty-feed recovery cases still need dedicated automated coverage.
- T007 passed a Chrome cancellation and close/refresh scenario using the real Compose APIs. The real diversion and request timeout scenarios remain open.
- T008 covers authenticated transport, 401/404/503, later-page retry, de-duplication and the repeated Lisbon hour. Delayed requests during a ticket or account switch still need dedicated history UI coverage.
- T011 passed the owner history, accepted validator event and QR browser flow with real Compose APIs and the owner/foreign/missing/malformed/unauthenticated API checks. Full two-account browser acceptance remains open.
- T012 remains open for the final acceptance and independent review. Two PostgreSQL-dependent process tests returned 503 in the verification container. See `docs/evidence/ai-log.csv` for the checks executed.
