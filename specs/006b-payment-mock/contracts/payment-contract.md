# Payment Contract v1

**Status**: Draft for review. Versioned by the `/api/v1` route prefix.
**Producer**: `payment-mock` | **Consumer**: `core-api` purchase flow
**Requirements**: FR-19, FR-20, FR-21, NFR-02, NFR-03, D-04

## Contract Rules

- `POST /api/v1/charges` accepts a JSON `ChargeRequest`; the UUID `idempotency_key` is in the body and is shared end to end by the purchase flow.
- A positive amount in cents and currency `EUR` are required. Only the test cards in [test-cards.md](test-cards.md) are accepted.
- An identical body with an existing key returns the original `ChargeResponse`, including the same `charge_id` and status.
- A different body with an existing key returns `409 idempotency_conflict`. The comparison includes every request field.
- Same-key requests are serialized atomically. Concurrent identical requests create at most one charge.
- A timeout-card key is reserved to its body but has no charge result; repeated identical requests do not create a charge, and lookup returns `404`.
- A response-lost card records an approved charge before the first request hangs. Same-key retry and lookup return the stored approval.
- A slow-card charge is recorded before the first response is delayed for five seconds. A retry or lookup can return the stored result without another delay.
- The ledger is in-memory only. A process restart loses the mapping and charges; callers must not treat it as durable provider reconciliation.
- The service never contacts a payment network or moves real money.

## Access

This records the decision for the access-matrix row `payment-mock: charge endpoint` in `specs/002-auth-roles-devices/contracts/access-matrix.md`: it is not an end-user route, is out of scope for 002, and is reachable only from `core-api` over the internal Compose network (decision for 006b/Ivo).

- The charge endpoints are for `core-api` only and MUST NOT be routed through nginx or the passenger web application.
- Version 1 has no authentication on payment-mock. Compose publishes container port `8080` as host port `8085`, bound to `127.0.0.1` by default; this host mapping is a local-development convenience only. Do not expose it as a public or end-user endpoint.
- An optional `X-Service-Token` check using the `Svc` access type from the 002 access matrix is a possible follow-up, not part of 006b.

## Shared Types

The Rust producer and consumer use `contracts::payment::ChargeRequest`, `ChargeResponse`, and `ChargeStatus`. JSON uses `snake_case` status values.

| Type | Fields |
| --- | --- |
| `ChargeRequest` | `idempotency_key: UUID`, `amount_cents: integer`, `currency: string`, `card_number: string`, `description: string` |
| `ChargeResponse` | `charge_id: UUID`, `status: approved\|declined`, `decline_reason: string\|null` |

## Error Semantics

Errors use the shared `ApiError` body with `error` and `message`; `requirement` is omitted when absent.

| HTTP | `error` | Meaning |
| --- | --- | --- |
| 409 | `idempotency_conflict` | Same key reused with a different request body |
| 422 | `invalid_request` | Unsupported card, non-positive amount, or non-EUR currency |
| 404 | `not_found` | No recorded charge exists for the lookup key |

Timeout-card and response-lost POSTs do not return an HTTP error; the client observes its own timeout. Their subsequent lookup behavior distinguishes no recorded charge from recorded approval.