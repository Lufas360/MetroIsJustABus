# PR #118 consumer data model

| Entity | Fields and rules |
|---|---|
| Passenger session | Server-confirmed account ID and passenger role from 002, with the session bearer token for protected calls. |
| Pending purchase intent | Idempotency UUID and demonstration method in session storage keyed by account ID. Persist before order requests. Reuse UUID and method during recovery; clear after a terminal result. |
| Fare | Ticket type ID, integer price in cents and currency from 006. The purchasable type is `single-ride`. |
| Order | Lookup uses the intent UUID. `pending` and `paid` continue polling. `issued` and `failed` end the intent. Transport uncertainty leaves it recoverable. |
| Wallet ticket | Ticket ID, type ID and issue timestamp. Show three per page within the latest 100 returned by the API. |

Producer definitions and state transitions are in the
[006 data model](../006-ticket-purchase/data-model.md).
