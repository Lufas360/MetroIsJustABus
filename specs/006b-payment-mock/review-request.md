# Review Request: 006b Payment Mock

**Draft for Miguel and Simão.** The Spec and Plan gates remain open; the team-plan boxes and U4 are not ticked by this draft. Ivo's feature-owner decisions are recorded in `research.md`.

Please respond **approve**, **approve with changes**, or **object** after reviewing the contract and the restart limitation. Miguel's approval is required for the affected consumer contract; Simão is the independent cross-reviewer.

## What to Read

- Feature scope and acceptance scenarios: [spec.md](spec.md)
- API and error shapes: [contracts/http-api.md](contracts/http-api.md)
- Idempotency and recovery semantics: [contracts/payment-contract.md](contracts/payment-contract.md)
- Deterministic card inputs: [contracts/test-cards.md](contracts/test-cards.md)
- Design and known limitation: [plan.md](plan.md), [research.md](research.md)

## Decisions for Review

- Timeout card `4000000000000119`: no charge is recorded; identical retries also hang; a changed body with the reserved key conflicts.
- Response-lost card `4000000000009995`: approval is recorded before the first request hangs; GET and same-key retry recover the same approval.
- Unknown cards and invalid amount/currency return `422 invalid_request`.
- Ledger is in memory only. A payment-mock restart loses prior request and charge state; durable reconciliation across restart is not claimed.
- Core purchase saga, end-to-end retries, ticket issuance, and FR-21 job remain feature 006.

## Impact on Feature 006

**Miguel**: only the five documented test cards are accepted; `amount_cents` must be greater than zero and `currency` must be `EUR`. Unsupported cards or invalid amount/currency return `422 invalid_request`.

## Validation Status

- `cargo test -p payment-mock --locked`: 5 tests passed.
- `cargo fmt --all`: completed.
- Implemented, test pending: concurrent same-key behavior and slow-card behavior.
- Not run: `cargo clippy`, `cargo test --workspace`, `tests/test_services.py`, Compose scenarios, GitHub Actions CI, load tests, the concurrency test, and the slow-card test.
- An AI evidence row is included; independent code review and contract approval remain pending.

## Requested Review

- **Miguel**: approve or object to the request/response shape, idempotency and lookup semantics, and whether losing lookup state on payment-mock restart is acceptable for FR-19/FR-21.
- **Simão**: independently review the failure scenarios, idempotency boundaries, and the stated restart limitation against NFR-03.