# Research: Failure and Load Tests

## Decisions

### Reuse the repository's Python E2E pattern

- **Decision**: Implement the runner with Python's standard library and the
  existing Compose/HTTP/PostgreSQL test patterns.
- **Rationale**: `scripts/live_e2e.py`, `scripts/disruptions_e2e.py`, and
  `scripts/simulator_e2e.py` already stop/restart components, query durable state,
  use published contracts, and distinguish failed from unverified checks. CI
  already runs Compose smoke, outage, and payment-persistence checks.
- **Alternatives considered**: Add k6/Locust or a new test service. Rejected for
  this feature because it adds a dependency and another runtime when the workload
  is bounded to 100 workers and existing scripts are Python.

### Separate quick CI checks from the full run

- **Decision**: Run harness unit tests and current fast integration checks in PR
  CI; run the full restart matrix and five-minute load as a separate
  release/development-deployment gate.
- **Rationale**: This preserves fast feedback while ensuring NFR-12 is measured
  at its actual 100-user/35-bus target. The owner selected this gate during plan
  clarification.
- **Alternatives considered**: Run the full destructive matrix and five-minute
  load on every PR, or nightly only. The selected gate avoids making CI duration
  and resource availability the release measurement while preserving a recorded
  full-system acceptance run.

### Isolate all destructive tests

- **Decision**: Assign a unique Compose project per run and keep failure injection
  within that project. Use synthetic data, unique IDs, and no production services.
- **Rationale**: Existing scripts use `COMPOSE_PROJECT_NAME` and verify the
  Compose target before stopping a component. The project's data must never be
  reset or confused with another stack.
- **Alternatives considered**: Reuse the developer's default Compose project.
  Rejected because stop/restart and test data could interfere with unrelated work.

### Count durable effects through existing ownership boundaries

- **Decision**: Use published HTTP/event behavior for requests and subscriptions,
  and read-only database queries only where no public endpoint exposes durable
  event counters or test state. Record stable IDs before the interruption and
  compare effects after recovery.
- **Rationale**: NFR-13 requires proof of event continuity, while a health probe
  cannot demonstrate it. Existing e2e scripts already use `psql` for exact
  persistence assertions.
- **Alternatives considered**: Infer delivery from process logs or readiness.
  Rejected because logs/readiness do not prove no event was lost or duplicated.

### Use the agreed workload profile without an external load platform

- **Decision**: Drive 100 synthetic passenger workers and 35 test buses directly
  against the existing API contracts. Use 100 closed-loop workers, one in-flight
  request each, no artificial think-time, and deterministic 50% read, 25%
  validation, and 25% purchase assignment. Each passenger gets a synthetic account
  and 3-day pass; validation workers reuse their own pass. Keep 35 valid positions
  flowing every five seconds.
- **Rationale**: This directly exercises the required service paths and makes the
  workload reproducible with the existing Compose system. Provision synthetic
  passenger and device credentials only in the isolated test project.
- **Alternatives considered**: Measure only one endpoint at a time or use the
  three development buses. The former does not represent the selected mixed
  profile; the latter does not meet the 35-bus requirement.

### Compare durable event effects through notifications

- **Decision**: Create a synthetic line-scoped disruption and correlate its
  envelope from the core outbox through the notifications `processed_events`
  marker and the subscribed passenger's persisted inbox row. Replay the same
  envelope using a distinct NATS message identity and assert that the consumer
  still records one processed marker and at most one inbox effect.
- **Rationale**: This exercises producer persistence, broker redelivery, consumer
  idempotency, and the durable passenger-visible effect using existing contracts.
- **Alternatives considered**: Count only core outbox rows or infer delivery from
  logs/readiness. Those do not prove the consumer effect or duplicate handling.

### Report pass, fail, and unverified distinctly

- **Decision**: Produce a machine-readable run summary and human-readable console
  summary. A check with missing samples, missing dependencies, or no safe
  execution path is unverified; any failed assertion fails the run.
- **Rationale**: Existing scripts use exit code 2 for unverified scenarios so a
  skipped check cannot look like success. Evidence must not claim what did not run.
- **Alternatives considered**: Treat skipped/blocked tests as passes or omit them.
  Rejected by the constitution's honest-status and evidence requirements.

## Existing Coverage and Gaps

- `scripts/live_e2e.py` exercises telemetry/NATS outage, position age evidence,
  and core restart with stop events; it explicitly does not claim NFR-12.
- `scripts/disruptions_e2e.py` exercises notification/NATS outage and event
  publication recovery.
- `scripts/simulator_e2e.py --outages` exercises queued simulator delivery after
  gateway recovery.
- CI already runs Compose smoke/outage checks and
  `tests/test_payment_mock_persistence.py`.
- No existing run measures the agreed 100-passenger/35-bus NFR-12 workload or
  aggregates restart/event-loss outcomes across the full selected matrix.
- Compose defaults seed only three bus keys; the test setup must provision enough
  isolated synthetic bus credentials for 35 reporting identities.

## References

- [NFR-03/04/10/12/13](../../docs/requirements.md)
- [ADR 0001](../../docs/adr/0001-workspace-and-service-boundaries.md)
- [ADR 0002](../../docs/adr/0002-components-and-messaging.md)
- [Existing CI](../../.github/workflows/ci.yml)
- Existing validation guides: [live tracking](../004-live-tracking-delays/quickstart.md),
  [disruptions](../005-disruptions/quickstart.md), and
  [simulator](../003-telemetry-ingest/quickstart.md)
