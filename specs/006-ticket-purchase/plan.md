# Implementation Plan: Ticket Purchase

**Branch**: `006-ticket-purchase` | **Date**: 2026-11-09 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/006-ticket-purchase/spec.md`

**Status**: Draft. Not approved. The Plan box in `docs/team-plan.md` is ticked only after the
owners listed under "Approvals needed" approve. Nothing here is a stakeholder decision.

## Summary

A passenger buys a single ride through `POST /api/v1/orders`. The client-chosen UUID in the
`Idempotency-Key` header **is** the order id, is sent unchanged to payment-mock as the charge
`idempotency_key`, and is stored on the ticket's order, so one key identifies the purchase end
to end (FR-19). The order is a small state machine, `pending -> paid -> issued` or `failed`,
persisted in PostgreSQL. The charge is the only call that crosses a process boundary; every
step before and after it is a local transaction. Issuing a ticket writes the ticket, the
order state and a `core.v1.ticket.issued` outbox row in one transaction (NFR-09). A
background reconciler in `core-api` finishes orders left `paid` without a ticket and resolves
orders left `pending` by asking the provider (`GET /charges/{key}`) once no request is working
on them, failing "no charge recorded" only after 2 minutes, never by charging again (FR-21). Decisions and rejected alternatives are in
[research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: existing `axum`, `sqlx`, `tokio`, `serde`, `uuid`, `chrono`,
`tracing`, `sha2`, `contracts`, `platform`. New for `core-api`: `reqwest` (already a workspace
dependency, used by `platform` and `bus-simulator`) for the payment client; no other new crate.

**Storage**: PostgreSQL `core` database, migration `0004_ticket_purchase.sql`
([data-model.md](data-model.md)); no new store. The outbox table already exists.

**Testing**: database-backed `#[sqlx::test]` tests for state machine, idempotency, races,
reconciliation and access rules, using a fake payment provider served from the test process
(an Axum router bound to a local port) that can be told to answer, decline, hang, record then
hang, or fail; contract tests on both sides of the new DTOs and of the payment client against
`contracts::payment`; one Compose scenario with the real `payment-mock`
([quickstart.md](quickstart.md)).

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend (existing workspace); this feature changes `core-api`,
`contracts`, `compose.yaml` and the web type mirror only by contract (009b does the web side)

**Performance Goals**: 95% of purchases within 3 s in the normal case (Q4, illustrative). One
indexed insert, one provider call, two small transactions. Not measured; verified by feature
015 or recorded as `not measured`.

**Constraints**: purchase must work with notifications and NATS down (NFR-10, the outbox
decouples publishing); no card number stored or logged; the provider call is bounded by a
timeout shorter than the order lease; at most one charge and one ticket per key (FR-19);
`core-api` starts without the provider.

**Scale/Scope**: 100 passengers (NFR-12), one or more `core-api` instances; correctness does
not depend on a single instance (row leases and `SKIP LOCKED`).

## Constitution Check (constitution 1.2.0)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | Only `core-api` changes at runtime. The provider is reached over its documented HTTP contract; `core-api` starts and serves non-purchase routes when it is down. No shared schema with other services | Pass |
| II. Traceability, honest status | Every TP requirement cites FR-03, 18, 19, 21, 43 or NFR-03, 09, 10; the 2 minute and timeout values are labelled defaults; nothing is claimed deployed | Pass |
| III. Contract-first | Order DTOs and error values are written in [contracts/](contracts/) before code and published in `crates/contracts/src/api.rs`; payment client uses the 006b types; event contract `TicketIssued` is reused unchanged; the new route goes through the access table; unimplemented routes (`/tickets/{id}/qr`, renewal) keep `501` | Pass, pending approvals |
| IV. Failure-aware correctness | Concurrency (same key, lease), duplicates (replay, event dedupe), timeouts (provider, lease expiry), retries, partial outages (provider, NATS) and crash-between-steps are specified with tests ([research.md](research.md) R5, R6) | Pass |
| V. Verified AI development | `ai-log.csv` row per PR with real checks; no card data in logs by design (TP-015) | Pass |
| Delivery: secrets | No new secret. The payment URL is configuration, not a credential | Pass |

*Re-check after design (2026-11-09)*: no new violation. One open tension: the 002 access matrix
gains one row (`GET /api/v1/orders/{id}`), which that matrix says needs contract-owner review.

## Project Structure

### Documentation (this feature)

```text
specs/006-ticket-purchase/
├── spec.md
├── plan.md                    # this file
├── research.md                # decisions R1..R9
├── data-model.md              # ticket_types, orders, tickets, state machine
├── quickstart.md              # validation scenarios
├── checklists/requirements.md
└── contracts/
    ├── http-api.md            # routes, bodies, status codes, errors
    └── purchase-flow.md       # saga steps, state machine, reconciliation, events
```

`tasks.md` is produced by `/speckit-tasks`.

### Source code (repository root)

```text
crates/contracts/src/api.rs                   # CHANGE: OrderState, FailureReason, OrderRequest,
                                              #   OrderResponse, TicketResponse, TicketTypeResponse
services/core-api/migrations/0004_ticket_purchase.sql   # NEW
services/core-api/src/purchase/mod.rs         # NEW: handlers: create order, get order,
                                              #   list tickets, list ticket types
services/core-api/src/purchase/saga.rs        # NEW: claim, charge, mark paid, issue (the steps)
services/core-api/src/purchase/payment.rs     # NEW: PaymentClient trait + reqwest implementation
services/core-api/src/purchase/reconcile.rs   # NEW: reconcile_once and the background loop
services/core-api/src/access.rs               # CHANGE: replace 4 stubs, add GET /orders/{id} (Pa)
services/core-api/src/bootstrap.rs            # CHANGE: PaymentConfig from env (url, timeouts)
services/core-api/src/lib.rs                  # CHANGE: AppState gains payment client + config
services/core-api/src/main.rs                 # CHANGE: spawn the reconciler
services/core-api/src/outbox.rs               # CHANGE: drop the dead_code allow on enqueue
services/core-api/Cargo.toml                  # CHANGE: add reqwest
compose.yaml                                  # CHANGE: PAYMENT_MOCK_URL and depends_on
specs/002-auth-roles-devices/contracts/access-matrix.md   # CHANGE: one row (review needed)
docs/team-plan.md                             # CHANGE (in the delivering PR): tick boxes
docs/evidence/ai-log.csv                      # ROW per PR
tests/test_services.py or scripts/purchase_e2e.py  # NEW: Compose scenario with real mock
```

**Not changed by 006** (done by owners of those features, against these contracts): web
purchase page and the `web/src/api/types.ts` mirror (009b, André); QR token and validity
(007, Miguel); notifications consuming `core.v1.ticket.issued` (008, Ivo); admin ticket types
and prices (010, Luís); audit entries (013).

**Structure Decision**: a `purchase` module group inside the existing `core-api`; shared DTOs
in the existing `contracts` crate. No new crate or service. The payment client sits behind a
trait so tests inject a fake without a network, and so the real mock is exercised only by the
Compose scenario.

## Delivery order

1. **Contract first** (reviewable alone, unblocks 009b): `contracts/` documents, DTOs in
   `crates/contracts/src/api.rs` with serde round-trip tests, and the access-matrix row.
2. Migration `0004`, ticket types listing (`GET /ticket-types`), ticket listing.
3. Payment client and the saga steps with the state machine, `POST /orders`, `GET /orders/{id}`.
4. Reconciler and its tests; Compose wiring; Compose scenario; evidence row; tick U-boxes
   and the Built box only with green CI.

Items 1 and 2 may merge before 3, as stacked branches.

## Approvals needed (Plan gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Ivo | `contracts/purchase-flow.md` payment usage; `GET /charges/{key}` use by reconciliation | provider owner; confirms lookup-only reconciliation and that core never re-charges without a client retry |
| André | `contracts/http-api.md` (headers, status codes, `OrderResponse`) | builds the 009b purchase page and web types against it |
| Simão | reuse of `core.v1.ticket.issued` unchanged; event id rule | co-owns events and `core-api` |
| Luís | access-matrix row; `PAYMENT_MOCK_URL` Compose wiring | CI and Compose owner; gateway and admin consumers of the matrix |
| Miguel | whole plan | owner |

Record who approved and when in the PR description (never inferred).

## Complexity Tracking

No constitution violation to justify. Two design costs worth review:

| Cost | Why Needed | Simpler Alternative Rejected Because |
| --- | --- | --- |
| Lease column plus background reconciler instead of one transaction around the charge | The charge is a network call; holding a database transaction (and lock) across a provider timeout would exhaust connections and still not make the provider call atomic | A single transaction cannot roll back an approved charge, so it would hide, not remove, the crash window |
| Order id equals the idempotency key | Gives "one key end to end" literally and makes the order lookup by id or key one route | A server-generated order id would need a separate key-to-order index and a second route |
