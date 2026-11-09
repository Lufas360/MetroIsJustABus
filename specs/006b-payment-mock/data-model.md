# Data Model: Payment Mock

The model is owned by the payment-mock process and is volatile. No database schema or cross-service table access is introduced.

## ChargeRequest

| Field | Type | Constraints |
| --- | --- | --- |
| `idempotency_key` | UUID | Required; unique within the running process |
| `amount_cents` | signed integer | Must be greater than zero |
| `currency` | string | Must equal `EUR` for this feature |
| `card_number` | string | Must match a documented test card |
| `description` | string | Required request field; echoed only as part of idempotency-body comparison |

## ChargeRecord

| Field | Type | Constraints |
| --- | --- | --- |
| `charge_id` | UUID | Generated once; stable for an idempotency key |
| `idempotency_key` | UUID | References the original request |
| `status` | `approved` or `declined` | Immutable result |
| `decline_reason` | optional string | `card_declined` for the decline test card; absent for approval |

## Timeout Reservation

A timeout-card request reserves its key and original body in the running process but creates no `ChargeRecord`. Repeating the same request hangs again. Reusing the key with a different body returns a conflict. `GET` looks up charge records only, so a timeout reservation returns `404`.

## Relationships and Lifecycle

- One idempotency key maps to one original request body.
- A completed approved/declined request maps to one immutable charge record.
- A timeout reservation has no charge record.
- A response-lost test request maps to an approved record before the initial HTTP request hangs.
- All reservations and charge records disappear when payment-mock restarts.