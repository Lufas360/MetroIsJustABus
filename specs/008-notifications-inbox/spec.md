# Feature Specification: Notifications Inbox

**Feature Branch**: `008-notifications-inbox`
**Created**: 2026-11-17
**Status**: Draft; clarification decisions recorded, affected-owner review pending
**Input**: Team plan feature 008; FR-06, FR-07, FR-32..35

## Context

The notifications service lets passengers subscribe to network entities and receive relevant
in-app updates in a persisted inbox. It consumes core domain events and remains independently
deployable; it does not read core-api's database. The inbox is the durable source of truth.
Server-Sent Events (SSE) provide best-effort live delivery, while a client reconnects by fetching
the persisted inbox from its cursor.

## Clarifications

### Session 2026-11-17

- **Proposed D-19 / FR-06 preferences**: Subscriptions are the only notification preference controls.
  In-app is the sole channel (D-08); there are no channel alternatives, quiet hours, digest
  cadence, or per-kind mute controls. This avoids inventing controls with no alternate delivery
  behavior to select.
- **Feature-level extra decision / read state**: The 008 MVP
  includes inbox read state and an owner-only mark-read API.
  The existing `read_at` column makes this an API addition rather than a schema prerequisite.
  Feature 009c chooses when to use the API in its UI; UI work does not gate 008.
- **Proposed D-20 / disruption states**: `active`, `closed`, and `dismissed` `DisruptionChanged`
  events are eligible for matching against the same subscription scopes. Simão's 005 producer
  contract in PR #90 (2026-11-26 and 2026-11-30) specifies these published changes; affected-owner
  approval of the 008 proposal remains pending. Resolution notices say the disruption "no longer
  applies". Automatic delay wording describes the threshold, not the current delay, and a future
  disruption notice includes its start date.
- **005 timing fields**: `starts_at` and `ends_at` are optional UTC fields arriving with 005's
  `DisruptionChanged` contract. Consumer tests for these fields depend on that contract change
  landing; omitted fields must deserialize as absent.
- **Proposed D-21 / delivery and recovery**: SSE is best-effort live delivery; the persisted
  inbox is authoritative. The client opens the authenticated stream before paginating from a
  separate persisted recovery checkpoint, deduplicates HTTP/SSE items by notification id, and
  advances the checkpoint only after consuming a non-empty persisted page. Empty pages leave it
  unchanged. Cursor order is a per-account sequence allocated under a counter-row lock held
  through commit; `created_at` is display-only. The client reconciles after SSE arrivals and
  periodically while connected. The server does not replay missed frames. The stream ends at
  bearer-token expiry; an expired reconnect returns `401`, stops client retries, and returns the
  passenger to the existing sign-in flow.
- **Proposed D-22 (pending 011) / renewal events**: Notify on `Renewed` and `Expired`; do not notify on intermediate
  `RetryScheduled` outcomes during the FR-22 grace/retry period. Whether retries warrant an
  early warning is a 011 Plan decision; 008 does not assume one.
- **Feature-level extra decision / paths**: Keep the scaffold's
  `/api/v1/notifications`, `/api/v1/notifications/stream`,
  and `/api/v1/subscriptions` paths. The inbox is a concept, not a route rename.
- **Feature-level extra decision / duplicate subscriptions**:
  A repeated subscribe request for the same passenger and
  target returns the existing resource (`200`); deleting a subscription returns `204` whether or
  not it existed. Both operations are safe to retry.

The rationale, rejected alternatives, and affected-owner conditions are recorded in
[research.md](research.md). D-19, D-20, D-21, and D-22 are proposals in the shared requirements
log, not approved decisions; 005's producer semantics for D-20 are specified in PR #90, while
affected-owner approval remains pending; D-22 is pending 011. The extra decisions are
feature-level decisions, not in the shared decision log. None of these labels indicates a passed
Plan gate.

## User Scenarios & Testing

### User Story 1 - Manage Subscriptions (Priority: P1)

As a passenger, I want to subscribe to and unsubscribe from lines, stations, and trips so that
notifications can be matched to the services I follow. Stations use the `stop` identifier kind
in the service contract.

**Why this priority**: Subscription scope is the input to disruption matching and the only
notification preference control in 008 (proposed D-19).

**Independent Test**: Using a passenger session, create, list, repeat, and delete subscriptions;
verify no duplicate target exists and another passenger cannot see or delete them.

**Acceptance Scenarios**:

1. **Given** a passenger, **When** they subscribe to a line, station, or trip, **Then** the
   subscription is persisted and returned.
2. **Given** an existing subscription for the same passenger and target, **When** the passenger
   repeats the subscribe request, **Then** the existing subscription is returned and no duplicate
   is created.
3. **Given** a passenger subscription, **When** the passenger deletes it, **Then** it is no
   longer returned; repeating the delete remains successful.
4. **Given** another passenger's subscription id, **When** a passenger tries to access or delete
   it, **Then** the route does not expose or alter that passenger's data.

### User Story 2 - Receive Disruption Notifications (Priority: P1)

As a passenger, I want disruption changes affecting a subscription to appear in my inbox so that
I can react to service changes and know when a disruption no longer applies.

**Why this priority**: This is the MVP event-to-notification path in FR-34 and the feature plan.

**Independent Test**: Persist subscriptions, publish versioned active, closed, and dismissed
disruption events, and verify that each matching passenger receives one persisted notification
while unrelated passengers receive none. Include a future disruption and redeliver a closing
event to verify its start-date copy and idempotency.

**Acceptance Scenarios**:

1. **Given** one or more subscriptions matching an eligible disruption's scopes, **When** an
  `active`, `closed`, or `dismissed` event is consumed, **Then** one notification is persisted
  for that passenger and event.
2. **Given** a passenger matches more than one scope or subscription in the same event, **When**
   matching completes, **Then** that passenger still receives at most one notification for the
   event.
3. **Given** an event with no matching subscriptions, **When** it is consumed, **Then** it is
   recorded as processed without creating a notification.
4. **Given** a duplicate delivery of the same event, **When** it is consumed again, **Then** it
   creates no additional notification.
5. **Given** a matching `closed` or `dismissed` event, **When** it is consumed, **Then** the
  passenger receives a notice saying the disruption "no longer applies".
6. **Given** a matching automatic delay event, **When** a notice is created, **Then** it describes
  the threshold (for example, "Delayed by more than 5 minutes. Check live tracking for the
  current delay.") and does not present `delay_minutes` as the current delay.
7. **Given** a matching disruption whose `starts_at` is in the future, **When** a notice is
  created, **Then** its text includes the start date in Europe/Lisbon time.

### User Story 3 - Read and Receive Inbox Items (Priority: P1)

As a passenger, I want to retrieve my persisted inbox, mark an item read, and receive new items
live while connected.

**Why this priority**: The inbox is the durable delivery surface required by FR-33; read state
is included in the 008 API MVP (feature-level extra decision, not in the shared decision log).

**Independent Test**: Read the inbox, mark an item read twice, receive a newly committed item over
SSE, disconnect, create another item, then reconnect and retrieve it using the prior cursor.

**Acceptance Scenarios**:

1. **Given** notifications for a passenger, **When** they list their inbox, **Then** items are
   ordered consistently and include persisted `read_at` state.
2. **Given** an unread notification owned by the passenger, **When** they mark it read, **Then**
   the service persists a read timestamp; repeating the operation does not change the result.
3. **Given** an active SSE connection, **When** a matching notification is committed, **Then**
   the passenger receives that notification as a live SSE event.
4. **Given** a client with a persisted recovery checkpoint, **When** it opens the stream and
   paginates the inbox, **Then** items arriving over SSE during pagination are deduplicated
   against HTTP results and the checkpoint advances only from consumed non-empty pages.
5. **Given** a disconnected client, **When** a notification is committed during the disconnect
   and the client reconnects, **Then** it opens the stream before paginating from its recovery
   checkpoint and recovers the missed item without a gap.
6. **Given** a live stream with a dropped SSE frame, **When** another event arrives or the
   periodic reconciliation runs, **Then** the persisted page fetch recovers the missing item
   while the stream remains open.
7. **Given** a notifications-process restart, **When** the passenger reconnects, **Then** the
   persisted inbox remains available and SSE does not create duplicate inbox rows.

### User Story 4 - Receive Renewal and Expiry Notifications (Priority: P2)

As a passenger with a renewing pass, I want a successful renewal or expiry to appear in my
inbox so that I know whether my pass continues to be valid.

**Why this priority**: FR-34 includes renewal and expiry, but the producer events belong to
feature 011 and are not an MVP integration prerequisite.

**Independent Test**: Publish `PassRenewal` events for `Renewed`, `RetryScheduled`, and `Expired`;
verify only the owner receives notices for `Renewed` and `Expired`.

**Acceptance Scenarios**:

1. **Given** a `Renewed` event, **When** it is consumed, **Then** a notification is created for
   the event's account.
2. **Given** a `RetryScheduled` event, **When** it is consumed, **Then** no notification is
   created during the grace period.
3. **Given** an `Expired` event, **When** it is consumed, **Then** a notification is created for
   the event's account.
4. **Given** redelivery of a renewal event, **When** it is consumed again, **Then** no duplicate
   notification is created for that account and event.

## Edge Cases

- A multi-scope disruption matching several subscriptions produces no more than one notification
  per passenger and event.
- Event processing and notification inserts commit atomically with the processed-event marker.
  A crash before commit permits redelivery; a crash after commit cannot create duplicates.
- A database error must not cause the consumer to acknowledge the event as successfully handled.
- The notifications service or SSE connection being unavailable must not make core-api
  unavailable (NFR-10); the durable event stream and inbox provide recovery.
- A client never supplies the account id used for authorization. The account comes from the
  verified session.
- Line, stop, and trip identifiers are opaque and compared exactly under the 001 identifier
  contract. A retired-trip subscription remains a valid reference.
- Event-to-trip identifier semantics must be aligned with 005 and the 001 dated-trip contract;
  008 does not parse or normalize trip identifiers.
- Event descriptions are untrusted text and must be safely rendered by clients.
- A disconnect or dropped SSE frame can lose live delivery; clients recover by opening the
  stream first and fetching persisted pages from their separate recovery checkpoint. They
  deduplicate HTTP/SSE results by notification id, never advance the checkpoint from an SSE
  cursor, and periodically reconcile while connected. SSE itself is not a durable queue.
- Cursor order is a per-account sequence allocated under a counter-row lock held until the
  writing transaction commits or rolls back. `created_at` is display metadata only; transaction
  start timestamps and timestamps assigned before commit are not safe cursor orders.
- The stream is bounded by the verified bearer token's `exp`: it emits an `auth_expired` event
  and closes at expiry. Reconnecting with that expired token returns `401`; the client stops
  retrying and invokes the existing sign-in flow.
- `RetryScheduled` renewal notices remain conditional on affected-owner review, as described
  under Clarifications.

## Requirements

### Functional Requirements

- **FR-008-01**: The service MUST allow a passenger to create, list, and delete subscriptions
  whose target kind is a line, station (`stop`), or trip (FR-32).
- **FR-008-02**: A subscription and an inbox item MUST be visible only to the passenger account
  that owns it (FR-43, FR-46).
- **FR-008-03**: A duplicate subscription request for the same passenger and target MUST return
  the   existing subscription without creating a second row (feature-level extra decision, NFR-03).
- **FR-008-04**: The service MUST create an in-app notification for each passenger whose
  subscription matches an eligible `active`, `closed`, or `dismissed` disruption event (FR-34,
  proposed D-20).
- **FR-008-05**: The service MUST create no more than one notification for a passenger and
  event, including when several scopes/subscriptions match or the event is redelivered (FR-35).
- **FR-008-06**: A processed-event marker and all notifications for that event MUST be committed
  atomically; the consumer MUST acknowledge only after a successful commit (NFR-03, NFR-09).
- **FR-008-07**: The service MUST persist the inbox and notification read state independently of
  process memory (FR-33, NFR-13).
- **FR-008-08**: The service MUST expose an owner-authorized operation to mark a notification
  read in the 008 MVP. Repeating it MUST be idempotent (feature-level extra decision, NFR-03).
- **FR-008-09**: The service MUST deliver newly committed inbox items over SSE to an authorized
  passenger connection (FR-33).
- **FR-008-10**: An authorized passenger MUST be able to retrieve inbox items after an opaque,
  account-bound cursor ordered by a commit-safe per-account sequence, so a client can recover
  missed notifications without gaps (proposed D-21).
- **FR-008-11**: The service MUST create notices for `PassRenewal` outcomes `Renewed` and
  `Expired`, addressed to the event's account, and MUST NOT notify for `RetryScheduled` in this
  draft (FR-34, proposed D-22; producer integration depends on 011).
- **FR-008-12**: Notification channel MUST remain in-app only; no separate preference controls
  or external delivery channel are added (D-08, proposed D-19).
- **FR-008-13**: The service MUST assign each notification a per-account sequence by updating a
  counter row under a lock held until the notification transaction commits or rolls back.
  Cursor order MUST NOT depend on `created_at` or an unlocked sequence allocator (proposed D-21,
  NFR-03).
- **FR-008-14**: A client MUST open the authorized SSE stream before catch-up, keep a separate
  recovery checkpoint, deduplicate HTTP and SSE items by notification id, advance the checkpoint
  only after consuming a non-empty persisted page, leave it unchanged for an empty page, and
  reconcile periodically while connected (proposed D-21, NFR-03).
- **FR-008-15**: An SSE stream MUST close at the verified bearer session's expiry; a reconnect
  with an expired token MUST return `401`. The client MUST stop retrying and hand off to the
  existing sign-in flow (proposed D-21, FR-43).
- **FR-008-16**: Disruption notice text MUST describe an automatic delay threshold rather than
  present `delay_minutes` as the current delay, MUST include the start date for a future
  disruption, and MUST say a closed or dismissed disruption "no longer applies" (FR-34,
  proposed D-20, NFR-11).
- **FR-008-17**: When `APP_ENV=production`, the notifications service MUST refuse to start if
  `AUTH_SESSION_SECRET` is unset or equals its development default. It MUST do so before
  connecting to PostgreSQL or NATS, independently of core-api (AUTH-016, NFR-10).

### Non-Goals

- Email, SMS, push, quiet hours, digest cadence, per-kind mute controls, or preference screens.
- Passenger-web UI implementation. Feature 009c owns its UI and can consume read state when
  ready; the 008 API does not wait on it.
- Server-side SSE replay of frames missed while disconnected. The persisted inbox and cursor
  fetch are the recovery path.
- Notices for intermediate renewal retries unless 011 Plan explicitly establishes them as
  passenger-visible.
- Ticket-issued notices, since FR-34 does not require them.
- Reading or writing core-api's database, implementing disruption/renewal producers, or changing
  the 005/011 lifecycle.

## Key Entities

- **Subscription**: passenger-owned opaque target reference (`line`, `stop`, or `trip`).
- **Notification**: passenger-owned persisted message associated with one core event, with
  creation and optional read timestamps.
- **Processed event**: core event id recorded only in the same transaction that inserts its
  matching notifications.

## Success Criteria

- **SC-001**: Subscription create/list/delete tests prove exact target persistence, duplicate
  idempotency, and passenger isolation.
- **SC-002**: For matching `active`, `closed`, or `dismissed` disruption events, each matching
  passenger has exactly one persisted notification, regardless of multiple matching scopes or
  redelivery; non-matching passengers have none. Future-start notices include the start date,
  closing notices say the disruption "no longer applies", and delay wording does not present
  `delay_minutes` as the current delay.
- **SC-003**: A client opens the authenticated stream before paginating from its recovery
  checkpoint; items committed during pagination are received by at least one path, HTTP/SSE
  duplicates are merged by notification id, and only consumed non-empty pages advance the
  checkpoint.
- **SC-004**: Mark-read changes only the owning passenger's item and repeated mark-read is
  idempotent.
- **SC-005**: Restarting the notifications process preserves the inbox and resumes durable
  event consumption within the NFR-13 recovery bound of 60 seconds.
- **SC-006**: Renewal contract tests prove `Renewed` and `Expired` create one owner notice each
  and `RetryScheduled` creates none.
- **SC-007**: A notifications outage and recovery test proves core-api schedule browsing and
  issued-ticket validation remain available (NFR-10).
- **SC-008**: Two writes committed in reverse transaction-start order paginate in commit-safe
  sequence order, so the late-visible row remains retrievable after the earlier commit's cursor.
- **SC-009**: A dropped SSE frame is recovered while the stream remains open; token expiry closes
  the stream and an expired reconnect returns `401` without client retries.
- **SC-010**: With `APP_ENV=production` and no `AUTH_SESSION_SECRET`, or with its development
  default, the notifications process exits before attempting PostgreSQL or NATS connections.

## Assumptions and Dependencies

- The passenger is authenticated using the existing 002 bearer-session contract and
  `AUTH_SESSION_SECRET`.
- PostgreSQL 17 has a separate `notifications` database, provisioned by the existing database
  bootstrap and persisted in the existing volume.
- Core domain events use the current v1 shared event contracts and NATS JetStream `CORE` stream.
- Disruption matching and optional `starts_at`/`ends_at` fields depend on the 005 producer contract
  in PR #90 landing and affected-owner review; 008 uses the exact scope identifiers in that
  contract. Consumer tests for the optional fields are gated on 005.
- Renewal matching requires 011 to publish `PassRenewal` events; 008 does not own retry or pass
  lifecycle behavior.
