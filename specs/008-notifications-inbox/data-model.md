# Data Model: Notifications Inbox

The notifications service owns its schema in the PostgreSQL 17 `notifications` database,
separate from core-api's `core` database. Other services communicate through HTTP and the
versioned core event stream; they do not read these tables.

Existing migration: `services/notifications/migrations/0001_inbox_and_subscriptions.sql`.
It already creates all three entities below, including `read_at` and the uniqueness constraints.
Do not edit an applied migration. Add any required indexes or constraints in a later append-only
migration after query plans and migration behavior are reviewed.

Migration `0003_notification_anomalies.sql` adds the permanent-invalid-event quarantine described
below; it does not change the existing inbox entities.

The cursor contract requires an append-only migration to add the sequence allocator and each
notification's per-account delivery sequence. The migration must backfill existing rows
deterministically and initialize each account's counter before the service starts writing with
the new ordering. `0001` remains unchanged.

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
under the 001 identifier contract. 005's contract in PR #90 uses planned-trip ids for automatic
trip scopes; 008 compares those ids exactly with subscriber targets.

## `processed_events` (FR-35, NFR-03, NFR-09)

One row records a core `event_id` that has been successfully processed. The event id is unique.
The processed marker and every notification produced by that event are committed in the same
transaction. Events with no matching subscribers are still marked processed in that
transaction, so redelivery does not repeat matching work.

## `notification_anomalies` (FR-35, NFR-03, NFR-09)

One row stores a permanently invalid event payload that cannot be processed because its JSON
envelope, supported-event data, or supported-event schema version is invalid. The 32-byte
SHA-256 of the exact payload is the primary key, making quarantine idempotent for byte-identical
redeliveries.

| Column | Type | Rules |
| --- | --- | --- |
| `payload_hash` | bytea | Primary key; 32-byte SHA-256 of the original payload |
| `payload` | bytea | Exact original event payload |
| `event_id` | UUID nullable | Set when a UUID can be read from the envelope |
| `event_type` | text nullable | Set when a string can be read from the envelope |
| `reason` | text | Validation error that made the event permanently invalid |
| `quarantined_at` | timestamptz | UTC time the anomaly was durably recorded |

The consumer acknowledges a permanently invalid event only after the anomaly insert transaction
commits. A repeated identical payload conflicts on `payload_hash`, commits without another row,
and is then acknowledged. Database errors, including anomaly insert or commit failures, are not
permanent event-validation failures: return the error so the consumer retries, and do not write an
anomaly row for a database failure.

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
| `created_at` | timestamptz | UTC display timestamp; PostgreSQL `now()` is transaction-start time and this value is not cursor ordering |
| `delivery_sequence` | bigint | Positive, unique per account, increasing in serialized commit order; cursor ordering value |
| `read_at` | timestamptz nullable | Null until owner marks the item read |

Unique `(account_id, event_id)` enforces at most one notification per passenger and event even
when one event matches multiple subscriptions or is concurrently redelivered. Read state belongs
to the inbox row and is not event state.

## Commit-Safe Inbox Order

Add a `notification_counters` table keyed by `account_id`, with the last allocated
`last_sequence` (starting at zero). In the same transaction that inserts a notification, the
writer creates the counter row if absent, locks and increments it, writes the returned value to
`notifications`, and holds the row lock through commit or rollback. The notification and counter
update are atomic. A later writer for that account cannot allocate a sequence until the prior
lock holder commits or rolls back, so any later-visible row has a greater sequence. A rolled-back
write does not advance the counter. When one event creates notifications for several accounts,
acquire counter rows in stable ascending `account_id` order to avoid lock-order deadlocks.

Add a unique constraint/index on `(account_id, delivery_sequence)`. Cursor pagination filters
strictly after the sequence and orders by `delivery_sequence ASC`; `created_at` and `id` are not
part of the order. The opaque cursor binds the authenticated account id and sequence. A sequence
may have gaps if a committed transaction does not ultimately insert a row, so clients use strict
ordering, not arithmetic adjacency, to paginate.

The migration backfill assigns existing rows a stable initial order by
`created_at ASC, id ASC` and seeds each account counter to its maximum assigned sequence. This is
a one-time baseline, not a claim that timestamps are safe for future cursor order. The migration
must finish before the service accepts writes using this ordering.

## Event Processing Transaction

For each supported event:

1. Begin a PostgreSQL transaction.
2. Insert its `event_id` into `processed_events` with conflict handling. If it already exists,
   commit/return success without making new notifications.
3. For an `active`, `closed`, or `dismissed` disruption, find subscriptions matching any event
  scope, then deduplicate account ids before inserting. For `Renewed` or `Expired`, use the
  event's `account_id` directly. Ignore `RetryScheduled` in this draft. Process matching account
  ids in stable ascending order when allocating their delivery sequences.
4. For each notification to insert, increment and lock its account counter in this transaction,
   then insert the notification with that `delivery_sequence` and
   `ON CONFLICT (account_id, event_id) DO NOTHING`.
5. Commit. Only after commit succeeds may the JetStream consumer acknowledge the message.

A database error or failed commit returns an error to the consumer, which must not ack the
event. A crash before commit leaves neither a processed marker nor partial notification rows;
JetStream redelivery can retry. A crash after commit is safe because both marker and rows exist.
Malformed envelopes, invalid supported-event data, and unsupported versions of supported events
instead use the anomaly transaction above; successful quarantine commit allows acknowledgement
and lets later valid events continue.

## Inbox Cursor and Read State

Inbox ordering is `(delivery_sequence ASC)` for cursor traversal. The opaque, account-bound
cursor represents that sequence; `since` is exclusive. The response includes the next cursor for
the last returned item, or `null` for an empty page. Listing, cursor filtering, and mark-read
always constrain by the authenticated `account_id`.

The client's recovery checkpoint is distinct from SSE's `id`. It opens the stream before
catch-up, consumes pages in order, and advances the checkpoint only after consuming a non-empty
page. An empty page leaves the checkpoint unchanged. SSE items received during pagination are
deduplicated with HTTP items by notification `id` and do not advance the checkpoint.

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
