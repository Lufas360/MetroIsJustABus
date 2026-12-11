# Tasks: Failure and Load Tests

**Input**: Design documents from `specs/015-failure-and-load-tests/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`,
`contracts/run-report.md`, and `quickstart.md`

**Tests**: Focused runner/report tests are included because the feature is an
automated test suite. End-to-end validation runs against an isolated Compose
project; no production environment is in scope.

**Organization**: Tasks are grouped by the three independently verifiable user
stories in `spec.md`.

## Phase 1: Setup

**Purpose**: Define shared result-reporting behavior test-first without adding
dependencies.

- [ ] T001 Add failing unit tests for required report fields, secret redaction, pass/fail/unverified precedence, and exit codes in `tests/test_015_harness.py`, following `specs/015-failure-and-load-tests/contracts/run-report.md` # gitleaks:allow

---

## Phase 2: Foundational

**Purpose**: Implement and run the shared report tests in fast PR CI.

- [ ] T002 Implement standard-library report serialization, required metadata, status precedence, and 0/1/2 exit-code mapping in `scripts/failure_load_common.py` to satisfy `tests/test_015_harness.py`
- [ ] T003 Run `tests/test_015_harness.py` in the fast-test job in `.github/workflows/ci.yml`; keep the destructive restart matrix and five-minute load run out of per-PR CI

**Checkpoint**: Shared report behavior is tested; story work can proceed.

---

## Phase 3: User Story 1 - Verify isolation during component outages (Priority: P1)

**Goal**: Prove schedule reads and issued-ticket validation remain available during
the required supporting-component outages, and confirm recovery after restoration.

**Independent Test**: In a unique isolated Compose project, run each outage case,
verify both passenger journeys, restore the component(s), then verify one relevant
dependent operation.

- [ ] T004 [US1] Add focused outage-result and restoration-classification tests in `tests/test_015_harness.py` for notifications, telemetry-gateway plus bus-simulator, and payment-mock
- [ ] T005 [P] [US1] Implement the NFR-10 outage matrix in `scripts/failure_load_e2e.py`: stop only the named component(s) in the selected Compose project, check `GET /api/v1/trips` and `POST /api/v1/validations` for an already-issued synthetic ticket, restore each component before the next case, and verify recovery

**Checkpoint**: Each outage independently demonstrates both required journeys and
restoration; blocked execution is reported as unverified, never passed.

---

## Phase 4: User Story 2 - Verify restart and event recovery (Priority: P1)

**Goal**: Verify functional recovery within 60 seconds and prove durable effects
are neither lost nor duplicated across interruption.

**Independent Test**: Interrupt each selected container individually in the
isolated project, restart it, and compare stable expected event IDs/effects with
observed durable outcomes and a functional check.

- [ ] T006 [US2] Add restart, timeout/retry, and duplicate-effect result tests in `tests/test_015_harness.py`, including missing effects, duplicate effects, blocked checks, and recovery over 60 seconds
- [ ] T007 [US2] Extend `scripts/failure_load_e2e.py` to interrupt and restart core-api, notifications, passenger-web, telemetry-gateway, bus-simulator, payment-mock, PostgreSQL, and NATS individually; require relevant functional recovery within 60 seconds and check passenger-web process recovery without UI assertions (NFR-13, FT-002)
- [ ] T008 [US2] Track stable event/request identities and compare expected versus observed durable effects in `scripts/failure_load_e2e.py`; cover duplicate delivery and timeout retry, using read-only database assertions only where public behavior cannot expose the required count (NFR-03, NFR-09, FT-003)

**Checkpoint**: Every selected restart has a functional recovery result and event
continuity/duplicate-effect evidence; readiness alone cannot pass a check.

---

## Phase 5: User Story 3 - Measure the agreed system workload (Priority: P1)

**Goal**: Measure NFR-12 under the clarified passenger mix and bus-report rate,
with complete and reproducible result data.

**Independent Test**: In an isolated Compose project, run 100 concurrent synthetic
passenger workers and 35 synthetic buses, then validate each operation's sample
count, error percentage, p95 latency, and maximum observed position age.

- [ ] T009 [US3] Add unit tests in `tests/test_015_harness.py` for workload proportions, p50/p95/p99 calculations, sample-count gating, the 1% operation-error boundary, p95 limits, and position-age limit
- [ ] T010 [P] [US3] Implement 100 synthetic passenger accounts/tickets and 35 synthetic bus/device identities in the isolated stack, then run concurrent workers with a 50% read, 25% validation, 25% purchase mix and contract-valid reports every five seconds in `scripts/load_e2e.py`; use only `payment-mock`, no real payment endpoint or passenger-web UI, and measure after a one-minute warm-up for five minutes (NFR-12, FT-004, FT-007)
- [ ] T011 [US3] Aggregate attempted, successful, and failed operations; require at least 1,000 successful samples per operation and no more than 1% failed measured passenger operations; report p50/p95/p99 per-operation latency, compare p95 against validation <=1 s, read <=500 ms, purchase <=3 s, and report maximum position age <=10 s in `scripts/load_e2e.py`, classifying insufficient samples as unverified (NFR-12, FT-005)

**Checkpoint**: The report records all attempts and the actual workload; failure
or insufficient evidence cannot be reported as a pass.

---

## Phase 6: Polish and Cross-Cutting Concerns

**Purpose**: Verify the full feature safely, align run documentation, and record
actual evidence.

- [ ] T012 Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo build --workspace --locked`, and `python3 -m unittest discover -s tests -v`; then run `scripts/failure_load_e2e.py`, `scripts/load_e2e.py`, and the smoke/outage/recovery container checks documented in `README.md` and `.github/workflows/ci.yml` against a fresh unique isolated Compose project as the separate release/development gate; retain actual run reports under `artifacts/` without reusing or deleting another project's volumes
- [ ] T013 Align `specs/015-failure-and-load-tests/quickstart.md` and `specs/015-failure-and-load-tests/contracts/run-report.md` with the implemented commands, measured fields, and pass/fail/unverified behavior
- [ ] T014 Append the actual AI task, checks, failures/corrections, and human-review status to `docs/evidence/ai-log.csv`; use `not measured` for timings that were not recorded

---

## Dependencies and Execution Order

### Phase dependencies

- **Setup (Phase 1)**: No external dependencies; uses Python standard library.
- **Foundational (Phase 2)**: T002-T003 depend on T001; required before user-story work.
- **User stories (Phases 3-5)**: Depend on T001-T003.
- **Polish (Phase 6)**: Depends on the desired user stories being complete.

### User-story dependencies

- **US1 (P1)**: Starts after the foundation; independent of US2 and US3 behavior.
- **US2 (P1)**: Starts after the foundation; its runner changes follow US1 changes
  because both use `scripts/failure_load_e2e.py`.
- **US3 (P1)**: Starts after the foundation; independent of the failure runner and
  can be developed in parallel with US1/US2 where files do not overlap.

### Parallel opportunities

- After T001-T003, T005/T007/T008 share `scripts/failure_load_e2e.py` and should
  be sequenced; T010/T011 share `scripts/load_e2e.py` and should be sequenced.
- User-story test tasks T004, T006, and T009 all edit
  `tests/test_015_harness.py`; sequence those edits to avoid conflicts.
- Once the shared foundation is complete, the load-runner work (T010) can proceed
  in parallel with outage/restart runner work (T005/T007/T008), provided test-file
  edits remain serialized.

## Implementation Strategy

1. Complete T001-T003 so report semantics and fast CI checks are stable.
2. Deliver US1 outage isolation as the first independently verifiable increment.
3. Add US2 process/event recovery, including timeout, duplicate, and recovery paths.
4. Add US3 mixed-load measurement and enforce all NFR-12 thresholds.
5. Run the separate full-suite gate only in an authorized isolated environment;
   preserve reports and record actual evidence before acceptance.

**Suggested MVP**: US1, since it verifies the NFR-10 isolation promise without
requiring the longer load run.
