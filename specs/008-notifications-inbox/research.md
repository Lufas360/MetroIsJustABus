# Research and Decisions: Notifications Inbox

Date: 2026-11-17. This draft records feature-owner answers and repository evidence for 008.
D-19, D-20, D-21, and D-22 are proposals in the shared requirements decision log, not approved
decisions; 005's producer semantics for D-20 are specified in PR #90, while affected-owner
approval remains pending; D-22 is pending 011. The remaining feature-level choices
below are extra decisions, not entries in the shared decision log. Affected-owner approval remains required.

## R1. Scope of notification preferences (proposed D-19)

- **Decision**: The subscription list is the only passenger-controlled notification preference
  in 008. The channel is in-app only. Do not add channel selectors, quiet hours, digest
  cadence, or per-kind mute controls.
- **Rationale**: D-08 and FR-33 establish one in-app channel, so there is no alternate channel
  or cadence to select. FR-32 already defines the user-controlled scope. Additional controls
  would invent requirements beyond the agreed set.
- **Alternative**: Add per-category or per-subscription switches. Rejected because neither the
  brief nor the refined requirements define a separate mute or channel behavior.
- **Proposal owner**: Ivo, 2026-11-17; affected-owner approval pending.

## R2. Read state in the API MVP (feature-level extra decision)

- **Decision**: Include persisted read state and an owner-only mark-read endpoint in the 008 MVP.
  Feature 009c may consume the endpoint when its UI is ready; the 008 API is not gated on that
  UI.
- **Rationale**: `read_at` already exists in the notifications migration, so the endpoint is a
  small API operation rather than a schema prerequisite. The inbox resource includes read state,
  and deferring the endpoint would force another API revision without reducing implementation
  work.
- **Alternative**: Defer all read/unread behavior to 008 completion. Rejected; the team plan's
  later read/unread item is interpreted as UI consumption, not a reason to withhold the API.
- **Extra decision**: Ivo, 2026-11-17; not a shared decision-log entry.

## R3. Disruption notification eligibility (proposed D-20; 005 producer contract in PR #90)

- **Decision**: Match published `DisruptionChanged` events with status `active`, `closed`, or
  `dismissed` against the same subscription scopes. Resolution notices say the disruption "no
  longer applies". Automatic delay notices describe the threshold, not the current
  `delay_minutes`; future-start notices include the start date in Europe/Lisbon time.
- **Rationale**: Simão's 005 producer contract in PR #90 (2026-11-26 and 2026-11-30) specifies
  publication for active, closed, and dismissed changes, plus optional UTC `starts_at` and
  `ends_at` fields. FR-35 requires at-most-once notification per event. The 008 consumer does not
  infer changes that 005 does not publish.
- **Alternative**: Notify only on active changes. Rejected after the producer contract specified
  passenger-visible close/dismissal events; omitting them would leave subscribers without the
  resolution.
- **Proposal owner**: Ivo for the 008 consumer side, 2026-11-17; affected-owner approval remains
  pending.

## R4. Delivery and recovery (proposed D-21)

- **Decision**: SSE is best-effort live delivery. The persisted inbox is authoritative. A client
  opens the authenticated stream before recovering the persisted inbox from its separate,
  account-bound recovery checkpoint. It paginates until an empty page, advances the checkpoint
  only after consuming a non-empty page, leaves it unchanged on an empty page, and deduplicates
  HTTP and SSE items by notification id. SSE cursors are not recovery checkpoints. Cursor order
  is a per-account sequence allocated while holding a counter-row lock through transaction
  commit; `created_at` is display metadata only. The client reconciles after stream arrivals and
  periodically while connected, so a dropped frame is recovered without reconnecting. The
  server does not maintain or replay a missed-frame buffer. The stream ends at bearer-token
  expiry; an expired reconnect returns `401`, which the client treats as terminal and hands to
  the existing sign-in flow.
- **Rationale**: The project plan and existing service/nginx scaffold point to SSE, which is a
  simple server-to-client stream and avoids WebSocket complexity. Persistence already provides
  durable recovery, including after process restart, without per-client replay state. Opening
  the stream first closes the catch-up/live-delivery race. A serialized per-account counter is
  commit-safe because a later writer cannot allocate its sequence until the earlier transaction
  holding that counter lock commits or rolls back. A timestamp (including one assigned just
  before commit) is not commit-safe.
- **Alternatives**: Ordering by `(created_at, id)` is rejected because `now()` is the transaction
  start time and a transaction that commits late can sort before an already-consumed cursor.
  Sequence values allocated without a transaction-held per-account lock are also rejected because
  allocation order need not match commit order. Polling-only is not selected because the plan and
  scaffold already expose SSE; server-side replay buffers are not selected because they
  duplicate inbox durability and add connection state.
- **Proposal owner**: Ivo, 2026-11-17; affected-owner approval pending.

## R5. Renewal outcomes (proposed D-22, pending 011)

- **Decision**: Notify on `Renewed` and `Expired`; do not notify on `RetryScheduled`.
  Reconsider retry notices only if 011 Plan makes them passenger-visible.
- **Rationale**: FR-22 defines retries during a grace period and says the pass remains valid;
  `RetryScheduled` is not yet a terminal user-facing failure. The event contract deliberately
  distinguishes it from `Expired`. FR-34's failure notice is interpreted as terminal failure
  after retries.
- **Counterargument retained**: An early payment-failure warning could help a passenger update
  payment details. It is not included absent a 011 decision because it would create a new
  user-visible promise.
- **Proposal owner**: Ivo for the 008 consumer side, 2026-11-17; pending 011 owner approval.

## R6. Canonical routes (feature-level extra decision)

- **Decision**: Preserve `GET /api/v1/notifications`, `GET
  /api/v1/notifications/stream`, and the existing `/api/v1/subscriptions` prefix.
- **Rationale**: These paths already exist in the notifications scaffold, match the nginx proxy
  and 002 access-matrix route families, and avoid a route rename without functional value.
  `notifications` is the HTTP resource name; "inbox" remains the product concept.
- **Alternative**: Rename to `/api/v1/inbox`. Rejected because it would require extra proxy,
  access-matrix, and client changes.
- **Extra decision**: Ivo, 2026-11-17; not a shared decision-log entry.

## R7. Duplicate subscription requests (feature-level extra decision)

- **Decision**: A duplicate subscribe request returns `200` with the existing resource.
  Deleting by id returns `204` whether or not the subscription existed.
- **Rationale**: The schema's unique constraint already prevents duplicate rows. A retry is a
  no-op, not an error; idempotent success follows NFR-03 and is safer for clients retrying after
  an uncertain response. A `409` provides no actionable information.
- **Alternative**: Return `409` for duplicate subscribe. Rejected because clients can safely
  treat an identical retry as successful.
- **Extra decision**: Ivo, 2026-11-17; not a shared decision-log entry.

## Repository findings and unresolved cross-feature agreements

- `services/notifications/src/main.rs` already defines `GET`/`POST /api/v1/subscriptions`,
  `DELETE /api/v1/subscriptions/{id}`, `GET /api/v1/notifications`, and
  `GET /api/v1/notifications/stream`, but all return requirement-tagged `501` responses.
- `services/notifications/migrations/0001_inbox_and_subscriptions.sql` already defines
  `subscriptions`, `processed_events`, and `notifications`, including `read_at` and unique
  `(account_id, event_id)`. Applied migrations must remain immutable; any indexes/constraints
  needed by the implementation belong in a new migration.
- The shared event types `DisruptionChanged` and `PassRenewal` exist in
  `crates/contracts/src/core_events.rs`. The observed core producer path currently publishes
  `TicketIssued`; disruption and renewal producer work remains with 005 and 011.
- NATS JetStream consumers are at-least-once and retry failed handlers. The event marker and
  generated inbox rows therefore need one transaction before acknowledgement.
- `web/nginx.conf` already routes notification and subscription paths, disables SSE buffering,
  and sets a long read timeout.
- 005's producer contract in PR #90 specifies published changes, status visibility, optional
  timing fields, and trip-scope identifiers. Contract merge and affected-owner review remain
  gates; consumer tests for `starts_at`/`ends_at` depend on the fields landing in
  `crates/contracts`.
- 011 Plan must confirm event ownership and whether it agrees with the 008 choice not to notify
  `RetryScheduled`.
- The 002 access-matrix owner must review the exact `/read` endpoint and the passenger-only
  session-verification rule. The 009 owner should review the cursor/SSE client contract.
- `notifications` verifies bearer sessions independently and has a committed development
  fallback for `AUTH_SESSION_SECRET`. Therefore its `APP_ENV=production` guard must reject an
  unset or development-default secret before connecting to PostgreSQL or NATS; core-api's guard
  cannot protect this independently deployable service (AUTH-016, NFR-10).

No behavior implementation, tests, builds, or owner approvals are claimed by this research.
