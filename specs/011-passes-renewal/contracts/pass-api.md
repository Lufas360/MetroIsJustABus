# Pass API (additive to the 006 and 007 contracts)

**Status**: Draft for review. Versioned by the `/api/v1` prefix; every change below is an
optional field or an already reserved route, so no version bump.
**Producer**: `core-api` | **Consumers**: passenger web (009d), admin console (010), validator (007)
**Requirements**: FR-18, FR-22, FR-43, NFR-11, PAS-001, PAS-008, PAS-011, PAS-012, PAS-017
Shared types live in `crates/contracts/src/api.rs`. Errors use the shared `ApiError` body.

## Ticket types: `GET /api/v1/ticket-types` (public, unchanged route)

`TicketTypeResponse` gains `kind`; the list now has three rows ordered by id:

```json
[
  { "id": "3-day-pass", "name": "3-day pass", "price_cents": 600, "currency": "EUR", "kind": "pass_days" },
  { "id": "monthly-pass", "name": "Monthly pass", "price_cents": 3000, "currency": "EUR", "kind": "pass_monthly" },
  { "id": "single-ride", "name": "Single ride", "price_cents": 150, "currency": "EUR", "kind": "single_ride" }
]
```

`kind` is one of `single_ride`, `pass_days`, `pass_monthly`. A consumer must treat an unknown
`kind` as a ticket it cannot describe, not as an error.

## Buying a pass: `POST /api/v1/orders` (`Pa`, unchanged)

Same request and responses as 006 (`ticket_type_id`, `card_number`, `Idempotency-Key`). The price
is the type's price, never the request's. For `monthly-pass` the order's card is kept for
renewal (research R3) and never returned. Declined, timeout and conflict outcomes are exactly
those of 006.

## Tickets: `GET /api/v1/tickets` (`Pa`, unchanged route)

`TicketResponse` gains two optional fields, omitted for a single ride:

```json
{
  "ticket_id": "uuid",
  "order_id": "uuid",
  "ticket_type_id": "monthly-pass",
  "issued_at": "2026-12-05T10:00:00Z",
  "valid_until": "2027-01-05T10:00:00Z",
  "renewal": {
    "enabled": true,
    "status": "active",
    "attempt": 0,
    "next_attempt_at": "2027-01-05T10:00:00Z",
    "grace_ends_at": null
  }
}
```

After a declined charge the same pass shows the reason and the grace period:

```json
"renewal": {
  "enabled": true,
  "status": "grace",
  "attempt": 1,
  "next_attempt_at": "2027-01-06T10:00:03Z",
  "grace_ends_at": "2027-01-08T10:00:03Z",
  "last_failure": "declined"
}
```

| Field | Meaning |
| --- | --- |
| `valid_until` | UTC end of the pass's current validity: the paid period end, or the grace end while retrying. All times are UTC; clients show Europe/Lisbon (NFR-11) |
| `renewal` | present only for a monthly pass |
| `renewal.enabled` | false after the passenger cancelled; never true again |
| `renewal.status` | `active`, `grace` or `expired` |
| `renewal.attempt` | the last attempt number in the current period, 0 to 4 |
| `renewal.next_attempt_at` | when the next step is due; null when `expired` |
| `renewal.grace_ends_at` | set only while `status` is `grace` |
| `renewal.last_failure` | optional, omitted when there is none: `declined` when the last charge of the current period was declined or never recorded, `unknown` while a charge has no known outcome yet and nothing has been granted (PAS-015). No other detail is ever returned |

A 3-day pass has `valid_until` and no `renewal`. All instants are UTC; showing them in Europe/Lisbon time is the client's job (009d). The card, the charge id and the idempotency keys
of attempts are never returned.

## Cancel renewal: `DELETE /api/v1/tickets/{id}/renewal` (`Pa`, row already in the access matrix)

| Case | Answer |
| --- | --- |
| owner, monthly pass, renewal on | `204`; renewal off, card erased; the pass stays valid until the paid period or the grace period ends and nothing more is charged |
| owner, renewal already off | `204`, nothing changes |
| owner, pass in grace | `204`; no further retry; the pass expires at `grace_ends_at` |
| other account, device, missing id, a single ride or 3-day pass, an expired pass | `404` `not_found`, indistinguishable from a missing ticket (AUTH-009) |
| no or invalid session | `401`; any non-passenger role `403` (access matrix) |

There is no route to switch renewal back on: a passenger buys a new pass.

## Validation of passes: `POST /api/v1/validations` (`Dv(validator)`, unchanged route)

The request and response shapes of 007 apply. For a pass ticket:

- inside its period (`now < valid_until`): accepted, for any number of journeys, never consumed;
- at or after `valid_until`: rejected with reason `expired`;
- a scan of the same pass on the same bus less than 2 minutes after an accepted validation is a
  `rescan` (the 007 rule);
- the first accepted journey is recorded as `first`; later journeys, on any bus, as `transfer`.
  For a pass `transfer` means "a later journey", not "a different bus";
- the response's `valid_until` is the pass's `valid_until` at the time of the decision.

A pass whose renewal is being charged is validated by its committed `valid_until` only; the
route never waits on the payment provider.
