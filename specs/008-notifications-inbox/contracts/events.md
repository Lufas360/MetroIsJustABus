# Core Events Consumed by Notifications

**Status**: Draft for review; producer-side behavior remains with 005 and 011.
**Consumer**: `notifications`
**Stream**: JetStream `CORE`, subject filter `core.v1.>`
**Requirements**: FR-34, FR-35, NFR-02, NFR-03, NFR-09

The payload is the shared `contracts::Envelope<T>` shape:

```json
{
  "event_id": "2e9fc991-0418-466c-90b2-cba8cc0af902",
  "event_type": "core.disruption_changed",
  "schema_version": 1,
  "occurred_at": "2026-11-17T15:00:00Z",
  "data": {}
}
```

The `event_id` is the idempotency identity. The same id on redelivery must not create another
notification. The consumer acknowledges only after the processed marker and all notification
rows commit together.

## Supported Event Contracts

### `core.v1.disruption.changed`

Shared type: `contracts::core_events::DisruptionChanged`, type
`core.disruption_changed`, schema version `1`.

Relevant fields:

```json
{
  "disruption_id": "uuid",
  "scopes": [
    { "kind": "line", "id": "U1" },
    { "kind": "stop", "id": "stop-opaque-id" },
    { "kind": "trip", "id": "trip-opaque-id" }
  ],
  "kind": "delay",
  "status": "active",
  "source": "telemetry",
  "delay_minutes": 6,
  "description": "Trip delayed by more than 5 minutes.",
  "starts_at": "2026-12-01T08:21:40Z"
}
```

| Field | Optional | Meaning |
| --- | --- | --- |
| `starts_at` | Yes | UTC start of the disruption period after this change; 005 always sends it. |
| `dated_trip_id` | Yes | 009c additive v1 proposal. Exact 001 service instance when supplied by 005. |
| `ends_at` | Yes | UTC end of the disruption period after this change; 005 omits it while there is no end and sets it on a closed event. |

005 adds both fields in the producer contract in PR #90. Omitted fields deserialize as absent
in v1. Consumer tests for payloads with and without these fields depend on the contract landing
in `crates/contracts`.
- `active`, `closed`, and `dismissed` statuses are eligible for notification matching. For all
  three statuses, match subscriptions against the event scopes using the same exact-identifier
  rule; deduplicate matching passengers before inserts.
- Notification copy is status-aware: closed and dismissed notices say the disruption "no longer
  applies". For an automatic delay, use threshold wording such as "Delayed by more than 5 minutes.
  Check live tracking for the current delay." Do not present `delay_minutes` as the current
  delay. If `starts_at` is in the future, include its date in Europe/Lisbon time.
- Notification title/body are derived from the event data; `description` is rendered as
  untrusted text.
- A passenger matches when at least one of their subscriptions exactly matches any event scope.
  The union of matching accounts is deduplicated before inserts.
- 005's event contract in PR #90 defines which changes are published; 008 only notifies for
  published events and does not infer events from unreported delay-only changes.
- 005's contract in PR #90 defines automatic `trip` scopes as planned-trip ids. Those ids follow
  the 001 identifier contract; 008 compares them exactly and performs no parsing or normalization.
- Under the 009c proposal, a present `dated_trip_id` contributes one additional exact `trip`
  target to the same deduplicated union. A payload that omits it matches only its original
  scopes. A planned trip ID alone does not match subscriptions to dated instances.
- Automatic and operator-originated disruption events are treated alike for each eligible
  status, as required by FR-34.

### `core.v1.pass.renewal`

Shared type: `contracts::core_events::PassRenewal`, type `core.pass_renewal`, schema version
`1`.

Relevant fields:

```json
{
  "ticket_id": "uuid",
  "account_id": "uuid",
  "attempt": 3,
  "outcome": "renewed"
}
```

- `renewed`: create one notification for `account_id`.
- `expired`: create one notification for `account_id`.
- `retry_scheduled`: mark the event processed without a notification in this draft.
- This notification is addressed directly to the event account; it does not require a network
  subscription.
- 011 must approve that its event meaning and publication are consistent with this rule.

## Unrelated and Invalid Events

- Other known core events are acknowledged without creating notifications; FR-34 does not
  require ticket-issued notices. For `TicketIssued`, `event_type` is `core.ticket_issued` and
  its NATS subject is `core.v1.ticket.issued`.
- Permanently invalid payloads (invalid JSON/envelopes, invalid supported-event data, or an
  unsupported schema version for a supported event) are recorded in the notifications-owned
  `notification_anomalies` table. The SHA-256 payload hash is unique, so identical poison
  payloads are quarantined once. Store the original payload, readable UUID `event_id` and
  `event_type`, reason, and quarantine timestamp. Acknowledge only after the anomaly insert
  commits; an insert or commit failure remains an error and is retried rather than quarantined
  as a database failure (FR-35, NFR-03, NFR-09).
- Database errors during normal event processing remain errors and must not create anomaly
  rows. After a malformed event is durably quarantined, the consumer can continue to later
  valid events.
- Producer publication uses the existing transactional outbox and JetStream message id from the
  event envelope. Notifications never publishes a replacement core event.
