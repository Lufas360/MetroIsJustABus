# Data Model: Notifications Inbox

The notifications service owns its schema in the PostgreSQL 17 `notifications` database,
separate from core-api's `core` database. Other services communicate through HTTP and the
versioned core event stream; they do not read these tables.

Existing migration: `services/notifications/migrations/0001_inbox_and_subscriptions.sql`.
It already creates all three entities below, including `read_at` and the uniqueness constraints.
Do not edit an applied migration. Add any required indexes or constraints in a later append-only
migration after query plans and migration behavior are reviewed.

## `subscriptions` (FR-32)

Decision trace: proposed D-19.
The duplicate-subscription rule is a feature-level extra decision.

One row means that one passenger follows one opaque network target. `stop` is the service
identifier kind for a passenger-facing station.

| Column | Type | Rules |
| --- | --- | --- |
| `id` | UUID | Primary key, stable API resource id |
| `account_id` | UUID | Passenger owner from verified session `sub` |
| `target_kind` | text | Exactly `line`, `stop` (station), or `trip` |
| `target_id` | text | Opaque identifier from the 001 contract; compared exactly |
| `created_at` | timestamptz | UTC creation time |

Unique `(account_id, target_kind, target_id)` ensures a passenger has at most one
subscription to a target, including concurrent requests. A repeated POST returns the existing
row. A delete is idempotent. No separate notification-preferences entity is introduced.

Identifiers are not parsed or normalized. A trip reference may outlive the trip's active status
under the 001 identifier contract. 005 must publish trip-scope identifiers in the same form
that subscription requests use.

## `processed_events` (FR-35, NFR-03, NFR-09)

One row records a core `event_id` that has been successfully processed. The event id is unique.
The processed marker and every notification produced by that event are committed in the same
transaction. Events with no matching subscribers are still marked processed in that
transaction, so redelivery does not repeat matching work.

## `notifications` (FR-33..35)

Decision trace: read state is a feature-level extra decision; proposed D-20, D-21,
and D-22.

One row is one passenger-facing notification for one core event.

| Column | Type | Rules |
| --- | --- | --- |
| `id` | UUID | Primary key, stable inbox item identifier |
| `account_id` | UUID | Passenger owner; renewal event's account or matched subscription owner |
| `event_id` | UUID | Source event identifier |
| `title` | text | Non-empty display title |
| `body` | text | Display body; clients render as text, not trusted markup |
| `created_at` | timestamptz | UTC commit-time creation timestamp |
| `read_at` | timestamptz nullable | Null until owner marks the item read |

Unique `(account_id, event_id)` enforces at most one notification per passenger and event even
when one event matches multiple subscriptions or is concurrently redelivered. Read state belongs
to the inbox row and is not event state.

## Event Processing Transaction

For each supported event:

1. Begin a PostgreSQL transaction.
2. Insert its `event_id` into `processed_events` with conflict handling. If it already exists,
   commit/return success without making new notifications.
3. For an active disruption, find subscriptions matching any event scope, then deduplicate
   account ids before inserting. For `Renewed` or `Expired`, use the event's `account_id`
   directly. Ignore `RetryScheduled` in this draft.
4. Insert notifications with `ON CONFLICT (account_id, event_id) DO NOTHING`.
5. Commit. Only after commit succeeds may the JetStream consumer acknowledge the message.

A database error or failed commit returns an error to the consumer, which must not ack the
event. A crash before commit leaves neither a processed marker nor partial notification rows;
JetStream redelivery can retry. A crash after commit is safe because both marker and rows exist.

## Inbox Cursor and Read State

Inbox ordering is `(created_at ASC, id ASC)` for cursor traversal. The cursor is opaque to the
client and represents both values so items with equal timestamps are not skipped. `since` is
exclusive: only rows strictly after that cursor are returned. The response includes the next
cursor for the last returned item. Listing, cursor filtering, and mark-read always constrain by
the authenticated `account_id`.

Mark-read sets `read_at` only when it is null; repeated requests return the same persisted item
and timestamp. A notification owned by another account is not exposed or modified.

## Persistence and Lifecycle

- PostgreSQL `notifications` is already provisioned by `deploy/postgres/init.sql` and uses the
  existing `pgdata` persistent volume.
- Migrations complete before the service reports ready for data routes.
- Process memory and SSE connections do not own durable notification state.
- No cleanup/retention policy is defined; the project requirements keep business history
  permanently (A-05, FR-45).
- NATS retention, database errors, and consumer redelivery must not create a success-shaped
  notification that was not committed.
