# Implementation Plan: Failure and Load Tests

**Branch**: `015-failure-and-load-tests` | **Date**: 2026-12-07 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/015-failure-and-load-tests/spec.md`

**Status**: Draft. This plan defines test tooling and evidence only; it does not
change product behavior. Owner review and execution evidence remain pending.

## Summary

Extend the existing Python/Compose end-to-end testing style with a reproducible
failure/recovery matrix and a five-minute mixed passenger-and-bus load scenario.
Reuse current service contracts and fault tests; add no service, API, database
schema, or passenger UI behavior. Fast checks remain in pull-request CI. The
complete load and restart suite runs as a separate release/development-deployment
gate, per the owner's planning decision.

## Technical Context

**Language/Version**: Python 3 standard library for orchestration and load generation;
existing Rust service binaries remain the system under test.

**Primary Dependencies**: Docker Compose v2, Python standard library
(`urllib.request` for HTTP), and `psql` in the Compose PostgreSQL container. No
new package or load-testing service is required.

**Storage**: Existing isolated Compose PostgreSQL and NATS JetStream volumes. No
application schema change. Every run uses a unique Compose project and synthetic
accounts/devices; never reuse or delete another project's volumes.

**Testing**: `unittest` for runner/report calculations and the existing process
suite; explicit Compose scripts for outages, restarts, event counts, and load.
Follow existing script semantics: exit 0 only when all checks pass, 1 on a failure,
and 2 when no check failed but at least one is unverified.

**Target Platform**: Linux containers through Compose; run locally through Docker
Compose/WSL or in an authorized isolated development deployment. Never run fault
injection against production.

**Project Type**: Test tooling and run documentation in the existing repository.

**Performance Goals**: NFR-12 exactly: 100 concurrent passenger workers; operation
requests 50% reads, 25% validations, 25% purchases; 35 buses report every 5 seconds;
one-minute warm-up; five-minute measured window; at least 1,000 successful samples
per operation; no more than 1% failed passenger operations; p95 validation <=1 s,
read <=500 ms, purchase <=3 s; maximum position age <=10 s.

**Load pacing**: Run 100 closed-loop workers with one in-flight request per worker
and no artificial think-time. Assign request types in a deterministic 50/25/25
read/validation/purchase cycle. Each synthetic passenger receives a 3-day pass
before measurement; validation workers reuse their own pass.

**Constraints**:

- Outage isolation covers notifications, telemetry-gateway plus bus-simulator, and
  payment-mock one case at a time; each case checks schedule reads and issued-ticket
  validation.
- Restart recovery covers core-api, notifications, passenger-web process,
  telemetry-gateway, bus-simulator, payment-mock, PostgreSQL, and NATS. Each
  applicable functional check must recover within 60 seconds; passenger-web UI
  behavior is excluded.
- Check durable event identities/counts and idempotent effects, not only
  `/healthz` or `/readyz`. Test duplicate delivery and retry cases alongside restart.
- Correlate a synthetic disruption through the core outbox, notifications'
  `processed_events`, and the subscribed passenger's notification row. Replay the
  same envelope with a distinct broker message identity to exercise consumer
  idempotency without changing the product event contract.
- The full suite is not a per-PR gate. Add fast runner unit tests to existing CI;
  run the full failure/load suite as a release/development-deployment gate.
- Reports contain no bearer tokens, API keys, passwords, QR tokens, or real
  passenger data. Report unrun or blocked checks as unverified.

**Scale/Scope**: One isolated Compose stack, 100 synthetic passenger identities,
35 synthetic bus identities, and the exact NFR-12 measurement window. No production
capacity or availability claim.

## Constitution Check (constitution 1.2.0)

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Test each service through its existing process boundary; do not add a dependency or shared product state | Pass by design |
| II. Traceability and honest status | Each scenario maps to NFR-03/04/10/12/13; reports distinguish pass, fail, and unverified | Pass by design |
| III. Contract-first | Drivers use the existing versioned HTTP/event contracts; the run-report format is test evidence, not a product API | Pass by design |
| IV. Failure-aware correctness | Exercise duplicate/retried work, timeout, each named outage, process restarts, broker/database recovery, and event counts | Required; verify in tests |
| V. Verified AI development | Record actual checks and human review in `docs/evidence/ai-log.csv`; no estimated effort or unrun CI/deployment claims | Required before acceptance |

**Post-design gate**: No product route, event, service, or database is introduced.
The full test run must use an isolated Compose project. Service recovery is judged
by functional checks and event/state counts within the 60-second limit, never by a
health probe alone. A CI pass does not imply the separate full-suite or Dev run
passed.

## Research Decisions

See [research.md](research.md). Existing E2E scripts already use Python's standard
library, Compose controls, PostgreSQL queries for durable counts, and the
0/1/2 pass/fail/unverified convention. Reuse these patterns instead of adding a
third-party load framework.

## Project Structure

### Documentation (this feature)

```text
specs/015-failure-and-load-tests/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── tasks.md
├── checklists/requirements.md
└── contracts/run-report.md
```

### Source Code (repository root)

```text
scripts/failure_load_common.py  # report serialization and result classification
scripts/failure_load_e2e.py       # outage/restart matrix and event recovery
scripts/load_e2e.py               # NFR-12 mixed workload and report generation
tests/test_015_harness.py         # report, percentile, threshold, and CLI tests
.github/workflows/ci.yml          # fast harness tests only; full suite is separate
```

**Structure Decision**: Follow established `scripts/*_e2e.py` and
`tests/test_*.py` patterns. Keep load generation separate from destructive
fault/restart orchestration so either can report its own verified result. The
standard-library helper shares report serialization and pass/fail/unverified
classification between the runners. The test-run report is documented in
[contracts/run-report.md](contracts/run-report.md). No product service, web,
contract crate, or migration changes are planned.

## Test Design

### Outage isolation (NFR-10)

Run three isolated cases: stop notifications; stop telemetry-gateway and
bus-simulator; stop payment-mock. For each, repeatedly call `GET /api/v1/trips`
and validate a pre-issued ticket through `POST /api/v1/validations`. Both journeys
must remain functional. Restore the stopped component before the next case, then
verify its readiness and one relevant dependent operation.

### Restart and event recovery (NFR-03, NFR-13)

In the unique Compose project, restart each of the six application containers and
the PostgreSQL and NATS containers individually. Before each interruption, create
identified work at the relevant boundary; after restart, compare produced,
persisted, processed, and user-visible event/effect counts. Verify idempotent
duplicate handling. Use monotonic telemetry sequences and stable request/event IDs.
Recovery means the relevant functional check succeeds within 60 seconds; liveness
alone is insufficient. Passenger-web is checked for process recovery only.

### Mixed load (NFR-12)

Provision 100 synthetic passenger accounts/tickets and the test bus/device
identities in the isolated stack. Run 100 closed-loop passenger workers, one in-flight request each, no artificial
think-time, and deterministic request assignment (50/25/25) while 35 synthetic buses send
contract-valid positions every five seconds. Measure with a monotonic clock;
report p50/p95/p99 by operation, failures/timeouts, successful sample counts,
and maximum observed position age. Compare p95 with the NFR-12 limits. Failed
operations count toward the 1% error limit and are not silently dropped from the
report. Require 1,000 successful samples for each operation or classify its
measurement as unverified.

## Delivery Order

1. Implement unit-tested result classification and report serialization.
2. Add the controlled outage/restart driver and event-count assertions; reuse the
   existing e2e checks where they already prove a scenario.
3. Add the deterministic mixed-load generator, synthetic setup, latency/freshness
   collection, and the exact NFR-12 pass thresholds.
4. Run fast harness tests in CI; run the complete suite against a fresh isolated
   Compose project as the separate release/development-deployment gate.
5. Record actual results, corrections, and human review in the evidence log. Keep
   `Dev` unticked until the authorized development deployment is actually tested.

## Reviews Needed

| Reviewer area | Review |
| --- | --- |
| Core API / ticket flows | Correctness of read, purchase, validation, event-count, and recovery assertions |
| Telemetry / simulator | 35-bus setup, monotonic sequence behavior, and five-second report schedule |
| Compose / CI | Isolation, volume safety, failure cleanup, and fast-vs-full test gates |

No reviewer approval or test execution is claimed by this draft.
