# Quickstart: Validating 006b

These scenarios validate the provider contract. Record only results actually observed. The initial local unit run covers the mock handler; Compose and process-level scenarios remain to be run for review.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`.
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

The in-memory ledger is reset when the service restarts. Do not use restart behavior as evidence of durable FR-21 reconciliation.