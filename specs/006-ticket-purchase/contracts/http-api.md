# HTTP API v1: tickets and orders

**Status**: Draft for review. Versioned by the `/api/v1` prefix.
**Producer**: `core-api` | **Consumers**: passenger web (009b), later admin (010) and validator (007)
**Requirements**: FR-03, FR-18, FR-19, FR-21, FR-43, NFR-03

Access follows the [002 access matrix](../../002-auth-roles-devices/contracts/access-matrix.md).
Credentials are the 002 bearer session token. Errors use the shared `ApiError` body
(`error`, `message`, optional `requirement`); values `unauthenticated` (401), `forbidden`
(403), `invalid_request` (422), `not_found` (404) and `database_unavailable` (503) are the 002
values. New values are listed under "Errors". Shared types will live in
`crates/contracts/src/api.rs` and be mirrored in `web/src/api/types.ts` by 009b.

## Routes

| Method and path | Access | Purpose |
| --- | --- | --- |
| `GET /api/v1/ticket-types` | P | active ticket types and prices |
| `POST /api/v1/orders` | Pa | buy a ticket; idempotent on `Idempotency-Key` |
| `GET /api/v1/orders/{id}` | Pa | current state of the caller's own order. **New row in the access matrix** |
| `GET /api/v1/tickets` | Pa | the caller's issued tickets |

`GET /api/v1/tickets/{id}/qr` (007) and `DELETE /api/v1/tickets/{id}/renewal` (011) stay `501`.

## `GET /api/v1/ticket-types`

`200 OK`, array of:

```json
{ "id": "single-ride", "name": "Single ride", "price_cents": 150, "currency": "EUR" }
```

## `POST /api/v1/orders`

Headers: `Authorization: Bearer <session>`, `Idempotency-Key: <UUID>` (required; the client
generates one per purchase intent and reuses it on every retry of that intent).

Body:

```json
{ "ticket_type_id": "single-ride", "card_number": "4242424242424242" }
```

There is no price or amount field; a client-supplied price is rejected as `invalid_request`
(unknown fields are denied). `card_number` is passed to the provider and never stored or
logged.

Responses carry an `OrderResponse` unless stated otherwise:

```json
{
  "order_id": "123e4567-e89b-12d3-a456-426614174000",
  "state": "issued",
  "ticket_type_id": "single-ride",
  "amount_cents": 150,
  "currency": "EUR",
  "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f",
  "failure_reason": null,
  "created_at": "2026-11-09T10:00:00Z",
  "updated_at": "2026-11-09T10:00:01Z"
}
```

`state` is `pending`, `paid`, `issued` or `failed`. `ticket_id` is set only when `issued`.
`failure_reason` is `card_declined` or `payment_not_recorded` only when `failed`.

| HTTP | When | Body |
| --- | --- | --- |
| 201 Created | this request created the order and it reached `issued` | `OrderResponse` (`issued`) |
| 200 OK | replay of an `issued` order (same key, same content) | `OrderResponse` (`issued`) |
| 202 Accepted | outcome not yet known: provider timeout, another request holds the order, or the order is `pending`/`paid` awaiting recovery | `OrderResponse` (`pending` or `paid`) |
| 402 Payment Required | the order is `failed` with `card_declined` (first request or replay) | `OrderResponse` (`failed`) |
| 402 Payment Required | the order is `failed` with `payment_not_recorded` (replay after reconciliation) | `OrderResponse` (`failed`) |
| 409 Conflict | `idempotency_conflict`: key used with different content, or key belongs to another account; the provider's own `409` for the same key | `ApiError`, no order change |
| 422 Unprocessable | `invalid_request`: missing or non-UUID `Idempotency-Key`, unknown or inactive `ticket_type_id`, missing card, unknown body field | `ApiError`; no order is created |
| 401 / 403 | no valid session / wrong role | `ApiError`; no order is created |
| 503 | `database_unavailable` | `ApiError`; no order is created only when the failure happens before the order row exists. After that point (including a provider approval whose result was not saved) the outcome is unknown: the client keeps the same `Idempotency-Key` and retries or queries `GET /api/v1/orders/{id}` with it |

Client guidance: on `202` or on any network failure, **replay the same request with the same
key** or poll `GET /api/v1/orders/{id}`; never generate a new key for the same intent. A new
key starts a new purchase and can cause a second charge.

## `GET /api/v1/orders/{id}`

`200 OK` with `OrderResponse` for an order owned by the caller. Another account's order and a
missing order both return `404 not_found`, and so does an `{id}` that is not a UUID (the handler
parses the path itself instead of using a typed extractor, so there is no framework-default
`400`). `{id}` is the idempotency key.

## `GET /api/v1/tickets`

Query: `limit` (integer 1 to 100, default 50). `200 OK`, newest first, only the caller's
tickets:

```json
[ { "ticket_id": "9f8e7d6c-5b4a-4c3d-8e2f-1a0b9c8d7e6f", "order_id": "123e4567-e89b-12d3-a456-426614174000",
    "ticket_type_id": "single-ride", "issued_at": "2026-11-09T10:00:01Z" } ]
```

An invalid `limit` is `422 invalid_request`. Validity and use state are added by 007 as optional
fields.

## Errors added by this feature

| HTTP | `error` | Meaning |
| --- | --- | --- |
| 409 | `idempotency_conflict` | same key, different content or another owner |
| 402 | (no `ApiError`; body is `OrderResponse` with `state: failed`) | payment declined or not recorded |

`payment_unavailable` is deliberately not an error value: an unreachable or slow provider is a
`202` with an unresolved order, because the outcome may already be a charge.

## Logging and privacy

No handler or client logs the request body, the card number or the `Authorization` header. The
log fields allowed for this feature are order id, account id, state transition, and provider
status code.
