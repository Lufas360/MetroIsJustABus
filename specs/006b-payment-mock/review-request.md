# Review Request: 006b Payment Mock

**Draft for Miguel and Simão.** The Spec and Plan gates remain open; the team-plan boxes and U4 are not ticked by this draft. Ivo's feature-owner decisions are recorded in `research.md`.

Please respond **approve**, **approve with changes**, or **object** after reviewing the durable-ledger contract and persistence design. Miguel's approval is required for the affected consumer contract; Simão is the independent cross-reviewer.

## What to Read

- Feature scope and acceptance scenarios: [spec.md](spec.md)
- API and error shapes: [contracts/http-api.md](contracts/http-api.md)
- Idempotency and recovery semantics: [contracts/payment-contract.md](contracts/payment-contract.md)
- Deterministic card inputs: [contracts/test-cards.md](contracts/test-cards.md)
- Design and persistence decision: [plan.md](plan.md), [research.md](research.md)

## Decisions for Review

- Timeout card `4000000000000119`: no charge is recorded; identical retries also hang; a changed body with the reserved key conflicts.
- Response-lost card `4000000000009995`: approval is recorded before the first request hangs; GET and same-key retry recover the same approval.
- Unknown cards and invalid amount/currency return `422 invalid_request`.
- Request reservations and charge records must survive payment-mock restarts in the dedicated PostgreSQL 17 `payment_mock` database, separate from core-api's `core` database. Use the existing PostgreSQL server, SQLx migrations, and Compose `pgdata` volume. The `payment_requests` table contains the original request and its optional result; PostgreSQL's unique idempotency key arbitrates races, and completed results commit atomically with their request. Pool acquisition is bounded to 3 seconds and each database transaction/query to 5 seconds; either timeout or a database error returns `503 storage_unavailable`. Both the timeout-card reservation and response-lost approval are committed and their connections released before their handlers hang.
- Core purchase saga, end-to-end retries, ticket issuance, and FR-21 job remain feature 006.

## Impact on Feature 006

**Miguel**: only the five documented test cards are accepted; `amount_cents` must be greater than zero and `currency` must be `EUR`. Unsupported cards or invalid amount/currency return `422 invalid_request`.

Feature 006 owns the purchase transaction: after payment approval, core-api must atomically commit the order's `PAID` state and create its `ISSUED` ticket in one core-api database transaction. The provider call is outside that transaction; FR-21 reconciliation handles approval that core-api has not committed yet.

## Validation Status

- `cargo test -p payment-mock --locked`: 5 tests passed.
- `cargo fmt --all`: completed.
- Implemented, test pending: concurrent same-key behavior and slow-card behavior.
- Not run: `cargo clippy`, `cargo test --workspace`, `tests/test_services.py`, Compose scenarios, GitHub Actions CI, load tests, the concurrency test, and the slow-card test.
- This PostgreSQL design clarification changed documentation only; no tests, builds, or Compose checks were run for it.
- An AI evidence row is included; independent code review and contract approval remain pending.

## Requested Review

- **Miguel**: approve or object to the request/response shape, PostgreSQL schema and transaction boundaries, idempotency and lookup semantics, durable restart recovery, and `503 storage_unavailable` behavior for FR-19/FR-21.
- **Simão**: independently review the PostgreSQL uniqueness and state constraints, failure scenarios, idempotency boundaries, durable state consistency, and restart recovery against NFR-03.