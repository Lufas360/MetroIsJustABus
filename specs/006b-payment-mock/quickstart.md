# Quickstart: Validating 006b

These scenarios validate the provider contract. Record only results actually observed. The initial local unit run covers the mock handler; Compose and process-level scenarios remain to be run for review.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`.
- A local PostgreSQL 17 instance with the `payment_mock` database. For the repository's Compose instance, run `docker compose up -d --wait postgres`; a fresh `pgdata` volume creates the database from `deploy/postgres/init.sql`. If an existing volume predates this database, create it without deleting the volume; this command is safe to rerun and leaves an existing database untouched:

  ```sh
  docker compose exec -T postgres psql -U metro -d postgres -Atc "SELECT 'CREATE DATABASE payment_mock OWNER metro' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'payment_mock')" | docker compose exec -T postgres psql -U metro -d postgres
  ```

  Set `DATABASE_URL` if the local credentials or port differ from `postgres://metro:metro@127.0.0.1:5432/payment_mock`.
- From the repository root, run `cargo run -p payment-mock`; the default local address is `127.0.0.1:8085`.
- `curl` for HTTP scenarios. Use a fresh UUID per independent request.

## Scenarios

1. **Approved charge**: POST the example body from [http-api.md](contracts/http-api.md). Expect `200`, `status: approved`, and a charge UUID.
2. **Declined charge**: repeat with card `4000000000000002` and a new UUID. Expect `200`, `status: declined`, and `decline_reason: card_declined`.
3. **Idempotency**: repeat the approved request exactly. Expect the same charge UUID and body. Change `amount_cents` while keeping the key; expect `409 idempotency_conflict`.
4. **Unsupported input**: submit an undocumented card number, a non-positive amount, or non-EUR currency. Expect `422 invalid_request`; lookup for that key returns `404`.
5. **Timeout with no charge**: POST using `4000000000000119` with a client timeout (for example `curl --max-time 2`). The client times out. Repeat the identical request with the same key; it times out again. GET by key returns `404`.
6. **Slow response (implemented, test pending)**: POST using `4000000000003063`. The first response arrives after about five seconds. Before it completes, GET or an identical same-key retry returns the recorded approval.
7. **Approval with lost response**: POST using `4000000000009995` with a bounded client timeout. The client times out; GET by key returns `200 approved`. Retry the identical POST; expect the same charge UUID immediately.
8. **Service tests**: run `cargo test -p payment-mock --locked`. For the full repository gate, also run the README's format, Clippy, workspace test, process, and container checks.
9. **Concurrent same-key requests (implemented, test pending)**: submit identical charge requests concurrently with one idempotency key. Expect every response to contain the same charge id and only one charge record.
10. **Restart recovery (pending implementation)**: create a completed charge and a timeout reservation, restart payment-mock while retaining the PostgreSQL `pgdata` volume, then verify the completed result is returned by lookup and identical retry, a changed body conflicts, and the timeout reservation still returns `404` to lookup and hangs on identical retry. Do not use `docker compose down -v`.
11. **Storage unavailable (pending implementation)**: stop PostgreSQL while payment-mock is running. POST and GET return `503 storage_unavailable`; GET must not return `404` for a database connection failure. Restart PostgreSQL, then verify a same-key retry or lookup recovers the committed result.
12. **Simulated-hang pool release (pending implementation)**: with a test pool configured for one connection, submit timeout-card and response-lost POSTs and let them remain pending. Verify each request commits its reservation/result and a separate GET or valid charge completes using the released connection before cancelling the pending client requests.
13. **PostgreSQL unavailable at startup (pending implementation)**: start payment-mock while PostgreSQL is stopped. The process stays up, `GET /healthz` returns `200`, `GET /readyz` returns `503`, and `POST /api/v1/charges` returns `503`. Start PostgreSQL; payment-mock retries, applies migrations, and becomes ready without a process restart (`/readyz` returns `200`), after which a valid charge succeeds. Compose must allow payment-mock to start without waiting for PostgreSQL health.