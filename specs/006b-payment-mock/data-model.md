# Data Model: Payment Mock

The model is owned by payment-mock and is persisted in its dedicated PostgreSQL 17 database, `payment_mock`, separate from core-api's `core` database. Both databases use the existing PostgreSQL server; payment-mock does not share core-api tables or migrations. Other services must use the payment-mock contract rather than access its persistence directly.

Migration: `services/payment-mock/migrations/0001_payment_requests.sql`. Use append-only SQLx migrations; do not edit an applied migration. Apply migrations before the service reports ready. Compose creates the database in `deploy/postgres/init.sql` when initializing a fresh `pgdata` volume. An existing PostgreSQL volume is not reinitialized by that script; if `payment_mock` is missing, create it with the idempotent, non-destructive command `docker compose exec -T postgres psql -U metro -d postgres -Atc "SELECT 'CREATE DATABASE payment_mock OWNER metro' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'payment_mock')" | docker compose exec -T postgres psql -U metro -d postgres`; this retains the volume and does not replace an existing database. `DATABASE_URL` selects this database, and `/readyz` must report it unavailable until the database is reachable and migrations have completed.

Use a pool of at most 10 connections, with connection acquisition bounded to 3 seconds. Bound each database transaction/query operation to 5 seconds. An acquisition wait that expires, a query/transaction deadline, or another database error is a storage-unavailable condition and maps to `503 storage_unavailable`. The intentional five-second slow-card delay is outside the database-operation deadline.

## payment_requests (PM-001..008)

One row represents the durable idempotency reservation and, when completed, its immutable charge result. Keeping the key, request body, and result in one row avoids a cross-table partial write.

| Column | Type | Rules |
| --- | --- | --- |
| `idempotency_key` | `uuid` PK | Caller-provided; the uniqueness arbiter for every request and retry |
| `amount_cents` | `bigint` NOT NULL | Greater than zero |
| `currency` | `text` NOT NULL | Exactly `EUR` |
| `card_number` | `text` NOT NULL | One of the five documented test-card numbers; test fixtures only |
| `description` | `text` NOT NULL | Original request value; compared on key reuse |
| `state` | `text` NOT NULL | `timeout_reserved` or `completed` |
| `charge_id` | `uuid` NULL UNIQUE | Generated once for a completed result; NULL for a timeout reservation |
| `result_status` | `text` NULL | `approved` or `declined` for a completed result; NULL for a timeout reservation |
| `decline_reason` | `text` NULL | `card_declined` for a declined result; otherwise NULL |
| `created_at` | `timestamptz` NOT NULL | Defaults to `now()`; UTC |

Database constraints enforce positive amounts, EUR, the five documented card numbers, allowed states and result statuses, and valid combinations of state/result fields. A `timeout_reserved` row is permitted only for the timeout card and has no charge id or result. A `completed` row is required for every other supported card and has a charge id and status; the decline card must have `declined` with `card_declined`, and all other completed cards must have `approved` with no decline reason. The primary key guarantees at most one row per idempotency key; the unique charge id guarantees at most one row per charge id.

## Atomicity and Idempotency

- If the key already exists, compare every request field before payload validation; return `409 idempotency_conflict` for a changed body, including a body that would otherwise be invalid. For a missing key, validate before reserving it; invalid requests create no row.
- For a valid request with a missing key, insert its complete request body and either the `timeout_reserved` state or the completed result in a database transaction. A successful/declined result and its key reservation are committed together.
- Use the unique `idempotency_key` constraint to arbitrate races. If a concurrent insert wins, read the committed row and compare all request fields; return `409 idempotency_conflict` if any differ, otherwise replay its stored result or repeat the timeout behavior.
- Commit before returning a successful response, waiting five seconds for the slow card, or hanging for the response-lost card. A transaction error or timeout must not produce a success response.
- A timeout reservation is committed, and the response-lost approval is committed; in both cases the transaction and checked-out connection are released before the handler hangs. Pending HTTP requests hold no database connection. The timeout row remains in `payment_requests` with no charge result, so GET returns `404` while identical POST retries hang.
- On storage errors or bounded database-operation timeouts, POST and GET return `503 storage_unavailable`; storage failure must never be treated as an absent key or successful charge. A retry or lookup with the same key recovers safely if the commit outcome was uncertain.
- No cleanup/expiry is defined for this test ledger; deleting rows would invalidate idempotency guarantees.

## Contract Entities

- **Charge request**: caller-supplied key and all request fields stored for exact idempotency-body comparison.
- **Charge record**: the `charge_id`, `result_status`, and `decline_reason` fields of a `completed` row; immutable once committed.
- **Timeout reservation**: a `timeout_reserved` row with no charge result.

## Lifecycle and Recovery

- One idempotency key maps to one request body and at most one completed result.
- The response-lost card maps to a completed approval before its first POST hangs.
- The slow card maps to a completed approval before its first POST waits five seconds.
- With a one-connection test pool, timeout-card and response-lost POSTs remain pending while unrelated GET or valid charge requests can acquire the released connection and complete.
- A PostgreSQL commit survives payment-mock process/container restarts while the `pgdata` volume is retained. Restart tests must retain the volume and must not use `docker compose down -v`.
- This is a local/CI mock ledger, not a financial accounting ledger. No real payment credentials or payment-network data are stored.