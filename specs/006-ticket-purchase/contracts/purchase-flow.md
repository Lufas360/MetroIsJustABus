# Purchase Flow Contract v1

**Status**: Draft for review. Internal to `core-api` except where it uses the payment contract
and the event contract.
**Requirements**: FR-19, FR-21, NFR-03, NFR-09, NFR-10
**Uses**: [payment contract](../../006b-payment-mock/contracts/payment-contract.md),
`contracts::core_events::TicketIssued` (`core.v1.ticket.issued` v1, unchanged)

## Steps of `POST /api/v1/orders`

1. **Validate** header, body, ticket type (active) and caller (`Pa`). Failures create nothing.
2. **Create or load**: `INSERT INTO orders (...) ON CONFLICT (id) DO NOTHING`. Amount and
   currency are read from `ticket_types` in the same statement. Then read the row:
   - another `account_id`, or a different `request_fingerprint` -> `409 idempotency_conflict`
   - `issued` or `failed` -> return it (`200` / `402`); no provider call
   - `pending` or `paid` -> continue
3. **Claim** the lease (`lease_until`, default 15 s). Not obtained -> `202` with the current
   state; another actor is working on it.
4. **If `pending`: charge.** `POST {PAYMENT_MOCK_URL}/api/v1/charges` with
   `idempotency_key = order id`, `amount_cents` and `currency` from the order,
   `card_number` from the request, `description = "ticket <ticket_type_id>"`. Timeout 4 s.
   - `200 approved` -> guarded update `pending -> paid` with `charge_id`; continue
   - `200 declined` -> guarded update `pending -> failed(card_declined)`; return `402`
   - `409` from the provider -> order unchanged; return `409 idempotency_conflict`
   - `422` from the provider -> treated as a programming error: order unchanged, `503`-class
     internal error logged without card data
   - timeout, connection error or `5xx` -> order unchanged; return `202`
5. **If `paid`: issue** in one transaction: insert `tickets (order_id UNIQUE)`, guarded update
   `paid -> issued`, `outbox::enqueue(TicketIssued)`. Commit. Return `201` (first request) or
   `200`. A unique violation on `order_id` means another actor issued first: roll back, re-read,
   return their result.
6. **Release** the lease (or let it expire).

A replay with the same key re-enters at step 2 and runs only the steps the order still needs.
Replaying a `pending` order calls the provider again with the same key; the provider is
idempotent, so this cannot create a second charge, and the card number comes from the
replayed request, not from storage.

## Reconciliation (FR-21)

Loop in `core-api`, default every 15 s, batch of 50. Candidate rows:
`state IN ('pending','paid') AND (lease_until IS NULL OR lease_until < now())`, picked with
`FOR UPDATE SKIP LOCKED`, lease claimed per order. It **never** calls `POST /charges`.

| Order state | Action |
| --- | --- |
| `paid` | run step 5 (issue) |
| `pending` | `GET /api/v1/charges/{order id}` |
| `pending`, lookup `200 approved` | set `paid` with `charge_id`, then step 5 |
| `pending`, lookup `200 declined` | `failed(card_declined)` |
| `pending`, lookup `404`, age <= 120 s | leave unchanged |
| `pending`, lookup `404`, age > 120 s | `failed(payment_not_recorded)` |
| `pending`, lookup error or timeout | leave unchanged, retry next run |

Properties the tests assert:

- running it N times, or from two instances at once, issues at most one ticket per order
- it never creates a charge and never issues without a recorded `charge_id`
- an unreachable provider changes nothing

The provider ledger is durable (006b, PostgreSQL). If the provider restarts after recording an
approval, the lookup still finds the charge and the order is issued once. While the provider is
not ready, its `503` (or a refused connection or a timeout) is an unknown outcome: the row is
left unchanged and retried, never failed. Only `404` means no charge recorded.

## Event

`TicketIssued { ticket_id, account_id, ticket_type }` on `core.v1.ticket.issued`, version 1,
written to the outbox inside the issue transaction. Envelope `event_id` =
UUIDv5(fixed namespace, `ticket_id`), so republishing the same ticket reuses the id and is
deduplicated by JetStream and by consumer inboxes (008). A rolled-back issue leaves no outbox
row. No event is emitted for failed orders in v1. `TicketIssued` itself is unchanged, so
consumers keep working; adding `order_id` later must be an optional field.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `PAYMENT_MOCK_URL` | `http://127.0.0.1:8085` (Compose: `http://payment-mock:8080`) | provider base URL |
| `PAYMENT_TIMEOUT_MS` | `4000` | bound for one provider call |
| `ORDER_LEASE_SECS` | `15` | single-flight lease; must exceed the provider timeout |
| `PENDING_STUCK_SECS` | `120` | age after which "no charge recorded" fails an order |
| `RECONCILE_INTERVAL_SECS` | `15` | reconciler period |
| `PURCHASE_FINGERPRINT_SECRET` | development default (Compose) | HMAC key of the request fingerprint (R2); at least 32 bytes; the development default is refused when `APP_ENV=production` |

`core-api` refuses to start if `ORDER_LEASE_SECS * 1000 <= PAYMENT_TIMEOUT_MS`. It starts and
serves other routes when the provider is down; purchases then answer `202`.
