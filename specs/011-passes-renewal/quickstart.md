# Quickstart: Passes and Renewal

How to prove feature 011 works end to end. Contracts: [pass-api.md](contracts/pass-api.md),
[pass-events.md](contracts/pass-events.md). Schema: [data-model.md](data-model.md). Decisions:
[research.md](research.md). Nothing here has been run; results go in `docs/evidence/ai-log.csv`.

## Prerequisites

- The local toolchain and Docker Engine from the repository README; a PostgreSQL for `sqlx::test`.
- Compose stack with `core-api`, `payment-mock` and PostgreSQL. Seeded passenger and validator
  device key from 002 and 007.
- Test cards (006b `test-cards.md`): `4242424242424242` approves; `4000000000000002` declines;
  `4000000000000119` times out and records nothing; `4000000000003063` approves after 5 s;
  `4000000000009995` records an approval and never answers the first request.
- Renewal timing in the Rust tests is driven by passing `now` to `renew_once`; the end-to-end script backdates `pass_renewals` and `tickets` columns with SQL and waits one job interval. Neither changes the system clock.

## Automated checks (test files, written before the code)

| File | Proves |
| --- | --- |
| `crates/contracts/tests/pass_contract.rs` | new optional fields round trip; old payloads still parse; `next_attempt_at` omitted when absent; `pass_event_id` is stable |
| unit tests in `passes/period.rs` | `period_end` for months of 28, 29, 30, 31 days; 31 Jan chain does not drift; spring-forward gap and autumn overlap; one second before and after each boundary (SC-005) |
| unit tests in `passes/step.rs` | every row of the state machine in data-model.md, including the 24 h renewal window and the 71 h last retry |
| unit tests in `validation/decide.rs` | pass rule: accepted before `valid_until`, `expired` at it, rescan under 2 min, voided is `used`; single-ride tests unchanged |
| `tests/pass_types.rs` | public listing has three types and prices 150, 600, 3000; request price ignored |
| `tests/pass_purchase.rs` | approved 3-day and monthly purchase: one ticket, right amount, `valid_until`, one `pass_renewals` row for monthly only; declined, timeout and response-lost cards behave as 006 |
| `tests/pass_renewal.rs` | approved renewal: one charge, next period with no gap, one `renewed` event; renewal off: expires at period end; always-declined: valid through grace, events and `expired` at grace end; approved on a retry |
| `tests/pass_renewal_concurrency.rs` | 20 concurrent and repeated runs for one period: one charge, one period, one event (SC-002) |
| `tests/pass_renewal_crash.rs` | stop after charge approved and before extension, and after PAID order but before issue: restart completes once (SC-004) |
| `tests/pass_renewal_unknown.rs` | timeout and response-lost cards: nothing granted, lookup resolves, `pending` blocks the next attempt, unknown at grace end expires, a late approval is `late_approved` and extends nothing |
| `tests/pass_renewal_window.rs` | a job outage over 24 h after the period end: expired with no charge |
| `tests/pass_cancel.rs` | owner, repeat, in grace, foreign, device, visitor, single ride, expired (SC-007); card erased (SC-008) |
| `tests/pass_events.rs` | outbox row in the same transaction; rolled-back step publishes nothing; stream down does not stop renewal (SC-006) |
| `tests/pass_privacy.rs` | scan: no card number in any response, event, outbox payload or captured log (SC-008) |
| `tests/pass_validation.rs` | pass accepted for many journeys and buses, expired at the boundary, grace still accepted, validation does not wait on a payment outage |
| `tests/access_matrix.rs`, `access.rs` | the cancel route is no longer a `501`; its matrix row is unchanged |

## Manual scenarios against the Compose stack (`scripts/passes_e2e.py`)

1. Buy a monthly pass with `4242424242424242`; list tickets; see `valid_until` and `renewal`.
2. Backdate `period_end` and `next_attempt_at` of that pass with SQL (as the 006 and 007 scripts do), wait one `RENEWAL_INTERVAL_SECS`; see one charge and a new period.
3. Buy a monthly pass with `4000000000000002`; backdate `next_attempt_at` and `first_failed_at` step by step through the planned times; see the three retries and the expiry; read the outbox rows.
4. Cancel renewal; run the job past the period end; see no charge and an `expired` event.
5. Stop `payment-mock` during a renewal; start it; see one charge only.
6. Validate a pass before and after `valid_until` with the seeded validator.
7. Stop the event stream during a renewal; start it; see the event published once.

## Checks before the work is declared complete

`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
`cargo test --workspace --locked`, the process integration tests and the relevant container
checks from the README. Anything the environment blocks is reported as unverified.
