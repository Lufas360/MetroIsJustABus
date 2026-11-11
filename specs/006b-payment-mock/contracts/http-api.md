# HTTP API v1

Base URL in local Compose: `http://127.0.0.1:8085`. Bodies are JSON. Charge types are defined in [payment-contract.md](payment-contract.md).

## Health and Startup

- `GET /healthz` is liveness: it returns `200` once the process is up.
- `GET /readyz` is readiness: it returns `503` until PostgreSQL is reachable and migrations have succeeded; it returns `200` once both conditions are met.
- If PostgreSQL is down at boot, payment-mock stays running and retries connection/migration work until it can become ready. It does not exit just because PostgreSQL is unavailable.
- `POST /api/v1/charges` returns `503` while the service is not ready.
- `GET /api/v1/charges/{idempotency_key}` returns `503 storage_unavailable` while the service is not ready.

## `POST /api/v1/charges`

Request:

```json
{
  "idempotency_key": "123e4567-e89b-12d3-a456-426614174000",
  "amount_cents": 150,
  "currency": "EUR",
  "card_number": "4242424242424242",
  "description": "single ride"
}
```

Successful HTTP response: `200 OK`.

```json
{
  "charge_id": "123e4567-e89b-12d3-a456-426614174001",
  "status": "approved",
  "decline_reason": null
}
```

Declined charges also return `200 OK`, with `status: "declined"` and `decline_reason: "card_declined"`. A repeated identical request returns the original body and charge id.

Errors:

| HTTP | Body `error` | Cause |
| --- | --- | --- |
| 409 | `idempotency_conflict` | Key already belongs to a different request body |
| 422 | `invalid_request` | Unsupported test card, non-positive `amount_cents`, or currency other than `EUR` |
| 503 | `storage_unavailable` | PostgreSQL connection acquisition exceeds 3 seconds, a database operation exceeds 5 seconds, or PostgreSQL returns an operation error |

For an existing key, the request-body comparison runs before payload validation: a changed body returns `409 idempotency_conflict` even if that new body would also be invalid.

## `GET /api/v1/charges/{idempotency_key}`

Returns `200 OK` with the recorded `ChargeResponse`. Returns `404 not_found` if no charge is recorded, including for a timeout reservation. A response-lost request is already recorded and is therefore retrievable. Returns `503 storage_unavailable` if connection acquisition exceeds 3 seconds, the database operation exceeds 5 seconds, or PostgreSQL returns an operation error; a database error is not equivalent to a missing charge.

## Request and Response Fields

| Field | Type | Rules |
| --- | --- | --- |
| `idempotency_key` | UUID string | Required; same value is used on every purchase retry |
| `amount_cents` | integer | Required and greater than zero |
| `currency` | string | Required; exactly `EUR` |
| `card_number` | string | Required; one of the values in [test-cards.md](test-cards.md) |
| `description` | string | Required |
| `charge_id` | UUID string | Stable for the recorded result |
| `status` | string | `approved` or `declined` |
| `decline_reason` | nullable string | `card_declined` for a declined result; null for approval |