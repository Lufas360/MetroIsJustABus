# Feature Specification: Failure and Load Tests

**Feature Branch**: `015-failure-and-load-tests`
**Created**: 2026-12-07
**Status**: Draft
**Input**: Team plan feature 015; NFR-03, NFR-04, NFR-10, NFR-12, NFR-13

## Context

Feature 015 provides repeatable system-level evidence that the services remain
correct under component outages, process restarts, duplicate or delayed events, and
the agreed passenger and bus workload. It validates existing domain features; it
does not implement them. The passenger web UI is not a prerequisite for its API and
service-level checks.

## Clarifications

### Session 2026-12-07

- Q: Should the 100 concurrent passengers run one mixed journey profile, or separate
  load runs for reads, validations, and purchases? A: Use one mixed run where
  passenger operation requests are 50% reads, 25% validations, and 25% purchases
  while 35 buses report every 5 seconds. Source: feature owner clarification in
  this session; owner: requesting feature owner; affected requirements: NFR-12,
  FT-004.
- Q: How long should the mixed-load run measure traffic, and what minimum sample
  count per operation should make its percentiles valid? A: Warm up for 1 minute,
  measure for 5 minutes, and require at least 1,000 successful samples per
  operation; otherwise report the run as unverified. Source: feature owner
  clarification in this session; owner: requesting feature owner; affected
  requirements: NFR-12, FT-005.
- Q: At the NFR-12 load target, should any failed passenger operation fail the run,
  or may a small error rate pass? A: Allow at most 1% failed passenger operations
  during the measurement window; report failures separately from latency percentiles.
  Source: feature owner clarification in this session; owner: requesting feature
  owner; affected requirements: NFR-12, FT-005.
- Q: Which components should the 015 restart and event-recovery matrix cover? A:
  Include every application container and PostgreSQL and NATS; check passenger-web
  process recovery but not UI behavior. Source: feature owner clarification in this
  session; owner: requesting feature owner; affected requirements: NFR-13, FT-002,
  FT-003.
- Q: How should workers pace the mixed workload? A: Use 100 closed-loop workers,
  one request in flight per worker, no artificial think-time, and deterministically
  assign requests in a 50/25/25 read/validation/purchase cycle. Source: feature
  owner clarification in this session; owner: requesting feature owner; affected
  requirements: NFR-12, FT-004.
- Q: How should validation workers obtain valid tickets, and what durable event
  effect should restart checks compare? A: Give each worker   a synthetic account
  and issued 3-day pass, reuse that ticket for validation requests, and correlate
  a synthetic disruption through the core outbox to the notifications processed
  marker and inbox; replay the same event identity to verify one durable effect.
  Source: feature owner clarification in this session; owner: requesting feature
  owner; affected requirements: NFR-03, NFR-09, NFR-12, NFR-13, FT-003, FT-004.

## Relevant Requirements

- NFR-03: Handle timeouts, outages, retries, and duplicate messages without losing
  data consistency.
- NFR-04: Verify the system with automated integration, end-to-end, static-analysis,
  and failure tests.
- NFR-10: Schedule browsing and validation of already-issued tickets remain
  available while notifications, telemetry, or payment are down.
- NFR-12: At 100 concurrent passengers and 35 buses reporting every 5 seconds,
  position age is at most 10 seconds; 95% of validations complete within 1 second,
  reads within 500 milliseconds, and purchases within 3 seconds.
- NFR-13: No domain event is lost across a service restart; a killed service
  recovers within 60 seconds.

## User Scenarios & Testing

### User Story 1 - Verify isolation during component outages (Priority: P1)

As the team validating a release, I want to stop a supporting component and check
the still-required core journeys, so that component failures do not silently make
unrelated functions unavailable.

**Why this priority**: NFR-10 requires schedule browsing and validation of issued
tickets to survive outages in notifications, telemetry, and payment.

**Independent Test**: Run schedule reads and issued-ticket validation while each
named supporting component is unavailable, then restore it and verify recovery.

**Acceptance Scenarios**:

1. **Given** notifications are unavailable, **When** schedule reads and issued-ticket
   validation are requested, **Then** both remain available.
2. **Given** telemetry is unavailable, **When** schedule reads and issued-ticket
   validation are requested, **Then** both remain available.
3. **Given** payment is unavailable, **When** schedule reads and issued-ticket
   validation are requested, **Then** both remain available.
4. **Given** any tested component is restored, **When** its dependent work is retried
   or resumed, **Then** it recovers without corrupting or duplicating domain state.

### User Story 2 - Verify restart and event recovery (Priority: P1)

As the team validating a release, I want to kill and restart services during event
processing, so that recovery is functional and no committed domain event is lost.

**Why this priority**: A health response alone does not demonstrate recovered
behavior or event continuity.

**Independent Test**: Record event counts and observable state, interrupt each
application container and PostgreSQL and NATS during event production or consumption,
restart it, and compare final state with the expected event set. Application
containers are core-api, notifications, passenger-web, telemetry-gateway,
bus-simulator, and payment-mock.

**Acceptance Scenarios**:

1. **Given** domain events are produced while a dependent service is stopped,
   **When** that service restarts, **Then** every expected event is eventually
   reflected exactly once in its durable effect.
2. **Given** a service process is killed, **When** it is restarted, **Then** its
   relevant functional check succeeds within 60 seconds.
3. **Given** an event is delivered more than once or a request is retried after a
   timeout, **When** processing completes, **Then** no duplicate domain effect is
   created.

### User Story 3 - Measure the agreed system workload (Priority: P1)

As the team validating performance, I want a repeatable workload with the specified
passenger and bus counts, so that the NFR-12 latency and freshness targets are
measured rather than inferred from a smoke test.

**Why this priority**: NFR-12 defines measurable limits at a required concurrency
and bus-report rate.

**Independent Test**: Run the agreed passenger workload with 100 closed-loop
workers, one request in flight per worker, and no artificial think-time. Assign
operations deterministically in a 50% read, 25% validation, and 25% purchase
cycle, alongside 35 buses reporting every 5 seconds; report request latency percentiles,
operation errors, and observed position age.

**Acceptance Scenarios**:

1. **Given** the agreed passenger workload and bus-report rate, **When** the load
   run completes after a 1-minute warm-up and 5-minute measurement window, **Then**
   at least 1,000 successful samples exist for each operation, failed operations
   are no more than 1%, and at least 95% of
   validation requests complete within 1 second, reads within 500 milliseconds,
   and purchases within 3 seconds.
2. **Given** 35 buses reporting every 5 seconds during the load run, **When**
   positions are observed, **Then** no position is older than 10 seconds.
3. **Given** the workload run fails to meet a target or cannot produce enough
   samples, **When** results are reported, **Then** the affected criterion is
   reported as failed or unverified, not passed.

### Edge Cases

- A process may restart successfully while its event consumer is still catching up;
  verify the durable event count and functional outcome, not only readiness.
- The test runner may lose connection or time out while the service continues work;
  use stable request or event identities to distinguish retries from new work.
- A workload run that does not reach the stated concurrency or sample count cannot
  establish the NFR-12 percentiles.
- A target may pass in one run and fail in another; preserve each run's result and
  configuration rather than reporting only the best run.

## Requirements

### Functional Requirements

- **FT-001**: The test suite MUST exercise schedule reads and issued-ticket
  validation during outages of notifications, telemetry, and payment (NFR-10).
- **FT-002**: The test suite MUST kill and restart core-api, notifications,
  passenger-web, telemetry-gateway, bus-simulator, payment-mock, PostgreSQL, and
  NATS, and verify relevant functionality recovers within 60 seconds (NFR-13).
  Passenger-web process recovery is in scope; UI behavior is not.
- **FT-003**: The test suite MUST compare expected and observed durable event
  effects across interruption and recovery, and detect missing or duplicate
  effects (NFR-03, NFR-09, NFR-13). Use a synthetic disruption event correlated
  from the core outbox through the notifications processed marker and inbox.
  Replaying the same event identity MUST leave exactly one processed marker and
  at most one notification for the subscribed synthetic passenger.
- **FT-004**: The load scenario MUST generate 100 concurrent passenger activities,
  with operation requests split 50% reads, 25% validations, and 25% purchases, and
  35 buses reporting every 5 seconds (NFR-12). Use 100 closed-loop workers, one
  in-flight request per worker, no artificial think-time, and deterministic
  assignment in the specified request mix. Each validation worker reuses its own
  issued synthetic 3-day pass, so repeated requests remain valid journeys.
- **FT-005**: The load results MUST separately report validation, read, and
  purchase latency percentiles against their NFR-12 limits, plus the observed
  maximum bus-position age. The measured period MUST follow a 1-minute warm-up and
  last 5 minutes; each operation MUST have at least 1,000 successful samples or
  its result is unverified. Failed passenger operations MUST be counted separately
  and MUST NOT exceed 1% of measured passenger operations.
- **FT-006**: Each run report MUST identify the tested revision, environment,
  workload configuration, measured sample counts, observed results, failures, and
  any unverified checks. It MUST NOT claim deployment or CI results that were not
  observed.
- **FT-007**: The tests MUST use non-production data and payment-mock behavior;
  they MUST NOT send real payments or require passenger-web UI interaction.

### Key Entities

- **Test run**: A bounded execution with a revision, environment, workload and
  failure configuration, outcome, and collected measurements.
- **Expected event set**: The event identities and durable effects expected before,
  during, and after an interruption.
- **Workload sample**: A measured passenger operation or bus position report
  associated with its run and outcome.

## Success Criteria

### Measurable Outcomes

- **SC-001**: For each required supporting-component outage, schedule reads and
  validation of already-issued tickets remain successful.
- **SC-002**: Every selected killed service passes its functional recovery check
  within 60 seconds of restart.
- **SC-003**: Event counts and durable effects match the expected event set after
  each restart scenario; no committed event is lost and no duplicate effect is
  created.
- **SC-004**: The workload reaches 100 concurrent passengers and 35 buses reporting
  every 5 seconds, meets all four latency/freshness limits in NFR-12, and keeps
  failed passenger operations at or below 1%.
- **SC-005**: Each run produces a reproducible report with enough data to classify
  every required check as passed, failed, or unverified.

## Assumptions

- The existing domain APIs, event contracts, simulator, and test payment provider
  provide the system under test; feature 015 adds validation and evidence rather
  than new passenger-facing functionality.
- Outage and restart tests use an isolated, non-production environment.
- An unexecuted or environment-blocked scenario is recorded as unverified, not
  treated as a successful result.
- NFR-12 does not set an error-rate limit; this feature uses the clarified 1%
  maximum for measured passenger operations.
