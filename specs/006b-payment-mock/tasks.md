# Tasks: Payment Mock

**Input**: Design documents from `/specs/006b-payment-mock/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, and `contracts/`

**Organization**: Tasks are grouped by user story. Checked tasks reflect work already performed in this draft; they do not tick the team-plan Built box.

## Phase 1: Foundational Contract

**Purpose**: Freeze the provider boundary before feature 006 integrates against it.

- [ ] T001 Obtain Miguel's affected-owner approval and Simão's independent cross-review of the v1 request, response, idempotency, lookup, and restart semantics in `specs/006b-payment-mock/contracts/`
- [x] T002 Add the shared request/response DTOs and response-lost card constant in `crates/contracts/src/payment.rs`

## Phase 2: User Story 1 - Core Submits a Charge (Priority: P1)

**Goal**: Return deterministic, idempotent approvals or declines.

**Independent Test**: Submit accepted cards directly to payment-mock and verify the outcome, replay, conflict, and invalid-request behavior.

- [x] T003 [US1] Validate supported cards, positive amounts, and EUR currency in `services/payment-mock/src/main.rs`
- [x] T004 [US1] Store one request/result per key and replay identical results in `services/payment-mock/src/main.rs`
- [x] T005 [US1] Test outcome mapping, same-key replay, and changed-body conflict in `services/payment-mock/src/main.rs`
- [ ] T006 [US1] Add process-level HTTP contract coverage in `tests/test_services.py`

## Phase 3: User Story 2 - Core Recovers an Uncertain Result (Priority: P1)

**Goal**: Distinguish a no-charge timeout from an approval whose response was lost.

**Independent Test**: Bound the client wait, query by key, and retry the identical request; verify no duplicate charge.

- [x] T007 [US2] Reserve timeout keys without creating charge records and keep identical timeout retries unanswered in `services/payment-mock/src/main.rs`
- [x] T008 [US2] Record the response-lost approval before hanging and replay it on same-key retry in `services/payment-mock/src/main.rs`
- [x] T009 [US2] Test timeout/no-record, lookup/replay after response loss, and unsupported-card rejection in `services/payment-mock/src/main.rs`
- [ ] T010 [US2] Exercise timeout, slow, response-lost, GET, and retry scenarios through Compose using `specs/006b-payment-mock/quickstart.md`

## Phase 4: Review and Evidence

- [ ] T011 Obtain the Spec and Plan approvals from the owners listed in `specs/006b-payment-mock/plan.md`
- [x] T012 Evidence row exists in `docs/evidence/ai-log.csv`
- [ ] T013 [US1] Add a concurrent same-key regression test in `services/payment-mock/src/main.rs`
- [ ] T014 [US2] Add a slow-card behavior regression test in `services/payment-mock/src/main.rs`

## Dependencies and Execution Order

- T001 is the U4 contract gate; feature 006 may rely on the contract after approval.
- T002-T005 establish charge semantics; T007-T009 depend on the same ledger and contract.
- T006 and T010 validate the HTTP behavior beyond the current handler-level tests.
- T011 is required before implementation is accepted; T012 is required before Built is claimed.

## Parallel Opportunities

- T006 can be written independently from the quickstart Compose run T010.
- Reviewers can review `payment-contract.md` and `http-api.md` in parallel, then approve the complete contract together.

## Implementation Strategy

1. Approve the contract and U4.
2. Complete producer and process-level contract checks.
3. Let feature 006 implement its consumer-side retry and reconciliation behavior against the approved contract.
4. Record evidence and human review before claiming Built.