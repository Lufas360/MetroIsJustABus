# Implementation Plan: Passes and Renewal

**Branch**: `011-passes-renewal` | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/011-passes-renewal/spec.md`

**Status**: Draft. Not approved. The Plan box in `docs/team-plan.md` is ticked only after the
affected owners (below) approve. Nothing here is a stakeholder decision. The three spec
clarifications (stored test card, 3-day start at purchase, minimal pass validation) were answered
by proposal while the owner was away and are repeated under "Decisions for the Plan gate".
Miguel Santos, as owner of 011, approved those answers and every decision listed under "Decisions
for the Plan gate" on 2026-12-05. That is the owner's approval only: the approvals in the table
below (Ivo, André, Luís, Simão) are still open.

## Summary

Two new ticket types, `3-day-pass` (600 cents) and `monthly-pass` (3000 cents), are sold by the
existing 006 purchase saga without a new route: `POST /api/v1/orders` already takes any active
`ticket_type_id`. A ticket type gains a `kind` that says how the ticket's period is set. At
issue, a pass ticket gets `valid_until` (3-day: issue plus 72 hours; monthly: one Europe/Lisbon
calendar month from issue). A monthly pass also gets one `pass_renewals` row holding the renewal
state and the card kept for renewal.

A background renewal job, started beside the 006 reconciler, takes the monthly passes whose
next step is due, claims each with a lease, and decides one step: charge for the next month,
record a decline and schedule a retry, or expire. Every charge uses an idempotency key derived
from the pass, the period and the attempt, so a repeated or concurrent run charges once. A
decided step is one transaction: the attempt row, the new state, the ticket's `valid_until` and
the `core.v1.pass.renewal` outbox event with a deterministic id. An unknown payment outcome
grants nothing and is resolved later by looking the charge up, as 006 does.

Validation (007) reads `valid_until` for pass tickets: a pass inside its period is accepted for
any number of journeys and is never consumed; outside it, it is rejected as `expired`. The
renewal can be cancelled with the already reserved `DELETE /api/v1/tickets/{id}/renewal`, and the
pass state is read through new optional fields on `GET /api/v1/tickets`. Decisions and
alternatives: [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: existing `axum`, `sqlx`, `tokio`, `serde`, `chrono`, `chrono-tz`,
`uuid` (v5), `tracing`. No new crate (no encryption library: see R3).

**Storage**: PostgreSQL, `core` database, migration `0012_passes_renewal.sql`
([data-model.md](data-model.md)): columns on `ticket_types`, `tickets` and `orders`, new tables
`pass_renewals` and `renewal_attempts`, two seed rows, the `validations` kind check unchanged;
the existing `outbox` table for the event.

**Testing**: `cargo test` for pure logic (month arithmetic, renewal step decision, pass decision);
`#[sqlx::test]` database tests for atomicity, concurrency, idempotency, crash points, outage,
access and privacy; contract tests in `crates/contracts`; `scripts/passes_e2e.py` for a real
process run ([quickstart.md](quickstart.md)).

**Target Platform**: Linux containers via Compose (NFR-07).

**Project Type**: multi-service backend (existing workspace); the change is inside `core-api` and
`contracts`.

**Performance Goals**: no new latency target. Validation of a pass is the same single transaction
as 007 and never calls the payment provider (PAS-014). The renewal job processes a bounded batch
per pass over the table and is not on any request path.

**Constraints**: exactly one charge, one new period and one event per renewal attempt across
several `core-api` instances (database lease, no in-process lock); the card never appears in a
response, event or log; a stream, notification or payment outage must not stop purchase or
validation (NFR-10); times stored in UTC, boundaries tested across month lengths and both clock
changes (NFR-11); services start without the database; contract changes need the affected owners
(constitution III).

**Scale/Scope**: 100 passengers (NFR-12); at most a few hundred passes. One due-scan per interval.

## Constitution Check (constitution 1.2.0)

*GATE: before research. Re-checked after design below.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | All state is in `core-api`'s database; notifications learns of renewals only through the existing event; payment-mock is reached only through its HTTP contract | Pass |
| II. Traceability, honest status | Every PAS requirement cites an FR, NFR or D id. The 3 clarification answers, the 71-hour retry and the stored test card are stated as proposals, not decisions | Pass |
| III. Contract-first | [pass-api.md](contracts/pass-api.md) and [pass-events.md](contracts/pass-events.md) are written before code; the changes are additive optional fields, so `AUTH_CONTRACT_VERSION` and event `schema_version` stay `1`; the reserved `DELETE` route keeps its matrix row | Pass |
| IV. Failure-aware correctness | Concurrent and repeated runs, a crash between charge and period extension, a lost response, a provider outage, a stream outage, a rolled-back step and every clock boundary are each a named test ([quickstart.md](quickstart.md)) | Pass |
| V. Verified AI development | `ai-log.csv` rows with checks that actually ran; tests written before code; a scan test proves no card number reaches a response, event or log | Pass |
| Delivery: secrets not committed | No new secret; the stored card is a public test number (R3) | Pass, with the limit stated in Complexity Tracking |

*Re-check after design (2026-12-05)*: no new violations. Limits are in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/011-passes-renewal/
├── spec.md
├── plan.md                      # this file
├── research.md                  # decisions R1 to R14
├── data-model.md                # migration 0012
├── quickstart.md                # test files and manual scenarios
├── tasks.md
├── contracts/
│   ├── pass-api.md              # ticket types, ticket fields, cancel renewal, validation of passes
│   └── pass-events.md           # core.v1.pass.renewal as produced
└── checklists/requirements.md
```

### Source code (repository root)

```text
crates/contracts/src/
├── api.rs                       # TicketTypeResponse + kind; TicketResponse + valid_until, renewal
├── core_events.rs               # PassRenewal + optional next_attempt_at; pass_event_id helper
└── validation.rs                # docs only: first/transfer also mean later journeys of a pass
crates/contracts/tests/pass_contract.rs

services/core-api/
├── migrations/0012_passes_renewal.sql
└── src/
    ├── purchase/saga.rs         # orders.renewal_card for monthly orders; issue() sets valid_until
    │                            #   and creates the pass_renewals row, clears the card on failure
    ├── passes/                  # new module
    │   ├── mod.rs               # cancel handler, ticket pass view
    │   ├── period.rs            # pure: add_months in Europe/Lisbon, anchor + period_no (R4, R5)
    │   ├── step.rs              # pure: the renewal step decision (R6, R7)
    │   ├── store.rs             # claim, charge, complete, expire; one transaction per step
    │   └── job.rs               # run loop and renew_once(state, now)
    ├── validation/decide.rs     # pass rule next to the single-ride rule (R10)
    ├── validation/store.rs      # SELECT joins ticket_types.kind and tickets.valid_until
    ├── bootstrap.rs             # PassConfig: RENEWAL_INTERVAL_SECS, RENEWAL_LEASE_SECS
    ├── access.rs                # DELETE stub replaced; row unchanged
    ├── main.rs                  # spawn passes::job::run
    └── lib.rs                   # mod passes
services/core-api/tests/         # files listed in quickstart.md
scripts/passes_e2e.py
compose.yaml, README.md          # config and the new behaviour
specs/002-auth-roles-devices/contracts/access-matrix.md   # DELETE row marked implemented
```

**Structure Decision**: a new `passes` module, not a growth of `purchase`: the saga issues
tickets, the passes module keeps a ticket alive. Pure functions (`period`, `step`, the pass part
of `decide`) are split out so every boundary is unit-tested without a database or a clock.
Every function that depends on time takes `now` as an argument or reads it from SQL, like
`decide()`; there is no clock abstraction (R12).

## Delivery order

1. **Contract first** (reviewable alone, unblocks André's 009d and Ivo's 008): the `api.rs`
   fields, `PassRenewal.next_attempt_at`, `pass_event_id`, and their contract tests. No database.
2. **Types and purchase**: migration, seed rows, `kind`, `valid_until` at issue, the renewal
   card handling, the `pass_renewals` row. Satisfies PAS-001 to 004, PAS-017 (first half).
3. **Renewal job**: `period.rs`, `step.rs`, `store.rs`, `job.rs`, the event. Tests first.
   Satisfies PAS-005 to 007, 009, 010, 013, 016.
4. **Cancel and pass view**: the `DELETE` handler, ticket fields, matrix row. Satisfies PAS-008,
   PAS-011, PAS-017 (second half).
5. **Pass validation**: `decide.rs` and `store.rs`. Satisfies PAS-012.
6. **Verification**: access tests, privacy scan, `passes_e2e.py`, README, Compose, evidence row,
   and the unticked boxes reported honestly.

Steps 1 to 5 can be stacked branches above `011-passes-renewal`.

## Decisions for the Plan gate

Choices made while planning that the reviewers may overrule:

1. **The card for renewal is kept as a plain test number** in `orders.renewal_card` and
   `pass_renewals.card_number`, erased when renewal ends (R3). Spec clarification 1. Ivo, as
   owner of the payment contract, should say whether a provider token (a 006b change) is
   preferred.
2. **A pass starts at purchase** (R4). Spec clarification 2.
3. **Passes are validated with the 007 token and result shapes** (R10). Spec clarification 3.
4. **Retries at 24, 48 and 71 hours after the first failure; grace ends at 72 hours** (R7).
5. **A renewal may be started only within 24 hours after the period ended**; later, the pass
   expires with no charge (R8). This is how a long job outage avoids charging for a past period.
6. **A late approval after expiry never extends the pass** and is recorded for staff follow-up
   (R9). There is no refund.
7. **`PassRenewal` gains an optional `next_attempt_at`** (R11), additive in schema version 1.
8. **008 draft conflict**: FR-34 asks for notice of renewal failure but the 008 draft processes
   `retry_scheduled` without a notification. Ivo and Miguel settle this in review; this feature
   always emits the event.
9. **The migration is `0012`.** If another feature's migration merges first, the second renumbers.
10. **Built differently from the first draft** (all recorded in the documents):
    `create_or_load_with_card` keeps the card on the order in the same statement that creates
    it; validation reads `tickets.valid_until` and not the ticket type; the renewal job always
    looks up pending attempts; a disabled account is never charged (PAS-016); the ticket view
    adds `renewal.last_failure` for the distinct reason of PAS-015.

## Approvals needed (Plan gate)

| Owner | Reviews | Why |
| --- | --- | --- |
| Ivo | `pass-events.md` (event meaning, `next_attempt_at`, the `retry_scheduled` notification), the stored test card | consumes the event (008) and owns the payment contract |
| André | `pass-api.md` ticket and ticket-type fields | builds 009d (pass purchase, renewal cancel, period display) |
| Luís | the pass rule in validation | builds the validator UI (007) and the admin ticket pages (010) |
| Simão | the migration and the `core-api` and `contracts` changes | co-owns `core-api` and the contracts crate |

Miguel owns 002, 006, 007 and 011. One approving review is enough to merge (H4); the Plan box is
ticked once the approvals above are recorded in the PR description.

## Complexity Tracking

| Item | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| A stored card number (R3) | the mock accepts only a card number, and FR-22 needs a charge without the passenger | asking each month is not automatic; a provider token is a 006b contract change not yet agreed. Limit: it is only ever a public test number, and not encrypted |
| `renewal_attempts` rows for every attempt (R6) | the idempotency key, the unknown-outcome lookup and the late-approval record need a durable row | deriving state from the pass row alone cannot show a pending charge after a crash |
| Lease column on `pass_renewals` (R13) | several `core-api` instances must not charge one period twice | an in-process lock fails with two instances; `FOR UPDATE SKIP LOCKED` cannot span the payment call |
| Period computed from an anchor and a period number (R5) | avoids drift (31 Jan, 28 Feb, 31 Mar) | adding one month to the previous end drifts the day permanently |
| Pass journeys reuse `first` and `transfer` kinds (R10) | no change to the append-only `validations` constraints | a new kind needs a constraint change across 007's tests for no passenger-visible gain |
