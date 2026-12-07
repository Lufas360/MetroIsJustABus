# Ticket administration API (010f; FR-38, FR-41, FR-43)

Proposed; the PR review is the contract review (team plan H4). Types are in
`crates/contracts/src/api.rs`. Every route is for operators and administrators (`Op`). A change and
its audit entry commit together; if the entry cannot be stored the answer is
`503 database_unavailable` and nothing changed (AUD-004).

## Ticket types

`GET /api/v1/admin/ticket-types` answers every type, also those off sale, ordered by id:

```json
[{ "id": "3-day-pass", "name": "3-day pass", "price_cents": 600, "currency": "EUR",
   "kind": "pass_days", "period_days": 3, "active": true }]
```

`POST /api/v1/admin/ticket-types` takes `{id, name, price_cents, kind, period_days?}` and answers
`201` with the type, on sale at once. `409 ticket_type_exists` when the id is taken.

`PUT /api/v1/admin/ticket-types/{id}` takes `{name, price_cents, active}` and answers `200` with the
type; `404` when there is none. Kind and days cannot change, because tickets were sold under them.
The last of two concurrent edits wins and each has its audit entry. The same values again change
nothing and write no entry.

| Field | Rule (`422 invalid_request` otherwise) |
| --- | --- |
| `id` | `[a-z0-9][a-z0-9-]{1,62}` |
| `name` | trimmed, 1 to 100 characters, no control characters |
| `price_cents` | integer, 1 to 2147483647; EUR only (D-17) |
| `kind` | `single_ride`, `pass_days` or `pass_monthly` |
| `period_days` | 1 to 3650 for `pass_days`, absent for the others |

An order keeps the amount it was created with. Later purchases use the new price, and so does the
next renewal charge of a monthly pass (011 reads the price when it charges). A type off sale cannot
be bought; its tickets stay valid and its passes keep renewing.

## Tickets

`POST /api/v1/admin/tickets/search` takes exactly one of `{"ticket_id": "<uuid>"}` and
`{"email": "<address>"}`. It is a `POST` so that an email never reaches an access log.

```json
{ "items": [{ "ticket_id": "…", "order_id": "…", "account_id": "…", "ticket_type_id": "monthly-pass",
              "issued_at": "…", "valid_until": "…", "first_validated_at": null, "voided_at": null,
              "renewing": true }],
  "more": false }
```

Newest first, at most 100; `more` says that older ones exist, which are found by id. An unknown
ticket, an unknown account and an account without tickets are all an empty list. No answer holds an
email, a card or a QR token.

`POST /api/v1/admin/tickets/{id}/void` (no body) answers `200` with the ticket; `404` when there is
none.

- Every later validation is rejected as `used` (007, QRV-006).
- A monthly pass stops renewing and its stored card is erased, in the same transaction. A charge
  already sent to the payment provider is not recalled, as when a passenger cancels (PAS-018).
- It refunds nothing and cannot be undone (refunds are stretch scope).
- Repeating it answers the same ticket and writes no second entry.

Passengers do not see that a ticket was voided in `GET /api/v1/tickets`; adding it there is a change
to 006's contract and is left to its owner.
