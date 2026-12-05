# Pass renewal event

**Status**: Draft for review. Producer: `core-api` (011). Consumer: `notifications` (008).
**Stream**: JetStream `CORE`, subject `core.v1.pass.renewal`
**Requirements**: FR-22, FR-34, FR-35, NFR-03, NFR-09, PAS-009
Shared type: `contracts::core_events::PassRenewal`, type `core.pass_renewal`, schema version `1`
(the type already exists; this feature is its first producer).

```json
{
  "event_id": "uuid",
  "event_type": "core.pass_renewal",
  "schema_version": 1,
  "occurred_at": "2027-01-05T10:00:03Z",
  "data": {
    "ticket_id": "uuid",
    "account_id": "uuid",
    "attempt": 1,
    "outcome": "retry_scheduled",
    "next_attempt_at": "2027-01-06T10:00:03Z"
  }
}
```

| Field | Meaning |
| --- | --- |
| `attempt` | the attempt that produced the outcome, 1 to 4 (attempt 1 is the charge at period end, 2 to 4 are the retries); for `expired` the last attempt whose outcome was decided, 0 when none was (an attempt still unknown at expiry is not counted) |
| `outcome` | `renewed`: a charge was approved and a new period starts. `retry_scheduled`: a charge was declined and another is planned. `expired`: the pass stopped being valid |
| `next_attempt_at` | **new, optional**: UTC time of the next charge. Present only for `retry_scheduled`, omitted otherwise. Old consumers ignore it |

## Rules

- **Event identity**: `event_id` is a v5 UUID over `ticket_id`, the period number, `attempt` and
  `outcome`. The same decision is always the same id; redelivery is the same event (FR-35).
- **Exactly once per decision**: one event is enqueued with `outbox::enqueue` in the same
  transaction as the change it announces. A rolled-back step publishes nothing; a repeated or
  concurrent run produces no second event.
- **When**: `renewed` and `retry_scheduled` when the charge is decided (not when it is merely
  started or unknown). `expired` when the pass stops being valid, at the end of the grace period,
  at the end of a paid period with renewal off, or at the end of the renewal window with no
  charge (research R7, R8); not when the last retry fails.
- **No event** for an unknown outcome, a late approval after expiry, or a cancellation.
- **No personal or card data**: the event carries ids and numbers only.
- **Order**: events of one pass are ordered by the outbox; consumers must not rely on ordering
  across passes.

## Consumer notes (for 008's review)

- `renewed` and `expired` notify `account_id` directly, as the 008 draft says.
- FR-34 asks for notice of renewal failure. The 008 draft processes `retry_scheduled` without a
  notification. Whether to notify it is for 008's owner and 011's owner to settle in review; this
  feature emits it either way.
- `next_attempt_at` is UTC; a notice shows Europe/Lisbon time.
