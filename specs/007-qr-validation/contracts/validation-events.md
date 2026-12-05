# Validation event v1 (QRV-014; NFR-09, NFR-10)

One new event on the existing core stream, written through the transactional outbox. Type in
`crates/contracts/src/core_events.rs` next to `TicketIssued`. Proposed, not approved.

| Field | Value |
| --- | --- |
| Rust type | `TicketValidated` |
| `TYPE` | `core.ticket_validated` |
| `VERSION` | `1` |
| Subject | `core.v1.ticket.validated` |

Payload (inside the standard `Envelope`, whose `event_id` is the outbox row id):

```json
{
  "validation_id": 2210,
  "ticket_id": "0b6f6a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
  "kind": "first",
  "bus_id": "bus-01",
  "validated_at": "2026-11-16T10:02:11Z",
  "valid_until": "2026-11-16T11:02:11Z"
}
```

Rules:

- Written in the same transaction as the `first` or `transfer` validation row. A rolled-back
  validation publishes nothing; a stream outage delays publishing and never fails a validation
  (NFR-10, the same relay as `core.v1.ticket.issued`).
- Not written for `rescan` (not a journey) or for rejections.
- No account id, no email, no token. The ticket id is the only link back to a passenger, and only
  `core-api` can resolve it.
- Delivery is at least once; the relay deduplicates by event id in JetStream. A consumer
  deduplicates on `validation_id`.
- No consumer is built by this feature. In particular occupancy (feature 012) must not read it
  (constitution IV: ticketing and occupancy do not change each other). A later fare-evasion report
  (FR-31, stretch) is the expected reader.
- Contract tests on the producer side: serialisation round trip, the subject, `kind` limited to
  `first` and `transfer`, and that no field named `account_id` or `token` exists. The consumer-side
  test arrives with the first consumer.
