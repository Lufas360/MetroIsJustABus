# Implementation Plan: Payment Mock

**Branch**: `006b-payment-mock` | **Date**: 2026-11-09 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/006b-payment-mock/spec.md`

**Status**: Draft. Not approved. The Plan box and U4 remain unticked until the contract is approved by affected owners and merged.

## Summary

Provide a standalone virtual payment provider with a versioned HTTP contract and deterministic test-card behavior. The provider returns idempotent charge results, supports lookup by key for core-api reconciliation, and exposes timeout, slow-response (implemented, test pending), and approved-but-lost-response cases. The owner requested a narrow correction to the existing mock and regression tests in this planning slice; the purchase saga remains feature 006.

## Technical Context

**Language/Version**: Rust 1.93, edition 2024

**Primary Dependencies**: Existing Axum, Tokio, Serde, UUID, `crates/contracts`, and `crates/platform`; no new dependency

**Storage**: In-memory request reservations and charge records; state is lost on restart

**Testing**: Existing: five unit tests in `services/payment-mock/src/main.rs`. Planned: concurrent same-key test (T013), slow-card test (T014), process-level HTTP tests (T006), and Compose scenarios (T010). The consumer-side contract test belongs to feature 006.

**Target Platform**: Linux containers through Compose (NFR-07)

**Project Type**: Independently deployable Rust HTTP service in the existing Cargo workspace

**Performance Goals**: No payment-mock latency target is defined. The slow test card responds after five seconds by design (implemented, test pending).

**Constraints**: No real money, external gateway, database, or NATS dependency. The HTTP path is versioned as `/api/v1`. The in-memory ledger does not provide restart durability.

**Scale/Scope**: Deterministic local and CI test requests for the ticket-purchase flow; no production payment volume claim.

## Constitution Check (constitution 1.2.0)

*GATE: before research; re-check after design.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Payment-mock is a separate process and starts without core-api, PostgreSQL, or NATS | Pass |
| II. Traceability and honest status | Scope cites FR-19, FR-20, FR-21, NFR-02/03, and D-04; checks are reported only after running | Pass |
| III. Contract-first | `/api/v1` request, response, errors, idempotency, and test-card semantics are documented before consumer integration; producer tests are local, consumer contract test is assigned to 006 | Pass, consumer test pending |
| IV. Failure-aware correctness | Same-key duplicates, changed bodies, timeouts, lost responses, and concurrency (implemented, test pending) are specified; a restart loses charge state and limits FR-21 recovery | Conditional: the affected owner must accept this boundary, or the ledger must become durable before implementation is accepted |
| V. Verified AI development | Evidence row is present; independent code review and contract approval are still pending | Pending review |

*Post-design re-check*: Principle IV remains conditional. Concurrent same-key behavior is implemented, test pending. The volatile ledger is an explicit 006b scope limit and must not be described as durable FR-21 recovery across a payment-mock restart.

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
crates/contracts/src/payment.rs       # shared request/response types and card identifiers
services/payment-mock/src/main.rs     # HTTP handlers, volatile ledger, and provider behavior
services/payment-mock/Cargo.toml     # unchanged; no new dependencies
tests/test_services.py               # process-level HTTP contract tests to add
```

`core-api` purchase orchestration, payment retries, ticket issuance, and reconciliation scheduling remain feature 006. ADR 0002 already records payment-mock as a separate virtual provider; this feature adds no new service boundary or messaging pattern. The volatile-ledger trade-off is recorded in `research.md`. If the team accepts loss of charge state across provider restarts as a lasting exception to Principle IV or FR-21 recovery expectations, record that exception in an ADR before implementation is accepted.

Access: `core-api` only over the internal Compose network; no end-user, nginx, or web-app route. V1 has no authentication. Compose's loopback host mapping is local-development convenience only; `X-Service-Token`/`Svc` is a possible follow-up, not part of 006b.

**Structure Decision**: retain the existing service and shared contracts crate. The contract is documented under this feature and represented by the existing `/api/v1` DTOs.

## Delivery Order

1. Review the spec and agree the v1 API and failure semantics (U4).
2. Obtain Miguel's affected-owner approval and Simão's independent cross-review of the documented contract; the existing shared DTOs implement the request and response shape.
3. Complete provider unit and process-level contract tests, then run quickstart scenarios.
4. Feature 006 adds the consumer-side test and purchase-saga reconciliation behavior against this contract.
5. Complete pending checks and record human review in the existing AI evidence row before claiming Built; no tracker box is ticked by this draft.

## Reviews Needed (Plan Gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Miguel | Request/response shape, key semantics, lookup behavior, and whether the restart limitation is acceptable for FR-19/FR-21 | Core purchase and reconciliation consumer; affected-owner approval and U4 gate |
| Simão | Failure scenarios, idempotency boundaries, and the stated restart limitation | Independent cross-review under the team's reviewer rotation |

Ivo's feature-owner decisions are recorded in `research.md`; this review does not ask Ivo to approve their own decisions. The ledger remains volatile for 006b, matching the current mock's in-memory scope. A payment-mock restart loses prior charge lookup state; durable reconciliation across that restart is not claimed.