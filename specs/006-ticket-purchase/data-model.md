# Data Model: Ticket Purchase

Migration `services/core-api/migrations/0005_ticket_purchase.sql`. Applied migrations are never
edited. Draft schema for review; names and types are the contract of this plan.

## ticket_types

| Column | Type | Rules |
| --- | --- | --- |
| `id` | text PK | stable slug, `^[a-z0-9][a-z0-9-]{1,62}$` (like `devices.id`) |
| `name` | text NOT NULL | display name |
| `price_cents` | integer NOT NULL | `CHECK (price_cents > 0)` |
| `currency` | text NOT NULL | `CHECK (currency = 'EUR')` |
| `active` | boolean NOT NULL DEFAULT true | inactive types cannot be bought |

Seed in the migration: `single-ride`, "Single ride", 150, `EUR`, active. (3-day and monthly
rows arrive with feature 011.)

## orders

| Column | Type | Rules |
| --- | --- | --- |
| `id` | uuid PK | **is the idempotency key** (R1) |
| `account_id` | uuid NOT NULL | FK `accounts(id)` |
| `ticket_type_id` | text NOT NULL | FK `ticket_types(id)` |
| `amount_cents` | integer NOT NULL | copied from the type at creation, `> 0` |
| `currency` | text NOT NULL | `EUR` |
| `request_fingerprint` | bytea NOT NULL | HMAC-SHA-256 of `account_id`, `ticket_type_id` and the whole card number, keyed with `PURCHASE_FINGERPRINT_SECRET` (R2) |
| `state` | text NOT NULL | `CHECK (state IN ('pending','paid','issued','failed'))` |
| `failure_reason` | text NULL | `card_declined` or `payment_not_recorded`; set only when `failed` |
| `charge_id` | uuid NULL | provider charge id once known |
| `lease_until` | timestamptz NULL | single-flight lease (R4) |
| `created_at` | timestamptz NOT NULL DEFAULT now() | start of the 2 min stuck rule |
| `updated_at` | timestamptz NOT NULL DEFAULT now() | |

Constraints:

- `CHECK ((state = 'failed') = (failure_reason IS NOT NULL))`
- `CHECK (state NOT IN ('paid','issued') OR charge_id IS NOT NULL)`: a ticket never exists
  without a confirmed charge (TP-011)
- Index `orders_account_created_idx (account_id, created_at DESC)` for the passenger's lookups
- Partial index `orders_open_idx (created_at) WHERE state IN ('pending','paid')` for the
  reconciler

No card number, no full PAN, no CVV column. The card exists only in the request and the
provider call.

## tickets

| Column | Type | Rules |
| --- | --- | --- |
| `id` | uuid PK | new random UUID |
| `order_id` | uuid NOT NULL UNIQUE | FK `orders(id)`; one ticket per order (TP-007) |
| `account_id` | uuid NOT NULL | FK `accounts(id)`; owner (AUTH-009) |
| `ticket_type_id` | text NOT NULL | FK `ticket_types(id)` |
| `issued_at` | timestamptz NOT NULL DEFAULT now() | |

Index `tickets_account_issued_idx (account_id, issued_at DESC)`. Validity, first-use time and
rescan data are added by feature 007's migration, not here.

## State machine

```text
            charge approved             ticket committed
 pending ─────────────────────► paid ─────────────────────► issued   (terminal)
    │
    ├── charge declined ─────────────────────────────────► failed(card_declined)   (terminal)
    └── no charge recorded, order older than 120 s ──────► failed(payment_not_recorded)   (terminal)
```

Rules:

- Each arrow is one guarded `UPDATE orders SET state = $new ... WHERE id = $1 AND state = $old`.
  Zero rows updated means another actor already moved it; re-read and continue from the new
  state.
- `paid -> issued` happens only inside the issue transaction: insert ticket, update order,
  enqueue outbox row. If any statement fails, none of them persist.
- No transition leaves `issued` or `failed`. A passenger who wants another try uses a new key.
- `pending` and `paid` are the only states the reconciler visits.

## Relationships

`accounts 1 — n orders`, `ticket_types 1 — n orders`, `orders 1 — 0..1 tickets`,
`accounts 1 — n tickets`. A disabled account keeps its rows; the purchase route is `Pa` and
the resolver already rejects disabled accounts (002).
