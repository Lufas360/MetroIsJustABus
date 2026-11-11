# Implementation Plan: Payment Mock

**Branch**: `006b-payment-mock` | **Date**: 2026-11-11 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/006b-payment-mock/spec.md`

**Status**: Draft. Not approved. The Plan box and U4 remain unticked until the contract is approved by affected owners and merged.

## Summary

Provide a standalone virtual payment provider with a versioned HTTP contract and deterministic test-card behavior. The provider returns idempotent charge results, durably persists reservations and charges across restarts, supports lookup by key for core-api reconciliation, and exposes timeout, slow-response (implemented, test pending), and approved-but-lost-response cases. The purchase saga remains feature 006.

## Technical Context

**Language/Version**: Rust 1.93, edition 2024

**Primary Dependencies**: Existing Axum, Tokio, Serde, UUID, SQLx, `crates/contracts`, and `crates/platform`; no new persistence dependency is required

**Storage**: PostgreSQL 17, using a dedicated `payment_mock` database on the existing PostgreSQL server and the existing `sqlx` dependency. The database is separate from `core-api`'s `core` database and follows ADR 0002's one-database-per-owning-service decision. A SQLx migration creates the ledger schema. PostgreSQL's named `pgdata` volume provides persistence across container restarts and recreation.

**Configuration**: Compose supplies `DATABASE_URL=postgres://metro:${POSTGRES_PASSWORD}@postgres:5432/payment_mock`. Local `cargo run -p payment-mock` uses `postgres://metro:metro@127.0.0.1:5432/payment_mock` unless `DATABASE_URL` is set. The shared `postgres` service creates the database from `deploy/postgres/init.sql` on a fresh data volume; that bootstrap script does not run again for an existing volume. If `payment_mock` is absent, create it non-destructively with this idempotent command (it does not delete or replace the volume or an existing database): `docker compose exec -T postgres psql -U metro -d postgres -Atc "SELECT 'CREATE DATABASE payment_mock OWNER metro' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'payment_mock')" | docker compose exec -T postgres psql -U metro -d postgres`. Schema changes use append-only SQLx migrations under `services/payment-mock/migrations/`.

**Database Timeouts**: Use a pool capped at 10 connections and a maximum 3-second connection-acquisition wait. Bound each database transaction/query operation to 5 seconds; an acquisition timeout, database error, or operation timeout is `503 storage_unavailable`. The database-operation timeout covers SQL work only, not the intentional five-second slow-card delay. On an operation timeout, abort/roll back the transaction and do not return a charge success; same-key retry/lookup resolves any uncertain commit from PostgreSQL.

**Testing**: Existing: five unit tests in `services/payment-mock/src/main.rs`. Planned: process-level HTTP tests (T006), Compose scenarios (T010), concurrent same-key and changed-body tests against PostgreSQL (T013), slow-card behavior test (T014), migration-backed persistence and restart-recovery tests (T017), PostgreSQL-unavailable behavior tests (T018), one-connection pool-release tests for timeout-card and response-lost requests (T019), idempotent existing-volume database provisioning (T020), and startup retry/readiness recovery coverage (T021). The consumer-side contract test belongs to feature 006.

**Target Platform**: Linux containers through Compose (NFR-07); PostgreSQL 17 is already the repository's database image

**Project Type**: Independently deployable Rust HTTP service in the existing Cargo workspace

**Performance Goals**: No payment-mock latency target is defined. The slow test card responds after five seconds by design (implemented, test pending).

**Constraints**: No real money or external payment gateway. The HTTP path is versioned as `/api/v1`. The idempotency ledger must survive payment-mock restarts and must not report a successful charge before its ledger transaction commits. Database errors must fail closed: charge and lookup requests return `503 storage_unavailable`, never a success or a false `404`. The same key remains safe to retry after an uncertain database commit because the unique key and stored result are authoritative. At boot, payment-mock must stay running and retry PostgreSQL connection/migrations; `/healthz` is liveness, `/readyz` stays unavailable until PostgreSQL is reachable and migrations succeed, and charge requests return `503` while not ready. Compose must not gate payment-mock on PostgreSQL health. A payment-mock outage must not prevent core-api from serving schedule browsing or validation of already-issued tickets (NFR-10); core-api must not depend on payment-mock at startup.

**Scale/Scope**: Deterministic local and CI test requests for the ticket-purchase flow; no production payment volume claim.

## Constitution Check (constitution 1.2.0)

*GATE: before research; re-check after design.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Payment-mock remains a separate process and owns its dedicated PostgreSQL database; other services access its state through the provider contract | Pass |
| II. Traceability and honest status | Scope cites FR-19, FR-20, FR-21, NFR-02/03, and D-04; checks are reported only after running | Pass |
| III. Contract-first | `/api/v1` request, response, errors, idempotency, and test-card semantics are documented before consumer integration; producer tests are local, consumer contract test is assigned to 006 | Pass, consumer test pending |
| IV. Failure-aware correctness | Same-key duplicates, changed bodies, timeouts, lost responses, concurrency, and restart recovery are specified | Pending implementation and restart-recovery validation |
| V. Verified AI development | Evidence row is present; independent code review and contract approval are still pending | Pending review |

*Post-design re-check*: Principle IV requires the idempotency mapping and charge result to remain consistent through process restarts. PostgreSQL's unique idempotency key arbitrates concurrent requests; a completed request and result are committed in one transaction before any success response, slow delay, or simulated lost response. Timeout-card reservations and response-lost approvals are committed and their transactions/connections released before their handlers wait indefinitely, so pending simulated requests do not consume pool capacity. Database acquisition waits at most 3 seconds; a database transaction/query is bounded to 5 seconds. Acquisition/operation timeouts and database errors return `503 storage_unavailable`; lookup must not disguise an unavailable database as `404`. Tests cover concurrent duplicates, restart recovery, database unavailability, and pool availability while timeout-card and response-lost handlers remain pending.

## Project Structure

### Documentation (this feature)

```text
specs/006b-payment-mock/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── tasks.md
├── review-request.md
├── checklists/requirements.md
└── contracts/
    ├── http-api.md
    ├── payment-contract.md
    └── test-cards.md
```

### Source Code (repository root)

```text
crates/contracts/src/payment.rs       # shared charge DTOs and test-card identifiers
services/payment-mock/src/main.rs     # HTTP handlers and provider behavior
services/payment-mock/migrations/0001_payment_requests.sql # payment-mock-owned ledger schema
services/payment-mock/Cargo.toml     # existing SQLx dependency
compose.yaml                         # payment-mock DATABASE_URL; no PostgreSQL health gate
deploy/postgres/init.sql             # create payment_mock on fresh PostgreSQL volumes
tests/test_services.py               # process-level HTTP contract tests to add
```

`core-api` purchase orchestration, payment retries, ticket issuance, and reconciliation scheduling remain feature 006. ADR 0002 already records payment-mock as a separate virtual provider and specifies one PostgreSQL database per owning service; this feature adds no new service boundary or messaging pattern. The `payment_mock` database is logically separate from `core`, but uses the repository's existing PostgreSQL server, role, and Compose volume.

Access: `core-api` is the intended caller; no end-user, nginx, or web-app route is added. V1 has no authentication. Compose currently places services on its default shared network and publishes the payment port on loopback, so this is not a network-level caller restriction or a public deployment configuration. Do not expose the port outside local development; service authentication or network isolation is a follow-up, not part of 006b.

**Structure Decision**: retain the existing service and shared contracts crate. The contract is documented under this feature and represented by the existing `/api/v1` DTOs.

## Delivery Order

1. Review the spec and agree the v1 API, failure semantics (U4), and PostgreSQL-backed durable ledger contract.
2. Obtain Miguel's affected-owner approval and Simão's independent cross-review of the documented contract, database schema, transaction boundaries, and storage-outage behavior; the existing shared DTOs implement the request and response shape.
3. Implement the SQLx migration, database-backed ledger, Compose configuration, and restart-recovery tests. Apply migrations before reporting payment-mock ready; do not make core-api startup depend on payment-mock availability.
4. Complete provider unit and process-level contract tests, then run quickstart scenarios.
5. Feature 006 adds the consumer-side test and purchase-saga reconciliation behavior against this contract.
6. Complete pending checks and record human review in the existing AI evidence row before claiming Built; no tracker box is ticked by this draft.

## Reviews Needed (Plan Gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Miguel | Request/response shape, key semantics, lookup behavior, PostgreSQL schema and transactions, restart recovery, and `503` behavior when storage is unavailable | Core purchase and reconciliation consumer; affected-owner approval and U4 gate |
| Simão | Failure scenarios, PostgreSQL uniqueness and atomicity, idempotency boundaries, durable state consistency, and restart recovery | Independent cross-review under the team's reviewer rotation |

Ivo's feature-owner decisions, including PostgreSQL as the persistence technology, are recorded in `research.md`; this review does not ask Ivo to approve their own decisions. The current implementation still uses process-local state and does not yet satisfy the durable-ledger requirement. The Plan and U4 remain drafts until affected-owner approval; selecting the technology does not count as that approval.