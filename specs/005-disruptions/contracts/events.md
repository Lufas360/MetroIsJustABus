# `DisruptionChanged` (core.v1.disruption.changed, version 1)

Producer: `core-api` (feature 005) through the transactional outbox (NFR-09). Consumer:
notifications (008). Requirements: DIS-015 to DIS-018, FR-34. Type
`contracts::core_events::DisruptionChanged`, `event_type` `core.disruption_changed`,
`schema_version` 1, in the shared `Envelope`.

## Payload

```json
{
  "disruption_id": "uuid",
  "scopes": [{ "kind": "trip", "id": "U1-portagem-hospital.wd.123" }],
  "dated_trip_id": "U1-portagem-hospital.wd.123@2026-12-01",
  "kind": "delay",
  "status": "active",
  "source": "telemetry",
  "delay_minutes": 6,
  "description": "Trip delayed by more than 5 minutes.",
  "starts_at": "2026-12-01T08:21:40Z"
}
```

**Added by 005** (spec review 2026-11-29): `starts_at` and `ends_at`, optional, UTC, the
disruption's period after the change. Absent fields deserialize as `None`, so the change is
compatible and the version stays 1 (`crates/contracts/src/lib.rs`: add fields as optional, bump only
for breaking changes). 005 always sends `starts_at`; `ends_at` is omitted while the period has no
end. For an automatic disruption, `starts_at` is when it opened or was last reopened (a reopen
clears `ends_at`) and `ends_at` is set on the closed event. Rust code building the struct with a
literal adds `starts_at: None, ends_at: None` (research R7).

**009c additive v1 proposal, pending owner review.** `dated_trip_id`
is optional and omitted when the producer lacks an exact service instance.
Automatic disruptions use the stored 001 dated trip identifier while their
scopes still include its planned trip. This applies throughout the disruption
lifecycle and to staff edits that retain that scope. A staff edit removing
the corresponding scope omits the dated identity. A planned-only operator
disruption also omits it. The corresponding `trip` scope keeps its planned ID.
Older consumers can ignore the added field and older producers may omit it.

## When an event is published

Exactly once for each of these changes, and never otherwise (DIS-015, owner answer on PR #83):

| Change | `status` | `source` |
| --- | --- | --- |
| Automatic disruption opens or reopens (not while a close is pending on a never-published one, research R3) | `active` | `telemetry` |
| Operator creates a disruption | `active` | `operator` |
| Operator edits or extends (including reactivating a closed one) | `active` (or the stored status) | `operator` |
| Closed: hold ends, last stop, operator close, period end, replaced by an operator disruption | `closed` | stored source |
| Operator dismisses | `dismissed` | `operator` |

Not published: a change of only the delay of an open automatic disruption; a pending close that is
cancelled within the hold; a staff save that changes nothing; a batch of feed entries whose net
effect leaves status, period and scopes unchanged (DIS-007); the close or dismissal of an automatic
disruption that was never published (research R3, R5).

## Field rules

- `scopes`: automatic disruptions carry exactly one `trip` scope with the planned trip id (DIS-005);
  operator disruptions carry 1 to 20 scopes. 008 matches exactly (DIS-017).
- `delay_minutes`: for disruptions with `origin = automatic`, taken over or not, the delay at
  publication rounded up to whole minutes (above 5 when it opens); not the current delay, which live
  tracking shows (DIS-016). For `origin = operator`, absent.
- `description`: plain text, at most 500 characters; English fixed text for automatic ones.

## Ordering and delivery

- Events of one disruption are enqueued in the order of its changes, with the outbox row's
  `created_at` set after the disruption lock is held, so the relay publishes them in that order
  (DIS-018, research R7).
- The envelope's `event_id` is the JetStream message id; a relay retry after a crash is deduplicated
  by JetStream, and 008 deduplicates by `event_id` (FR-35).
- With the broker down, events wait in the outbox and are published when it returns; none are lost
  (NFR-13).
