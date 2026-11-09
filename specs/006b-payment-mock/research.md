# Research: Payment Mock

Date: 2026-11-09. Decisions below define the 006b contract; FR-19 purchase orchestration and FR-21 reconciliation execution remain with feature 006.

## R1. Unknown card numbers

- **Decision**: Reject cards outside the documented test-card set with `422 invalid_request`; do not approve arbitrary values.
- **Rationale**: A closed set makes outcomes deterministic and catches typos in the core integration instead of silently approving them.
- **Alternative**: Approve every non-decline card. Rejected because accidental or malformed test data would produce a false approval.
- **Owner decision**: Ivo, 2026-11-09.

## R2. Timeout card and idempotency

- **Decision**: `4000000000000119` never returns a response and never creates a charge. An identical retry with the same key behaves the same. The mock reserves the key/body in memory so a different body with that key conflicts; charge lookup remains `404`.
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

- **Decision**: Keep request reservations and charges in memory for 006b; restart clears them.
- **Rationale**: Retains the existing mock's no-database boundary and keeps it independently runnable.
- **Alternative**: Persist charges in PostgreSQL. Deferred because it adds schema and operational dependencies. The limitation is explicit: restart durability is not claimed for FR-21.
- **Owner decision**: Ivo, 2026-11-09.