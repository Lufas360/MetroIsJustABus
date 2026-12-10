# Tasks: Passenger Passes, Occupancy and Lisbon Time (009d)

**Inputs** [Specification](spec.md), [plan](plan.md), [research](research.md), [data model](data-model.md), [consumer contract](contracts/passenger-web.md), and [quickstart](quickstart.md).

## Format

Each task has a sequential ID. [P] marks tasks that can run concurrently once their prerequisites are complete. Story tasks identify US1, US2 or US3.

## Path Conventions

Paths in tasks are relative to the repository root. Citations to data-model.md refer to the model beside this file.

## Phase 1: Setup

- [X] T001 Confirm the current develop SHA and inspect the local passes, occupancy and Lisbon changes with GitButler. Establish a focused implementation branch on develop, carrying only relevant changes. Verify any actual QR dependency and record the selected base and reuse decisions in `docs/evidence/ai-log.csv`. Preserve the existing PRs and unrelated working changes.

## Phase 2: Foundational Preconditions

- [X] T002 Compare the candidate-base 006, 011, 001, 004 and 012 producer interfaces with `specs/016-passenger-passes-occupancy-time/contracts/passenger-web.md`. Record the applicable passes contract revision, affected owners, dated approval evidence or pending disposition, and producer test references in `docs/evidence/ai-log.csv`. Resolve any affected interface discrepancy with its owner before changing that integration. Confirmed approval of the applicable passes contract is required before T004–T006. If unverified, keep those tasks and dependent T007 acceptance pending. Documentation and fixture preparation can continue, and US2 and US3 can proceed on their own verified prerequisites.

## Phase 3: User Story 1 - Buy a Pass and Manage Monthly Renewal (P1, MVP)

**Goal** Buy either pass, recover an uncertain purchase and cancel monthly renewal from the wallet.

**Independent test** In a synthetic account, buy both pass types, recover one purchase after response loss, then cancel renewal and reload. Check unchanged validity without an in-flight renewal, paid extension after successful in-flight settlement with renewal still disabled, one charge and one ticket per purchase intent, and isolation from a second account (SC-001 and SC-002).

### Tests

- [X] T003 [P] [US1] Extend `web/src/pages/TicketPage.test.tsx` with producer-shaped catalog, wallet and cancellation fixtures. Cover older single-ride payloads, correct pass and price, duplicate submission, decline, response loss, account switch, repeat cancellation, pending refresh, cancellation without an in-flight renewal, and successful PAS-018 settlement after cancellation as distinct cases. Verify validity and disabled renewal after reload in both. Assert that an obsolete session response cannot update the wallet and that private pass details stay isolated.

### Implementation

- [X] T004 [US1] Extend the existing catalog and wallet DTOs in `web/src/api/types.ts` where shared, keeping local view models in `web/src/pages/TicketPage.tsx`. Apply `Fare.id`, `Fare.kind`, `Fare.price_cents`, `Fare.currency`, `Ticket.ticket_id`, `Ticket.ticket_type_id`, `Ticket.issued_at`, `Ticket.valid_until`, `Ticket.renewal`, `Renewal.enabled`, `Renewal.status`, `Renewal.attempt`, `Renewal.next_attempt_at`, `Renewal.grace_ends_at` and `Renewal.last_failure` as defined in [data-model.md](data-model.md).
- [X] T005 [US1] Extend checkout in `web/src/pages/TicketPage.tsx` to show the chosen product, server price and monthly auto-renewal before confirmation. Extend durable intent and reconciliation using `Purchase recovery.owner`, `Purchase recovery.ticket_type_id`, `Purchase recovery.idempotency_key`, `Purchase recovery.order_id` and `Purchase recovery.status` from [data-model.md](data-model.md). Recover older intents as single rides, keep the same key and original request intent when retrying, and prevent overlapping submissions and obsolete-session updates.
- [X] T006 [US1] Present pass validity and applicable renewal status in `web/src/pages/TicketPage.tsx`. Offer cancellation only for an eligible owned monthly pass, serialize the action and refresh the authoritative wallet after success or uncertainty. Handle repeated 204 and access errors per the consumer contract, including concurrent settlement and failed refresh.
- [X] T007 [US1] Run the US1 page suite, relevant producer pass purchase and cancellation checks and the SC-001 and SC-002 scenarios from `specs/016-passenger-passes-occupancy-time/quickstart.md`. Record duplicate, timeout and reload outcomes against the candidate SHA in `docs/evidence/ai-log.csv`.

## Phase 4: User Story 2 - See Advisory Occupancy (P2)

**Goal** Show a live trip's coarse occupancy and keep browsing available through lost updates.

**Independent test** Show all three levels and the unavailable case in a live map fixture. Interrupt the feed, reconnect with a fresh snapshot and verify the restored level applies only to the matching trip and vehicle (SC-003).

### Tests

- [X] T008 [P] [US2] Add consumer and stream fixtures in `web/src/api/useVehicles.test.tsx` for old, null, invalid and known occupancy levels, trip upsert and removal, reconnect, failed fallback and stale updates. Verify active, inactive, malformed ID and unavailable endpoint responses through `services/core-api/tests/occupancy/passenger_http.rs` or real Compose API requests, including omission of exact count and capacity. Record producer and consumer results separately.
- [X] T009 [P] [US2] Extend `web/src/pages/MapPage.test.tsx` with known and unavailable levels, a vehicle replacement and mismatched dated trip. Verify that loss of occupancy input keeps the map usable and a valid update restores the correct label.

### Implementation

- [X] T010 [US2] Extend the existing live feed consumption in `web/src/api/useVehicles.ts` and shared DTOs in `web/src/api/types.ts` once the occupancy prerequisites are satisfied. Coordinate concurrent edits to that file with T004. US2 can edit it first while US1 approval is pending. Apply `Live trip.dated_trip_id` and `Live trip.occupancy_level` from [data-model.md](data-model.md). Use one stream, replace live-trip state on snapshot, handle trip changes and endings, and keep trip fallback failures independent of vehicle position updates. Keep server-owned occupancy state and existing stream recovery behavior.
- [X] T011 [US2] Render or omit the advisory label on `web/src/pages/MapPage.tsx` for the corresponding dated trip and current vehicle. Keep exact occupancy private and leave ticket purchase independent of the displayed level.
- [X] T012 [US2] Run the consumer and map suites through the normal live-map entry point and the SC-003 scenarios from `specs/016-passenger-passes-occupancy-time/quickstart.md`, including recovery and checkout with a full label. If run before US1, use the existing single-ride checkout. Record results in `docs/evidence/ai-log.csv`.

## Phase 5: User Story 3 - Read Times in Lisbon Service Context (P3)

**Goal** Keep displayed instants and default dates in Lisbon while preserving the service date and repeated-hour ordering.

**Independent test** Use fixed fixtures for midnight, the spring gap and the autumn overlap under Lisbon and a second browser zone. Confirm after-midnight lookup and distinguish both repeated-hour departures (SC-004).

### Tests

- [X] T013 [P] [US3] Extend `web/src/pages/Schedule.test.tsx` and `web/src/components/StationDepartures.test.tsx` with midnight, spring and repeated-hour cases, including preserved previous-service-date lookup, offset labels and chronological ordering. Exercise the departure board through the normal page or add a targeted `web/src/components/DepartureBoard.test.tsx` case if the existing route suite cannot expose the repeated-hour rows.

### Implementation

- [X] T014 [US3] Update repeated-hour grouping in `web/src/components/DepartureBoard.tsx` to distinguish offsets and sort by instant. Audit `web/src/components/StationDepartures.tsx`, `web/src/components/StopSchedule.tsx` and `web/src/pages/JourneyPage.tsx` for the required date behavior. Apply `Service time.service_date` and `Service time.instant` from [data-model.md](data-model.md), preserving source dates and the current/previous date lookup.
- [X] T015 [US3] Audit surfaced live timestamps and date defaults in `web/src/pages/MapPage.tsx` and wallet instants in `web/src/pages/TicketPage.tsx`, applying `Service time.service_date` and `Service time.instant` from [data-model.md](data-model.md) where applicable. Fix only demonstrated gaps and add focused assertions to the owning page suite if behavior changes. Coordinate this audit after T006 and T011 when those changes are in progress.
- [X] T016 [US3] Run the schedule and relevant page suites and exercise SC-004 from `specs/016-passenger-passes-occupancy-time/quickstart.md` in Lisbon and a second browser time zone. Record observed offsets, ordering and service-date results in `docs/evidence/ai-log.csv`.

## Phase 6: Cross-Cutting Acceptance

- [ ] T017 On the final candidate SHA run the web lint, typecheck, test and build steps and the Rust formatting, Clippy, workspace unit/doc tests, build, process integration and relevant Compose checks from `README.md`. Interrupt notifications in the disposable stack, verify core continuity and confirm notification recovery. Record results and environment blocks in `docs/evidence/ai-log.csv`.
- [ ] T018 Review the candidate diff, SC-001 through SC-004 evidence, requirement links and constitution checks using `specs/016-passenger-passes-occupancy-time/plan.md`. Record the independent human review and candidate SHA in `docs/evidence/ai-log.csv`. Update 009d Built in `docs/team-plan.md` after the acceptance and review gates pass.

## Dependencies & Execution Order

- T001 precedes T002. Contract verification in T002 unlocks the corresponding story. Independent stories can use their own verified contract and fixtures.
- US1 follows T003 → T004 → T005 → T006 → T007. T004–T006 require confirmed passes contract approval from T002.
- US2 follows T008 and T009 → T010 → T011 → T012. T010 and T004 have no functional dependency. Coordinate edits within the shared DTO file, with either task able to edit first.
- US3 follows T013 → T014 → T015 → T016. Schedule work is independent. Coordinate the shared page audit with US1 and US2 as noted in T015.
- T017 follows T007, T012 and T016. T018 follows T017.

## Parallel Opportunities

- Pass fixtures (T003), occupancy fixtures (T008 and T009) and schedule fixtures (T013) touch separate files and can be prepared together after the relevant contracts are verified.
- Schedule implementation (T014) can proceed while checkout and occupancy implementation are underway. Sequence shared page and DTO edits using the dependencies above.

## Implementation Strategy

### MVP First

Deliver US1 as the first independently verifiable increment. Confirm checkout recovery and monthly renewal cancellation before marking the MVP complete.

### Incremental Delivery

Add live occupancy and Lisbon corrections as independently testable increments. Re-run the cross-cutting gates on the combined candidate.

## Implementation status

- Base and isolated worktree: develop at `cb945cb763d6e41dc9396d04f30817ef111bcc22`, branch `009d-occupancy-lisbon-integration`. The earlier standalone occupancy polling patch was reviewed; reuse the current live feed and its recovery path to avoid per-vehicle requests instead. The earlier Lisbon change informed the repeated-hour handling.
- T002 is satisfied for US2/US3 on this base. The 012 coarse public levels and 004 snapshot/trip/trip_ended shapes, and the 001/004 service dates and UTC instants, were checked against the producer contracts. T002 is also satisfied for US1 as of 2026-12-09. André approved the consumer scope and Simão approved the producer scope for the applicable #128 HTTP contract. See research.md for the dated evidence and revision. US1 can proceed in the planned order T003–T007.
- US3 acceptance covers the implemented passenger time surfaces. Existing wallet issue instants already render in Lisbon and no pass validity fields are available through the 009d UI until US1. Recheck those fields when US1 lands.
- US2 SC-003 passed on the isolated Compose project using binaries built from the candidate sources and the verified local web bundle. The separately tested browser live-map path and producer results are recorded in the evidence log. The default release-image build and final combined T017/T018 remain separate gates.
- Workspace validation completed with seven failures in the parallel Rust run. Each passed on serial retry. T017 and T018 remain open for the combined revision and independent review.
- US1 acceptance passed against the browser and disposable Compose stack for both products, decline, purchase recovery and renewal cancellation. The in-flight settlement case passed in the producer and consumer suites. Combined release verification and independent review remain open.
