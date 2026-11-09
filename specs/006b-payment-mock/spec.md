# Feature Specification: Payment Mock

**Feature Branch**: `006b-payment-mock`
**Created**: 2026-11-09
**Status**: Draft
**Input**: Team plan feature 006b; FR-20 and idempotent charge contract supporting FR-19 and FR-21

## Context

The purchase flow needs a separate virtual payment provider so the core API can exercise approved, declined, delayed, and uncertain payment outcomes without moving real money. This feature defines the provider boundary and test behavior; the order and ticket lifecycle remain owned by feature 006.

## Relevant Requirements

- FR-20: mock payment service with test cards for approval, decline, timeout, and slow response.
- FR-19: one idempotency key is used end to end by the purchase flow.
- FR-21: core API reconciles approval without ticket issuance; this feature provides lookup by idempotency key.
- NFR-02 and NFR-03: explicit component contract; duplicate, timeout, and recovery behavior.
- D-04: payment uses a separate virtual provider.
- Access: `core-api` only over the internal Compose network; no end-user, nginx, or web-app route. V1 has no authentication. The host port is local-development convenience only; `X-Service-Token`/`Svc` is a possible follow-up, not part of 006b.

## Clarifications

### Session 2026-11-09

- Q: What does the timeout card do? A: It never records a charge or answers; every identical retry also times out.
- Q: How does the lost-response case behave? A: A separate test card records approval, then hangs; lookup or a same-key retry returns that approval.
- Q: What happens for undocumented card numbers? A: Reject with `422 invalid_request`; do not approve by default.
- Q: Is the ledger durable across restarts? A: No. Keep it in memory for 006b and document that a restart loses lookup state.

## User Scenarios & Testing

### User Story 1 - Core submits a charge (Priority: P1)

The core API submits a charge and receives a deterministic approval or decline, so the purchase flow can proceed or fail consistently.

**Why this priority**: Charge outcomes are the payment-mock's primary purpose and unblock feature 006.

**Independent Test**: Submit each supported card with a positive EUR amount and verify its documented outcome without the core purchase flow.

**Acceptance Scenarios**:

1. **Given** a valid request with the approved card, **When** the core submits it, **Then** the provider returns an approved charge.
2. **Given** a valid request with the declined card, **When** the core submits it, **Then** the provider returns a declined charge with reason `card_declined`.
3. **Given** an existing idempotency key and identical request body, **When** the request is repeated, **Then** the original charge result and id are returned.
4. **Given** an existing idempotency key and a different request body, **When** the request is repeated, **Then** the provider reports a conflict and creates no second charge.
5. **Given** an unsupported card, non-positive amount, or non-EUR currency, **When** submitted, **Then** the provider rejects the request and records no charge.

### User Story 2 - Core recovers an uncertain result (Priority: P1)

The core API can distinguish a request that never charged from an approval whose response was lost, so retries do not create a second charge and FR-21 can reconcile an approved payment.

**Why this priority**: A lost response must not leave the purchase flow guessing whether payment succeeded.

**Independent Test**: Use the timeout card and the response-lost card with a bounded client timeout; verify charge lookup and same-key retry behavior.

**Acceptance Scenarios**:

1. **Given** the timeout card, **When** the core submits or retries the same request, **Then** each request remains unanswered and no charge is recorded; lookup returns `404 not_found`.
2. **Given** the response-lost card, **When** the core submits the request, **Then** approval is recorded before the request hangs; lookup by the same key returns that approval.
3. **Given** an approval recorded by the response-lost card, **When** the core retries the identical request with the same key, **Then** the stored result is returned immediately with the original charge id.
4. **Given** the slow-response card, **When** submitted, **Then** approval is recorded and returned after five seconds; lookup or same-key retry can recover the recorded result sooner (implemented, test pending).

### Edge Cases

- Concurrent identical requests with one key create at most one charge (implemented, test pending).
- A timeout reservation binds its key to the original body; a different body with that key conflicts even though no charge exists.
- A timeout reservation is not a charge and is not returned by the charge lookup endpoint.
- Restarting the mock clears its in-memory request reservations and charge records; this is a documented limitation, not durable reconciliation.

## Requirements

### Functional Requirements

- **PM-001**: The provider MUST accept a charge request with a UUID idempotency key, positive amount in cents, EUR currency, card number, and description.
- **PM-002**: The provider MUST return the same stored result for an identical request with the same key and MUST reject reuse of a key with a different request body as a conflict.
- **PM-003**: The provider MUST implement the supported test-card outcomes in the [test-card contract](contracts/test-cards.md).
- **PM-004**: The provider MUST reject unsupported card numbers and invalid amount/currency values without creating a charge.
- **PM-005**: The provider MUST allow the core API to look up a recorded charge by idempotency key and report when no charge is recorded.
- **PM-006**: The provider MUST not transfer or process real money.
- **PM-007**: The provider MUST make charge lookup available only for requests received since its most recent start; recovery of prior charge state after a provider restart is out of scope.

### Key Entities

- **Charge request**: caller-provided idempotency key and charge details.
- **Charge record**: immutable result associated with one key and original request.
- **Timeout reservation**: accepted timeout-card request bound to its key, with no charge result.

## Success Criteria

### Measurable Outcomes

- **SC-001**: All documented test cards produce their specified response or timeout behavior.
- **SC-002**: Repeating an identical recorded request returns the original charge id and status; a changed body with the same key returns 409.
- **SC-003**: A timeout-card request and identical retry create zero charge records; lookup returns 404.
- **SC-004**: A response-lost request creates exactly one approved record that is returned by lookup and same-key retry.
- **SC-005**: Unsupported cards and invalid amount/currency values return 422 and create no charge.

## Assumptions and Scope

- All ticket purchases use EUR, consistent with FR-18.
- The mock is a test provider, not a payment-gateway integration.
- The purchase saga, order states, ticket issuance, and automated reconciliation job belong to feature 006 (FR-19 and FR-21), not 006b.
- The in-memory ledger is intentionally volatile for 006b. Reconciliation across a payment-mock restart is not claimed.