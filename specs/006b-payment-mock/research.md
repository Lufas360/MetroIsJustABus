# Research: Payment Mock

Date: 2026-11-09. Decisions below define the 006b contract; FR-19 purchase orchestration and FR-21 reconciliation execution remain with feature 006.

## R1. Unknown card numbers

- **Decision**: Reject cards outside the documented test-card set with `422 invalid_request`; do not approve arbitrary values.
- **Rationale**: A closed set makes outcomes deterministic and catches typos in the core integration instead of silently approving them.
- **Alternative**: Approve every non-decline card. Rejected because accidental or malformed test data would produce a false approval.
- **Owner decision**: Ivo, 2026-11-09.

## R2. Timeout card and idempotency

- **Decision**: `4000000000000119` never returns a response and never creates a charge. An identical retry with the same key behaves the same. The mock durably reserves the key/body so a different body with that key conflicts, including after a restart; charge lookup remains `404`.
- **Rationale**: The timeout path models a provider that never completed the charge. It must not be confused with an approved charge whose response was lost.
- **Alternative**: Fail once and approve on retry. Rejected; it makes a card outcome depend on attempt count and is unnecessary for testing recovery.
- **Owner decision**: Ivo, 2026-11-09.

## R3. Approved charge with lost response

- **Decision**: Add `4000000000009995`. The first request records an approval, then remains unanswered. A same-key retry returns the saved result; `GET` by key returns the saved result immediately.
- **Rationale**: Separates “no charge happened” from “charge happened but the caller did not receive the response,” giving feature 006 a deterministic FR-21 reconciliation case.
- **Alternative**: Reuse the timeout card for both outcomes. Rejected because core cannot distinguish no charge from an unknown outcome using one deterministic input.
- **Owner decision**: Ivo, 2026-11-09.

## R4. Slow response

- **Decision**: Record the approved result, wait five seconds before responding on the first request, and replay the recorded result immediately for duplicate requests.
- **Rationale**: A caller can time out at its own deadline and still recover the decision by key.
- **Alternative**: Delay recording until after the sleep. Rejected because a timed-out caller could observe a temporary 404 and duplicate processing.

## R5. Ledger durability

- **Decision**: Persist request reservations and charge records durably so idempotency lookup and replay continue across payment-mock restarts.
- **Rationale**: Feature 006 relies on provider lookup by the same idempotency key to recover an approved charge whose response was lost. Volatile provider state would make that recovery unavailable after a provider restart.
- **Alternative**: Keep the ledger in memory. Rejected because a restart would erase the provider's idempotency mapping and charge result.
- **Decision**: Store durable request reservations and charge records in a dedicated database owned by payment-mock, separate from core-api's database, and commit each completed request reservation and charge result atomically in one payment-mock database transaction.
- **Owner decision**: Ivo, 2026-11-10.

## R6. Persistence technology and failure behavior

- **Decision**: Use PostgreSQL 17 in a dedicated `payment_mock` database on the existing PostgreSQL server. Use the existing SQLx dependency and SQLx migrations; Compose creates the database on a fresh PostgreSQL data volume and supplies `DATABASE_URL`. The data-model document defines one `payment_requests` table containing each request reservation and its optional result.
- **Atomicity**: A unique primary key on `idempotency_key` arbitrates concurrent requests. Persist a completed request and its charge result in one transaction, commit before responding or simulating a delay/lost response, and commit timeout reservations before hanging.
- **Storage failure**: POST and GET return `503 storage_unavailable` when storage cannot be read or written. Do not convert a database error to `404`, and do not return a successful charge unless its result transaction committed. After an ambiguous commit result, same-key retry and lookup use the database row as the authority.
- **Bounds and pool use**: Use at most 10 pooled connections; wait at most 3 seconds to acquire one, and bound each database transaction/query operation to 5 seconds. Either deadline expiring is `503 storage_unavailable`. Commit the timeout reservation or response-lost approval and release its transaction/connection before the handler waits indefinitely; a test with a one-connection pool verifies that other requests continue to complete while either simulated request is pending. The deliberate five-second slow-card delay occurs after database work and is not a database timeout.
- **Rationale**: PostgreSQL follows accepted ADR 0002, which selects one PostgreSQL database per owning service; the repository already runs PostgreSQL 17 and has SQLx connection, migration, and readiness helpers. It avoids introducing a second storage engine and lets the database enforce cross-process uniqueness and transaction atomicity.
- **Alternative**: SQLite would be technically viable for the mock's small data volume, but would introduce a second persistence technology and additional writable-volume/configuration handling in the hardened read-only container. It is not selected for 006b.
- **Owner decision**: Ivo, 2026-11-11. Affected-owner approval and independent cross-review of the full Plan remain pending.