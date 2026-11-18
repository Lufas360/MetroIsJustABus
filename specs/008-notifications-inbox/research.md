# Research and Decisions: Notifications Inbox

Date: 2026-11-17. This draft records feature-owner answers and repository evidence for 008.
D-19, D-20, D-21, and D-22 are proposals in the shared requirements decision log, not approved
decisions; D-20 is pending 005 and D-22 is pending 011. The remaining feature-level choices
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

## R3. Disruption notification eligibility (proposed D-20, pending 005)

- **Decision**: Match `DisruptionChanged` events with `status = active`. Closed/dismissed
  follow-ups are not promised by the 008 MVP. If 005 Plan establishes that those events are
  emitted and passenger-visible, 008 can add their rule after owner review.
- **Rationale**: FR-34 names disruptions but not resolution notices. The event contract has
  `Active`, `Closed`, and `Dismissed`, but their passenger meaning and producer emission belong
  to 005. A resolution message must not be promised before the producer contract backs it.
- **Alternative**: Notify on every status change or always send a resolution notice. Deferred
  pending 005 because it would set a user expectation not stated by FR-34.
- **Counterpoint retained**: A resolution notice could be useful to passengers, but the
  producer-side meaning is not settled here.
- **Proposal owner**: Ivo for the 008 consumer side, 2026-11-17; pending 005 owner approval.

## R4. Delivery and recovery (proposed D-21)

- **Decision**: SSE is best-effort live delivery. The persisted inbox is authoritative. A client
  reconnects by refetching from an opaque `since` cursor; the server does not maintain or replay
  a missed-frame buffer.
- **Rationale**: The project plan and existing service/nginx scaffold point to SSE, which is a
  simple server-to-client stream and avoids WebSocket complexity. Persistence already provides
  durable recovery, including after process restart, without per-client replay state.
- **Alternatives**: Polling-only is not selected because the plan and scaffold already expose
  SSE; server-side replay buffers are not selected because they duplicate inbox durability and
  add connection state.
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
- 005 Plan must confirm whether active edits emit passenger-visible `DisruptionChanged` events,
  whether closed/dismissed events are emitted and passenger-visible, and whether trip scopes use
  the exact identifiers supplied by 001 subscriptions.
- 011 Plan must confirm event ownership and whether it agrees with the 008 choice not to notify
  `RetryScheduled`.
- The 002 access-matrix owner must review the exact `/read` endpoint and the passenger-only
  session-verification rule. The 009 owner should review the cursor/SSE client contract.

No behavior implementation, tests, builds, or owner approvals are claimed by this research.
