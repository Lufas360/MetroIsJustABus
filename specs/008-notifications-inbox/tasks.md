# Tasks: Notifications Inbox

**Input**: Design documents from `specs/008-notifications-inbox/`

**Prerequisites**: `spec.md`, `plan.md`, `research.md`, `data-model.md`, and `contracts/`

Existing tasks remain unchecked. Checked items below record only the scoped implementation and
validation completed for this update; they do not imply owner approval or completion of other
draft tasks.

## Phase 1: Contract and Review Gates

**Purpose**: Agree producer, consumer, authorization, and cursor semantics before implementation.

- [x] T001 Review and obtain affected-owner approval for the 005 producer contract in PR #90:
  published disruption changes, `active`/`closed`/`dismissed` visibility, optional timing fields,
  and exact trip-scope identifiers in `contracts/events.md`
- [x] T002 Obtain 011 owner agreement on renewal event ownership and `Renewed`, `RetryScheduled`,
  and `Expired` visibility in `contracts/events.md`
- [x] T003 Obtain 002 owner review of passenger-only access and exact notification/read routes in
  `specs/002-auth-roles-devices/contracts/access-matrix.md`
- [x] T004 Obtain 009c owner review of `since` cursor and SSE payload in
  `contracts/http-api.md`
- [x] T005 Obtain Plan approval from affected owners and an independent reviewer; do not begin
  implementation before the team-plan Plan gate is satisfied

## Phase 2: Foundations and Persistence

**Purpose**: Build testable persistence/auth primitives for all user stories.

- [x] T006 Add notification route/auth/persistence modules under `services/notifications/src/`
  using existing project patterns; preserve the service boundary
- [x] T007 Apply passenger-only bearer-session verification with `platform::auth` and derive
  ownership from verified `sub` in `services/notifications/src/`
- [x] T008 Add an append-only SQLx migration under `services/notifications/migrations/` for
  per-account notification counters and commit-safe delivery sequences; deterministically
  backfill existing rows and seed counters; do not edit migration 0001
- [x] T009 Add PostgreSQL-backed test fixtures and event-envelope fixtures under
  `services/notifications/tests/`

## Phase 3: User Story 1 - Manage Subscriptions (Priority: P1)

**Goal**: Passenger-owned subscription create/list/delete with idempotent duplicate handling.

**Independent Test**: Create, list, duplicate, delete, and cross-account access tests against
PostgreSQL and the process HTTP API.

- [x] T010 [US1] Validate subscription target kind and opaque target id in
  `services/notifications/src/`
- [x] T011 [US1] Implement owner-scoped list and create handlers for
  `/api/v1/subscriptions` in `services/notifications/src/`
- [x] T012 [US1] Implement duplicate create as `200` with existing row, using the unique
  database constraint as concurrency arbiter
- [x] T013 [US1] Implement owner-scoped idempotent delete at
  `/api/v1/subscriptions/{id}` in `services/notifications/src/`
- [x] T014 [US1] Test duplicate/concurrent creates, delete retries, malformed targets, and
  passenger isolation in `services/notifications/tests/`

## Phase 4: User Story 2 - Receive Disruption Notifications (Priority: P1)

**Goal**: Convert eligible active, closed, and dismissed disruption events into one persisted
item per matching passenger and event, with status-appropriate text.

**Independent Test**: Publish active, closed, dismissed, and future-start disruptions with single
and overlapping scopes; verify matching, no-match, status copy, redelivery, and failure-before-ack
behavior.

- [x] T015 [US2] Match `DisruptionChanged` v1 scope kinds and exact opaque identifiers against
  subscriptions in `services/notifications/src/`
- [x] T016 [US2] Deduplicate matching account ids across scopes before notification insertion
- [x] T017 [US2] Insert processed-event marker and generated notifications in one database
  transaction; acknowledge only after commit
- [x] T018 [US2] Handle duplicate event ids and unique `(account_id, event_id)` conflicts
  without duplicate notifications
- [x] T019 [US2] Test active, closed, dismissed, future-start, no-match, multi-scope, duplicate,
  concurrent, database-error, and redelivery behavior in `services/notifications/tests/`;
  assert closing copy says "no longer applies", future notices include the start date, delay
  copy does not present `delay_minutes` as the current delay, and redelivery of a closing event
  creates no duplicate
- [x] T020 [US2] Add consumer contract tests for the supported envelope/event version in
  `crates/contracts/tests/` or `services/notifications/tests/` following existing patterns;
  read `DisruptionChanged` with and without optional `starts_at` and `ends_at` (depends on those
  fields landing in `crates/contracts` with 005)

## Phase 5: User Story 3 - Read and Receive Inbox Items (Priority: P1)

**Goal**: Persisted cursor-readable inbox, idempotent read state, and best-effort SSE.

**Independent Test**: List/read over HTTP, receive an SSE item, disconnect, and recover it using
`since`.

- [x] T021 [US3] Implement owner-scoped inbox listing ordered by commit-safe
  `delivery_sequence` with an opaque account-bound exclusive `since` cursor in
  `services/notifications/src/`
- [x] T022 [US3] Implement owner-scoped idempotent mark-read at
  `/api/v1/notifications/{id}/read`
- [x] T023 [US3] Implement authenticated `/api/v1/notifications/stream` over committed inbox
  records without URL credentials; register the listener before `: ready`, close at bearer
  session expiry, and keep SSE buffering disabled through `web/nginx.conf`
- [x] T024 [US3] Ensure a live stream event carries an account-bound `delivery_sequence` cursor
  usable by the inbox list endpoint, without treating its SSE `id` as the client's recovery
  checkpoint
- [x] T025 [US3] Test the notifications server contract: verify cursor ordering uses
  `delivery_sequence` and is unaffected by equal or reverse-ordered `created_at` timestamps;
  cover page boundaries, mark-read retries, owner isolation, SSE delivery during catch-up,
  dropped-frame recovery through a subsequent list request, and disconnect/restart recovery.
  Contract-test that a transaction begun first but committed second receives a later
  per-account `delivery_sequence` than the transaction committed first, and that pagination
  after the first commit still returns the late-visible row. Verify the stream closes at token
  expiry and an expired reconnect returns `401`.

  Client behavior is owned by 009c, not covered by T025 server tests: André's consumer tests
  must verify stream-first catch-up, HTTP/SSE deduplication by `notification.id`, checkpoint
  advancement only after consuming a non-empty page (and no advancement for an empty page),
  reconciliation of a dropped frame while connected, and stopping retries/sign-in handoff on
  `auth_expired` or `401`.

## Phase 6: User Story 4 - Renewal and Expiry Notifications (Priority: P2)

**Goal**: Notify the account on renewal success and expiry, not retry-scheduled outcomes.

**Independent Test**: Publish each `PassRenewal` v1 outcome and verify per-account behavior.

- [x] T026 [US4] Map `Renewed` and `Expired` to direct account notifications and mark
  `RetryScheduled` processed without a notification
- [x] T027 [US4] Test renewal duplicate delivery, account isolation, and all three outcomes
  in `services/notifications/tests/`
- [x] T028 [US4] Confirm the final behavior against 011 Plan before enabling producer
  integration

## Phase 7: Integration, Failure Tests, and Evidence

- [x] T029 Add process-level endpoint coverage to `tests/test_services.py`
- [x] T030 Verify notifications database unavailability/recovery and readiness behavior
- [x] T031 Verify notifications down does not block core schedule browsing or issued-ticket
  validation, then verify service and pending-event recovery within 60 seconds (NFR-10, NFR-13)
- [x] T032 Verify Compose/nginx routes, SSE headers, and no startup dependency from core-api to
  notifications
- [x] T033 Run formatting, Clippy, workspace unit/doc tests, process integration tests, and
  relevant container checks; record actual results in `docs/evidence/ai-log.csv`
- [x] T034 Obtain independent review and update the team-plan Built box only after implementation
  is merged with tests, CI green, and an evidence row

## Scoped Consumer Reliability Update

- [x] T035 Quarantine permanently invalid envelopes, supported-event data, and schema versions
  in an append-only `notification_anomalies` migration; deduplicate by payload hash, acknowledge
  only after commit, and keep database failures retryable. Test duplicate quarantine, continued
  delivery of a later valid event, and a database failure that is not quarantined.
- [x] T036 Remove the delivery cap and update the existing `notifications` durable in place
  using async-nats `update_consumer`, since `get_or_create_consumer` retains its existing server
  configuration. Preserve the durable's delivery state rather than deleting and recreating it.

## Dependencies and Execution Order

- T001-T005 are contract gates.
- T006-T009 precede all user-story implementation.
- US1 can proceed after foundations; US2 requires the 005 event agreement; US4 requires 011
  event agreement.
- US3 can be implemented independently after persistence/auth foundations.
- T029-T033 integrate all stories; T034 requires actual merged implementation and checks.

## Parallel Opportunities

- After T005, US1 and US3 have separate route/data responsibilities and can be implemented in
  parallel if shared migration changes are coordinated.
- Event-matching unit tests can be prepared while subscription handlers are implemented.
- Renewal consumer mapping can be developed against contract fixtures while waiting for 011
  producer integration, but must not be claimed end-to-end before producer approval.

## Implementation Strategy

1. Pass contract/review gates.
2. Implement subscription CRUD and ownership tests.
3. Implement atomic disruption event processing and redelivery tests.
4. Implement cursor inbox/read-state and SSE recovery.
5. Integrate renewal events after 011 agreement.
6. Run failure/isolation/container checks and record human review/evidence before marking Built.
