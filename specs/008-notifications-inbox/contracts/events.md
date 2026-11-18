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
  "delay_minutes": 8,
  "description": "Service is delayed"
}
```

- Only `status: "active"` is eligible in this draft. Notification title/body are derived from
  the event data; `description` is rendered as untrusted text.
- A passenger matches when at least one of their subscriptions exactly matches any event scope.
  The union of matching accounts is deduplicated before inserts.
- 005 must confirm whether active edits create new passenger-visible events and whether
  `closed`/`dismissed` events should produce resolution notices. Those cases are not a promise
  in this draft.
- 005 must confirm that `trip` scope ids use the same opaque identifier form sent by 008
  subscribers; 008 performs no id parsing or normalization.
- Automatic and operator-originated active disruptions are treated alike, as required by
  FR-34.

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

- Other known core events such as `core.v1.ticket.issued` are acknowledged without creating
  notifications; FR-34 does not require ticket-issued notices.
- A malformed payload or unsupported schema version must not be acknowledged as successfully
  processed. The implementation must surface the error and follow the platform consumer's
  redelivery behavior; poison-message handling remains subject to review before implementation.
- Producer publication uses the existing transactional outbox and JetStream message id from the
  event envelope. Notifications never publishes a replacement core event.
