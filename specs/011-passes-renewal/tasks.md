---
description: "Task list for 011-passes-renewal"
---

# Tasks: Passes and Renewal

**Input**: Design documents from `/specs/011-passes-renewal/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md

**Tests**: INCLUDED. Constitution IV requires concurrency, duplicate, timeout and recovery tests
for anything crossing a persistence boundary, and NFR-11 asks for timezone boundary tests;
SC-001 to SC-008 are test criteria. Write each test before the code it covers and see it fail.

**Organization**: grouped by user story (spec.md). IDs: US1 a passenger buys a 3-day or monthly
pass, US2 a monthly pass renews itself, US3 a failed renewal is retried and then expires, US4 a
passenger cancels renewal, US5 renewal outcomes are announced, US6 a pass is validated.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: only in user-story phases
- Requirement IDs (`PAS-nnn`, from spec.md) are cited so every task traces to an FR or NFR
- Constraint text in quotes is copied from [data-model.md](data-model.md) or the contracts and
  must not be altered

## Path conventions

Existing Rust workspace: `crates/contracts`, `services/core-api` (`src`, `migrations`, `tests`
with `#[sqlx::test]`), `scripts/`, `compose.yaml`, `README.md`. The new migration is
`services/core-api/migrations/0012_passes_renewal.sql`; renumber it before merging if another
feature's migration has taken `0012` (plan, decision 9). Test file names are those listed in
[quickstart.md](quickstart.md).

## Working rules for every task

- Version control through GitButler (`but`) only: spec, plan and tasks on branch
  `011-passes-renewal`, code on branches stacked above it (AGENTS.md). Never invent timings or
  checks in `docs/evidence/ai-log.csv`; write `not measured` when unknown.
- Every pull request cites requirement IDs and has an evidence row with the checks actually run.
- No card number may appear in a response, event, outbox payload or log (PAS-015, PAS-017).
- Time-dependent code takes `now` as an argument or reads SQL time; never change the system
  clock (research R12).
- Before a task is ticked, its tests pass locally. Checks the environment blocks are reported as
  unverified, never as passed.

## Phase 1: Setup

- [x] T001 Confirm branch `011-passes-renewal` holds `specs/011-passes-renewal/` and is stacked above `007-team-plan-tick` with `but status`. The owner asked for **one** pull request, so all code is committed on this same branch in logical commits, not on separate stacked code branches. Do not use raw Git writes.
- [ ] T002 **GATE (Plan approval)**: before `crates/contracts` changes from T004 to T006 are merged, obtain approval of `specs/011-passes-renewal/contracts/` and the decisions in plan.md from Ivo (`pass-events.md`, `next_attempt_at`, the `retry_scheduled` notification, the stored test card), André (ticket and ticket-type fields), Luís (pass rule in validation) and Simão (migration, `core-api` and `contracts` changes). Record who approved and when in the PR description. Do not tick `docs/team-plan.md` before this.

## Phase 2: Foundational (blocks every story)

- [x] T003 [P] Write `crates/contracts/tests/pass_contract.rs`: `TicketTypeResponse.kind`, `TicketResponse.valid_until` and `renewal` round trip; a 006 payload without the new fields still parses; `PassRenewal.next_attempt_at` is omitted when absent and parses when absent; `pass_event_id(ticket_id, period_no, attempt, outcome)` is the same for the same inputs and differs when any input differs. See it fail.
- [x] T004 Add to `crates/contracts/src/api.rs`: `kind` on `TicketTypeResponse` (`single_ride`, `pass_days`, `pass_monthly`), optional `valid_until` and optional `renewal` (`RenewalView { enabled, status, attempt, next_attempt_at, grace_ends_at }`, `status` one of `active`, `grace`, `expired`) on `TicketResponse`, omitted when absent, per [pass-api.md](contracts/pass-api.md). Debug output of every type redacts nothing new because no type here holds a card.
- [x] T005 Add to `crates/contracts/src/core_events.rs`: optional `next_attempt_at: Option<DateTime<Utc>>` on `PassRenewal` (`#[serde(default, skip_serializing_if = "Option::is_none")]`), and `pass_event_id(ticket_id, period_no, attempt, outcome) -> Uuid` as a v5 UUID in its own namespace, following `ticket_event_id`. Annotate the `JourneyKind` docs in `crates/contracts/src/validation.rs` that for a pass `transfer` means a later journey (PAS-012). Make T003 pass.
- [x] T006 Write `services/core-api/migrations/0012_passes_renewal.sql` from [data-model.md](data-model.md): `ticket_types.kind` "NOT NULL DEFAULT 'single_ride'" with "CHECK (kind IN ('single_ride','pass_days','pass_monthly'))" and `period_days` "integer NULL" with "CHECK ((kind = 'pass_days') = (period_days IS NOT NULL))" and "CHECK (period_days > 0)"; seed `3-day-pass` (600) and `monthly-pass` (3000) EUR idempotently; `orders.renewal_card` "text NULL" with "CHECK (renewal_card IS NULL OR state IN ('pending','paid'))"; `tickets.valid_until` "timestamptz NULL"; tables `pass_renewals` and `renewal_attempts` with every column, "CHECK" and index quoted in data-model.md, "UNIQUE (ticket_id, period_no, attempt)" and the partial index `pass_renewals_due_idx (next_attempt_at) WHERE status <> 'expired'`. Never edit an applied migration.
- [x] T007 [P] Write unit tests in `services/core-api/src/passes/period.rs` first, then implement the pure `period_end(anchor: DateTime<Utc>, n: u32) -> DateTime<Utc>` per research R5 (Europe/Lisbon calendar months from the anchor, day clamped to the last day of the target month, wall time kept; a nonexistent wall time moves to the first valid instant after the gap, an ambiguous one takes the earlier) and `three_day_end(issued_at) = issued_at + 72 hours`. Tests: months of 28, 29 (leap) , 30 and 31 days; a 31 January anchor gives 28 or 29 Feb, 31 Mar, 30 Apr with no drift; one second before and after each boundary; the March and October clock changes; midnight (PAS-003, PAS-004, PAS-013, SC-005).
- [x] T008 [P] Write unit tests in `services/core-api/src/passes/step.rs` first, then implement the pure step decision `next_step(state, now) -> Step` for every row of the state machine in data-model.md (`Charge{attempt}`, `Lookup`, `Expire`, `Wait`), including the 24 hour renewal window, the 24, 48 and 71 hour retry times, `grace_ends_at = first_failed_at + 72 h`, renewal off, a `pending` attempt blocking the next attempt, and an expired pass doing nothing (PAS-005, PAS-007, PAS-008, PAS-010, PAS-016).
- [x] T009 Add `PassConfig` to `services/core-api/src/bootstrap.rs`: `RENEWAL_INTERVAL_SECS` (default 30) and `RENEWAL_LEASE_SECS` (must exceed `PAYMENT_TIMEOUT_MS`), positive integers, invalid values refused like `PurchaseConfig::from_lookup`, with unit tests in the same style; wire into `AppState`; document in `compose.yaml` and the README (research R13).

**Checkpoint**: contracts, migration, month arithmetic and step decision exist and are tested; no story behaviour yet.

## Phase 3: User Story 1 - Buy a 3-day or monthly pass (Priority: P1) MVP

**Goal**: a passenger buys each pass type through the 006 saga and sees the pass with its period.

**Independent Test**: seeded passenger, approved test card, buy each type, list tickets.

### Tests for User Story 1 (write first, see them fail)

- [x] T010 [P] [US1] `services/core-api/tests/pass_types.rs`: the public listing shows `single-ride` 150, `3-day-pass` 600 and `monthly-pass` 3000 with `kind`; a request-supplied price is ignored; an unknown type is refused (PAS-001).
- [x] T011 [P] [US1] `services/core-api/tests/pass_purchase.rs`: approved 3-day purchase gives one ticket, amount 600, `valid_until = issued_at + 72 hours`, no `pass_renewals` row; approved monthly purchase gives one ticket, amount 3000, `valid_until = period_end(issued_at, 1)`, exactly one `pass_renewals` row with `renewal_enabled` true, `status` `active`, `next_attempt_at = period_end`; declined card gives no ticket, no charge and `orders.renewal_card` NULL; timeout and response-lost cards behave as in 006 and a same-key retry never charges twice; unauthenticated is `401` and other roles `403` (PAS-001 to PAS-004, PAS-002).

### Implementation for User Story 1

- [x] T012 [US1] In `services/core-api/src/purchase/saga.rs`: for a `pass_monthly` order store the request card in `orders.renewal_card` when the order is created, never for other types, and never in the fingerprint or any log; set it NULL when the order fails. `OrderRow` and any type holding the card have a redacting `Debug` (PAS-017).
- [x] T013 [US1] In `issue()` of `services/core-api/src/purchase/saga.rs`: read the type's `kind` and `period_days`; set `tickets.valid_until` for a pass (`three_day_end` or `period_end(issued_at, 1)`); for `pass_monthly` insert the `pass_renewals` row in the same transaction with `anchor_at = issued_at`, `period_no = 1`, `period_end`, `status = 'active'`, `renewal_enabled = true`, `card_number` moved from `orders.renewal_card`, `next_attempt_at = period_end`, and set `orders.renewal_card` NULL. A ticket issued by reconciliation takes the same path (PAS-002, PAS-003, PAS-004, PAS-017).
- [x] T014 [US1] In `services/core-api/src/purchase/mod.rs`: `list_ticket_types` returns `kind`; `list_tickets` returns `valid_until` and, for a monthly pass, `renewal` built from `pass_renewals` without the card; own tickets only (PAS-011). Make T010 and T011 pass.

**Checkpoint**: passes can be bought and read; nothing renews yet.

## Phase 4: User Story 2 - A monthly pass renews itself (Priority: P1)

**Goal**: at period end the job charges once, extends without a gap and announces `renewed`.

**Independent Test**: seed a monthly pass past its period end, run `renew_once(state, now)` with the approved card.

### Tests for User Story 2 (write first, see them fail)

- [x] T015 [P] [US2] `services/core-api/tests/pass_renewal.rs`: approved renewal makes one charge of 3000 cents, `period_no` 2, `period_end = period_end(anchor, 2)` equal to the old end plus one month with no gap, `tickets.valid_until` equal to it, attempt `approved`, one `renewed` event in the outbox; renewal off: no charge and the pass expires at period end; nothing is due before `period_end` (PAS-005, PAS-016, SC-001).
- [x] T016 [P] [US2] `services/core-api/tests/pass_renewal_concurrency.rs`: at least 20 concurrent and repeated `renew_once` calls for one period, from two `AppState`s, give one charge, one new period and one event (PAS-010, SC-002).
- [x] T017 [P] [US2] `services/core-api/tests/pass_renewal_crash.rs`: simulate a stop after the charge is approved and before the extension is committed, and an order PAID but not issued: restart completes the renewal once from the recorded attempt and charge, with no second charge (PAS-006, SC-004).
- [x] T018 [P] [US2] `services/core-api/tests/pass_renewal_unknown.rs`: if the owner cancels renewal while an attempt is `pending` and the charge is then approved, the period is granted and no further charge follows (PAS-018); with the timeout card the attempt stays `pending`, nothing is granted, and a lookup after `PENDING_STUCK_SECS` marks it `failed` and handles it as a decline; with the response-lost card the lookup finds the approval and completes the renewal once; with the payment mock down nothing changes and nothing is charged twice (PAS-006, NFR-10).
- [x] T019 [P] [US2] `services/core-api/tests/pass_renewal_window.rs`: a job outage beyond `period_end + 24 h` expires the pass with no charge and one `expired` event; a pass is never charged for a past period (PAS-016, research R8).

### Implementation for User Story 2

- [x] T020 [US2] `services/core-api/src/passes/store.rs`: `claim` with the lease pattern of `purchase::saga::claim` ("UPDATE pass_renewals SET lease_until = ... WHERE ticket_id = $1 AND (lease_until IS NULL OR lease_until < now)"); `begin_attempt` inserting a `renewal_attempts` row with `id` the v5 key of `ticket_id`, `period_no`, `attempt` and the type's price, idempotent on "UNIQUE (ticket_id, period_no, attempt)"; `complete_approved` that applies the approved step of data-model.md and enqueues `renewed` with `outbox::enqueue` and `pass_event_id` in one transaction, guarded by the attempt still being `pending`.
- [x] T021 [US2] `services/core-api/src/passes/job.rs`: `renew_once(state, now) -> Result<Report, sqlx::Error>` over batches of 50 due passes ordered by `next_attempt_at`, using `step::next_step`; the charge goes through the existing `PaymentClient` outside any open transaction with the card read from `pass_renewals.card_number`; `run(state)` loops with `RENEWAL_INTERVAL_SECS` and is spawned in `services/core-api/src/main.rs` beside the reconciler; add `mod passes` in `lib.rs` and `passes/mod.rs`. Make T015 to T019 pass.

**Checkpoint**: monthly passes renew once, safely, and the event exists.

## Phase 5: User Story 3 - A failed renewal is retried, then the pass expires (Priority: P1)

**Goal**: a declined charge keeps the pass valid for the grace period, retries three times, then expires.

**Independent Test**: declined card, run the job at the planned times through expiry; repeat with approval on a retry.

### Tests for User Story 3 (write first, see them fail)

- [x] T022 [P] [US3] Extend `services/core-api/tests/pass_renewal.rs`: always-declined card: attempt 1 declined sets `first_failed_at`, `grace_ends_at = first_failed_at + 72 hours`, `status` `grace`, `tickets.valid_until = grace_ends_at`, `next_attempt_at = first_failed_at + 24 hours`, one `retry_scheduled` event with `attempt` 1 and `next_attempt_at`; retries at 24, 48 and 71 hours give `retry_scheduled` events 2 and 3 and no event for the declined attempt 4; at `grace_ends_at` the pass expires with one `expired` event and the card erased; running the job again changes nothing (PAS-007, SC-003).
- [x] T023 [P] [US3] Extend `pass_renewal.rs`: a card approved on retry 2 gives one `renewed` event with `attempt` 2, the next period continuing from the old `period_end` with no gap, `status` `active`, `attempt` 0 and `first_failed_at` NULL; validation inside the grace period still accepts the pass; a late or repeated run never makes a retry twice or skips one (PAS-007, PAS-010).
- [x] T024 [P] [US3] Extend `pass_renewal_unknown.rs`: an unknown outcome still pending when `grace_ends_at` passes expires the pass; an approval found afterwards sets the attempt to `late_approved`, extends nothing and emits no event (research R9).

### Implementation for User Story 3

- [x] T025 [US3] In `services/core-api/src/passes/store.rs`: `complete_declined` (attempt 1 sets the grace fields and `valid_until`; attempts 2 and 3 schedule the next retry; attempt 4 sets `next_attempt_at = grace_ends_at`), enqueueing `retry_scheduled` with `next_attempt_at` where data-model.md says so; `complete_expired` ("status = 'expired'", `card_number` NULL, `renewal_enabled = false`, `valid_until` unchanged) enqueueing `expired` with the last attempt; `late_approve` for an `expired` pass. Wire them into `job.rs` (PAS-007, PAS-009, PAS-017). Make T022 to T024 pass.

**Checkpoint**: the full grace and expiry behaviour works and is event-complete.

## Phase 6: User Story 4 - Cancel renewal (Priority: P2)

**Goal**: the owner switches renewal off; the pass runs to the end of what was paid; nothing more is charged.

**Independent Test**: cancel as owner, other passenger and visitor; run the job past the period end.

### Tests for User Story 4 (write first, see them fail)

- [x] T026 [P] [US4] `services/core-api/tests/pass_cancel.rs`: owner gets `204`, `renewal_enabled` false, `card_number` NULL, the pass valid until the paid period end and no charge after it; a repeat gets `204` and changes nothing; in grace, no further retry and expiry at `grace_ends_at`; another account, a device, a missing id, a single ride, a 3-day pass and an expired pass all get the same `404` body as a missing ticket; no session `401`, other roles `403`; the response and logs contain no card number (PAS-008, PAS-011, PAS-017, SC-007, SC-008).

### Implementation for User Story 4

- [x] T027 [US4] `services/core-api/src/passes/mod.rs` and `src/access.rs`: replace the `todo_route!(delete, "FR-22")` stub for `DELETE /api/v1/tickets/{id}/renewal` with the handler, keeping the `PASSENGER` access; the update is one guarded statement per research R14 (`next_attempt_at = period_end` or `grace_ends_at`); keep `the_table_matches_the_access_matrix_exactly` green; mark the row implemented in `specs/002-auth-roles-devices/contracts/access-matrix.md` and update `tests/access_matrix.rs` so the route is no longer expected to answer `501` (PAS-008). Make T026 pass.

## Phase 7: User Story 5 - Announce renewal and expiry (Priority: P2)

**Goal**: each outcome is exactly one stable, transactional event; outages do not stop renewal.

**Independent Test**: run renewals that succeed, fail and expire; read the outbox; stop the stream.

### Tests for User Story 5 (write first, see them fail)

- [x] T028 [P] [US5] `services/core-api/tests/pass_events.rs`: each decided step has one outbox row in the same transaction with `pass_event_id` as the envelope id and `subject` `core.v1.pass.renewal`; a step rolled back (forced failure after the enqueue) leaves no row and no state change; the event stream down does not stop renewal and the rows publish once on recovery; repeating a step produces the same id and no second row; no event for an unknown outcome, a late approval or a cancellation (PAS-009, PAS-014, SC-006).
- [x] T029 [P] [US5] `services/core-api/tests/pass_privacy.rs`: scan every response body, outbox payload and captured log line of the purchase, renewal, cancel and read tests for the test card numbers and for `renewal_card` and `card_number`; none appears (PAS-015, PAS-017, SC-008).

### Implementation for User Story 5

- [x] T030 [US5] Fix whatever T028 and T029 find in `passes/store.rs`, `passes/job.rs` and `purchase/saga.rs` (the guarantees are built into T020 and T025; this task is the verification and any correction). Add a `Debug` redaction test for every type that holds a card.

## Phase 8: User Story 6 - Validate a pass (Priority: P2)

**Goal**: a valid pass is accepted for any number of journeys and never consumed; an expired one is rejected.

**Independent Test**: fetch a pass's QR token, validate it before and after `valid_until`.

### Tests for User Story 6 (write first, see them fail)

- [x] T031 [P] [US6] Unit tests in `services/core-api/src/validation/decide.rs`: pass rule per research R10: accepted one second before `valid_until`, rejected `expired` at it, voided is `used`, a rescan on the same bus under 2 minutes, `first` when `first_validated_at` is null and `transfer` after; the existing single-ride tests are unchanged.
- [x] T032 [P] [US6] `services/core-api/tests/pass_validation.rs`: a pass is accepted on several buses and several times and recorded as a journey each time (`first`, then `transfer`); the grace period still accepts; after expiry `expired`; validation succeeds while `payment-mock` is stopped and while a renewal charge is pending; a single-ride validation is unchanged (PAS-012, PAS-014).

### Implementation for User Story 6

- [x] T033 [US6] `services/core-api/src/validation/decide.rs` and `store.rs`: extend `TicketState` with `kind` and `valid_until`; the `SELECT ... FOR UPDATE` in `decide_for_ticket` joins `ticket_types.kind` and reads `tickets.valid_until`; the pass branch decides as in research R10 and passes the pass's `valid_until` to `accept`; the single-ride branch is untouched. Make T031 and T032 pass.

## Phase 9: Polish and cross-cutting

- [x] T034 [P] `scripts/passes_e2e.py`: the seven manual scenarios of [quickstart.md](quickstart.md) against the Compose stack, moving time by backdating `pass_renewals` and `tickets` columns with SQL and waiting one job interval (never the system clock), exit code 2 when a check could not be verified (like `live_e2e.py`).
- [x] T035 [P] Update `README.md` and `compose.yaml` for the two new variables, the new behaviour and the stored test card limit; correct the stale 006 and 007 wording that says passes are not built (only after the code exists).
- [x] T036 Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, the process integration tests and the relevant container checks; record every result, including any blocked as unverified. **Done 2026-12-05 in WSL Docker (rust:1.93.0-bookworm, a throwaway PostgreSQL 17):** fmt check and clippy `-D warnings` clean; `cargo test --workspace --locked --no-fail-fast` 973 passed, 0 failed; `python3 -m unittest discover -s tests -p test_services.py` 14 OK against freshly built binaries; `scripts/passes_e2e.py` 30 checks OK against an isolated Compose stack (postgres, nats, payment-mock, core-api, project `metro011`, ports 18080/18085/15432/14222). **Not run, so unverified:** `tests/test_deployment.py` (fails on this Windows checkout because `scripts/deploy.sh` has CRLF endings), the web checks (no web change), `scripts/smoke.py` and the whole-system `docker compose up` (only four services were started), and any GitHub Actions run.
- [ ] T037 Update `docs/evidence/ai-log.csv` with one row per branch: the task, the checks actually run, failures found, corrections made and human review. Never invent timings.
- [ ] T038 Do not tick `docs/team-plan.md` boxes for 011 until the PRs are merged to `develop`, T002's approvals are recorded and `ai-log.csv` rows exist (team-plan "Updating the tracker"). Report honestly which boxes stay unticked.
- [ ] T039 Publish the one branch with `but pull --check`, `but pull`, then `but pr new 011-passes-renewal --draft -t`, stacked above `007-team-plan-tick`; do not use raw Git writes or `gh pr create`. Cite the requirement IDs and the evidence row. Not done until the owner has seen the summary.

## Phase 10: Converge additions (found by comparing the code with the spec after T035)

- [x] T040 [US3] A disabled account is never charged (PAS-016): `passes::store::account_disabled` and the job treat its pass as renewal off, so it runs to the end of what was paid or of the grace period and expires, while a pending charge is still looked up (PAS-018). Tests in `services/core-api/tests/pass_renewal.rs`: disabled at the period end, and disabled during grace.
- [x] T041 [US3] The ticket view gives the distinct, non-sensitive reason of a failed renewal (PAS-015, US3 scenario 6): optional `renewal.last_failure` (`declined` or `unknown`) in `crates/contracts/src/api.rs`, derived from the latest attempt of the current period in `purchase/mod.rs`; contract tests in `pass_contract.rs`, view tests in `pass_cancel.rs`.
- [x] T042 Record in the plan documents what was built differently from the first draft (validation reads `valid_until`; `create_or_load_with_card`; the due scan always looks up pending attempts; `last_failure`) in `plan.md`, `research.md`, `data-model.md`, `contracts/pass-api.md` and `contracts/pass-events.md`.

## Dependencies and execution order

### Phase dependencies

- Phase 1 has no dependencies. T002 is a review gate, not a coding step.
- Phase 2 needs T001. T003 comes first, then T004 and T005 (same crate), T006, then T007 and T008 in parallel, then T009.
- US1 needs Phase 2. US2 needs US1 (a pass must exist). US3 needs US2 (same job and store). US4 needs US1 and the `pass_renewals` row. US5 verifies US2 and US3. US6 needs only US1 and the migration.

### Within each story

Tests first and seen to fail, then store functions, then handlers and wiring.

### Parallel opportunities

T007 and T008 in Phase 2; the test files of one story; US4 and US6 can proceed in parallel after US1.

### Stack and review order

`011-passes-renewal` (documents) then `-contract` (T003 to T005), `-purchase` (T006, T009 to T014), `-renewal` (T007, T008, T015 to T025, T028 to T030), `-cancel` (T026, T027), `-validation` (T031 to T033), then polish. One approving review is enough to merge (H4); the reviewer is from another stream.

## Implementation strategy

MVP is US1 plus US2: a passenger buys a monthly pass and it renews. Then US3 (grace and expiry),
which completes FR-22, then US4, US5 and US6. Stop and report if a story cannot be verified.

## Notes

- The stored card is a public test number and is not encrypted; a real provider would need a
  token (plan, decision 1).
- The `retry_scheduled` notification is an open question for 008's owner (plan, decision 8).
- Proposed architecture is not a stakeholder decision; the Plan gate in T002 decides.
