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
- A timeout-card key is durably reserved to its body but has no charge result; repeated identical requests do not create a charge, and lookup returns `404`. Commit the reservation and release its transaction and database connection before leaving the POST unanswered. Pending timeout-card requests must not hold pool connections. The reservation and changed-body conflict behavior survive provider restarts.
- A response-lost card records an approved charge before the first request hangs. Release its transaction and database connection before leaving that POST unanswered; same-key retry and lookup return the stored approval, and pending response-lost requests must not hold pool connections.
- A slow-card charge is recorded before the first response is delayed for five seconds. A retry or lookup can return the stored result without another delay.
- Request reservations and charge records are durable across payment-mock restarts. After restart, lookup and identical same-key retries return the original recorded result; changed request bodies with a recorded key remain conflicts.
- Payment-mock owns a dedicated PostgreSQL 17 `payment_mock` database, separate from core-api's `core` database, on the existing PostgreSQL server. The ledger schema is managed by append-only SQLx migrations. Persistence atomically binds each key to its original request and, for completed requests, its charge result in one transaction. The connection pool has at most 10 connections and waits at most 3 seconds to acquire one; each database transaction/query operation is bounded to 5 seconds. An acquisition timeout, operation timeout, or database error returns `503 storage_unavailable`; the intentional slow-card delay is outside that deadline. The provider must not report an unpersisted success or treat a storage error as `404`.
- The service never contacts a payment network or moves real money.

## Access

This records the decision for the access-matrix row `payment-mock: charge endpoint` in `specs/002-auth-roles-devices/contracts/access-matrix.md`: it is not an end-user route and is out of scope for 002. `core-api` is the intended caller (decision for 006b/Ivo); the current Compose default network does not enforce caller-specific access.

- The charge endpoints MUST NOT be routed through nginx or the passenger web application.
- Version 1 has no authentication on payment-mock. Compose publishes container port `8080` as host port `8085`, bound to `127.0.0.1` by default, and uses the default shared service network. This is a local-development convenience, not a security boundary; do not expose it as a public or end-user endpoint.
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
| 503 | `storage_unavailable` | Connection acquisition exceeds 3 seconds, a database operation exceeds 5 seconds, or PostgreSQL returns an operation error; not equivalent to a missing charge |

Timeout-card and response-lost POSTs do not return an HTTP error; the client observes its own timeout. Their subsequent lookup behavior distinguishes no recorded charge from recorded approval.