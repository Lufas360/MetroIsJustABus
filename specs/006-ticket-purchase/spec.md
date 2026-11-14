# Feature Specification: Ticket Purchase

**Feature Branch**: `006-ticket-purchase`
**Created**: 2026-11-09
**Status**: Draft
**Input**: Team plan feature 006 (owner Miguel); FR-03, FR-18 (single ride), FR-19, FR-21; access matrix FR-43

## Context

A passenger buys a single-ride ticket and later sees it among the tickets on their account. The purchase is a saga of three steps: an order is created (PENDING), the payment provider is charged (PAID), and the ticket is issued (ISSUED). One idempotency key identifies the purchase end to end, so a retry after a timeout, a duplicate request or a crash never charges twice and never issues two tickets. If a payment was approved but no ticket was issued, the system finds it and finishes the job without passenger action.

The payment provider is the separate virtual service defined by [006b payment-mock](../006b-payment-mock/spec.md). Presenting or validating the ticket (QR, 60 minute validity, rescans) belongs to feature 007; passes and renewal belong to feature 011.

## Relevant Requirements

- FR-03: passengers acquire tickets and consult the tickets on their account.
- FR-18: single ride, EUR 1.50, stored as 150 cents, one flat price, no discounts. Only the single ride is in scope here.
- FR-19: order PENDING -> payment -> PAID -> ticket ISSUED, one idempotency key end to end; never double charge or double issue.
- FR-21: automatic reconciliation of payments approved without an issued ticket.
- FR-43 and AUTH-009: access follows the [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md). `POST /api/v1/orders` and `GET /api/v1/tickets` are `Pa` (the order lookup of TP-008a is an addition to the matrix); a passenger reaches only their own orders and tickets. `GET /api/v1/ticket-types` is public.
- NFR-03, NFR-09: timeouts, retries, duplicates and recovery keep data consistent; domain events go through a transactional outbox.
- Q4 target (illustrative): 95% of purchases complete within 3 s.
- Consumers of the issued event: feature 008 (notifications) via the existing `core.v1.ticket.issued` contract.

## Clarifications

### Session 2026-11-09

- Q: If a card is declined and the passenger retries with the same idempotency key, is the failed order final? → A: Yes. A declined order is final for its key: the same key and body return the original declined result and no new payment attempt is made. A new attempt needs a new key.
- Q: After "outcome not yet known", how does the passenger learn the final result? → A: A read-only lookup of the passenger's own orders (by order id or idempotency key) returns the current state; a same-key retry also returns the current state.
- Q: How long may an order stay PENDING with an unknown payment outcome before "no charge recorded" counts as a failed order? → A: 2 minutes. Before that, reconciliation leaves the order PENDING; the limit is a default that the plan may make configurable but must stay well above the provider's 5 s slow response.

## User Scenarios & Testing

### User Story 1 - Buy a single ride (Priority: P1)

A signed-in passenger buys a single-ride ticket with a card and receives a ticket on their account.

**Why this priority**: This is the core value of the feature and the critical path to validation (007) and the web purchase flow (009b).

**Independent Test**: With a seeded passenger and the payment provider's approved test card, submit one purchase and list the passenger's tickets.

**Acceptance Scenarios**:

1. **Given** a signed-in passenger, **When** they purchase a single ride with an approved card, **Then** an order reaches ISSUED, exactly one ticket of type single ride exists on their account and the amount charged is 150 cents in EUR.
2. **Given** a signed-in passenger, **When** they purchase with a declined card, **Then** no ticket is issued, the order ends in a failed state with a clear reason and nothing is charged; repeating the same key and body returns that same failed result, and a new attempt needs a new key.
3. **Given** a passenger with issued tickets, **When** they list their tickets, **Then** they see only their own tickets, each with type and issue time (validity and use state belong to feature 007).
4. **Given** a request without a valid session or from a non-passenger role, **When** it calls purchase or ticket listing, **Then** it is refused with `401` or `403` as defined by the access matrix and no order is created.
5. **Given** a passenger, **When** they read ticket types, **Then** the single ride and its price of 150 cents are shown, with no authentication required.

---

### User Story 2 - Retry safely (Priority: P1)

A passenger or client repeats a purchase because a response was lost, the request timed out or the button was pressed twice, and the outcome is the same as if it had been sent once.

**Why this priority**: FR-19 makes "never double charge or double issue" the central correctness rule of the feature.

**Independent Test**: Send the same purchase with the same idempotency key repeatedly, including concurrently and after the payment provider's timeout and response-lost test cards, then count charges and tickets.

**Acceptance Scenarios**:

1. **Given** a completed purchase, **When** the identical request is repeated with the same key, **Then** the original order and ticket are returned and no second charge or ticket is created.
2. **Given** several identical requests with one key arriving concurrently, **When** they are processed, **Then** at most one order, one charge and one ticket result.
3. **Given** a key already used by the same passenger with a different request body, **When** it is reused, **Then** the request is rejected as a conflict and nothing changes.
4. **Given** a key used by another passenger, **When** a passenger submits it, **Then** they cannot read or affect the other passenger's order.
5. **Given** the provider does not answer in time (timeout card), **When** the purchase is attempted, **Then** the passenger gets a clear "outcome not yet known" response, the order stays PENDING, the passenger can look up the order's current state, and a retry with the same key does not charge twice.
6. **Given** the provider approved the charge but the response was lost (response-lost card), **When** the passenger retries with the same key, **Then** the existing approval is used and exactly one ticket is issued.

---

### User Story 3 - Recover approved-but-unissued payments (Priority: P1)

If the system stops or fails after a payment is approved and before the ticket is issued, a background reconciliation completes the purchase without the passenger doing anything.

**Why this priority**: FR-21 and NFR-03; without it a crash takes money without giving a ticket.

**Independent Test**: Stop the service between the approved payment and ticket issue, restart it, and verify the ticket appears once.

**Acceptance Scenarios**:

1. **Given** an order whose payment is approved but with no ticket, **When** reconciliation runs, **Then** exactly one ticket is issued and the order becomes ISSUED.
2. **Given** an order stuck PENDING with an unknown payment outcome, **When** reconciliation runs, **Then** it asks the provider for the outcome by idempotency key: approved leads to a ticket, no charge recorded after 2 minutes in PENDING leads to a failed order (earlier than that the order stays PENDING), and no second charge is ever created by reconciliation.
3. **Given** reconciliation runs repeatedly or from more than one instance, **When** it meets an already issued order, **Then** nothing changes.
4. **Given** the provider is unreachable, **When** reconciliation runs, **Then** the order is left unchanged and retried later, with no ticket issued on an unconfirmed payment.

---

### User Story 4 - Announce issued tickets (Priority: P2)

Other components learn that a ticket was issued without the purchase depending on them.

**Why this priority**: Required for notifications (008) but not for a passenger to hold a ticket.

**Independent Test**: Issue a ticket, then read the outbox and the stream; stop the notifications component and confirm purchase still works.

**Acceptance Scenarios**:

1. **Given** a ticket is issued, **When** the issue is committed, **Then** one `core.v1.ticket.issued` event is recorded in the same transaction as the ticket and is published afterward.
2. **Given** the event stream is unavailable, **When** a ticket is issued, **Then** issuing still succeeds and the event is published once the stream recovers, with no loss and no duplicate effect for consumers that deduplicate.
3. **Given** the issue transaction fails, **When** it rolls back, **Then** no event is published.

### Edge Cases

- A crash between order creation and the charge, between the charge and PAID, and between PAID and ISSUED each end in exactly one charge at most and exactly one ticket at most after recovery.
- A passenger buys several single rides in a row with different keys; each is an independent purchase.
- The provider returns a conflict for a reused key with a different body: the order is not issued and the situation is reported as an error, not retried blindly.
- The provider is restarted after recording an approval but before answering (006b durable ledger): the lookup finds the recorded charge and the order ends `issued` with one ticket and one event. While the provider is down or not ready the outcome is unknown, so the order stays `pending` and is retried; only a `404` means no charge recorded.
- A missing, malformed or non-UUID idempotency key is rejected before any order is created.
- An unknown ticket type or a client-supplied price is rejected; the price comes from the system, never the request.
- A disabled or deleted account cannot purchase; its existing tickets are not exposed to other accounts.
- Purchases for the same passenger do not block each other.

## Requirements

### Functional Requirements

- **TP-001** (FR-03, FR-43): An authenticated passenger MUST be able to create a purchase order for a ticket type; unauthenticated callers get `401` and other roles `403`.
- **TP-002** (FR-18): The system MUST offer a single-ride ticket type with a flat price of 150 cents in EUR and no discounts; the price MUST be set by the system, not by the request.
- **TP-003** (FR-19): Every purchase MUST carry one idempotency key that is used for the order, the payment charge and the ticket, so the same purchase is recognizable at every step.
- **TP-004** (FR-19): An order MUST move through PENDING, PAID and ISSUED in that order, and MUST end in a failed state when payment is declined or definitively not recorded. A failed order is final for its idempotency key and MUST NOT start a new payment attempt.
- **TP-005** (FR-19): Repeating a request with the same key and identical content MUST return the original result, including a declined or failed result, without a new order, charge or ticket.
- **TP-006** (FR-19): Reusing a key with different content MUST be rejected as a conflict and change nothing.
- **TP-007** (FR-19): Concurrent identical requests MUST produce at most one order, one charge and one ticket.
- **TP-008** (FR-19, NFR-03): When the payment outcome is unknown (timeout or lost response) the order MUST stay PENDING, the passenger MUST be told the outcome is not yet known, and a retry with the same key MUST NOT create a second charge.
- **TP-008a** (FR-03, FR-43, AUTH-009): A passenger MUST be able to read the current state of their own orders by order id or idempotency key. The lookup is `Pa`; another account's order is indistinguishable from a missing one. This route is not yet in the [access matrix](../002-auth-roles-devices/contracts/access-matrix.md); adding it needs the matrix's contract-owner review.
- **TP-009** (FR-21): The system MUST periodically reconcile orders that are PAID without a ticket and orders left PENDING. For a PENDING order it MUST query the payment provider with the idempotency key as soon as no request is working on the order: an approval is completed (ticket issued once) and a decline fails the order. "No charge recorded" fails the order only after it has been PENDING for more than 2 minutes; before that it stays PENDING. Reconciliation MUST NOT create a new charge.
- **TP-010** (FR-21): Reconciliation MUST be safe to run repeatedly and by more than one instance at once.
- **TP-011** (FR-19): A ticket MUST be issued only after the payment is confirmed approved.
- **TP-012** (FR-03, FR-43, AUTH-009): A passenger MUST be able to list their own tickets and MUST NOT see or affect another account's orders or tickets.
- **TP-013** (NFR-09): Issuing a ticket MUST record a `core.v1.ticket.issued` event in the same transaction through a transactional outbox; a rolled-back issue MUST publish nothing.
- **TP-014** (NFR-10): Purchase MUST keep working when the event stream or notifications are down.
- **TP-015** (NFR-03): Every purchase failure path MUST give a distinct, non-sensitive reason (declined, outcome unknown, conflict, invalid request) and MUST NOT expose card details in responses or logs.
- **TP-016** (FR-18): The public ticket-types listing MUST show the single ride and its price. Creating or changing ticket types and prices is out of scope here (feature 010, FR-38).

### Key Entities

- **Ticket type**: a sellable product with a stable identifier, name and price in cents. This feature provides the single ride.
- **Order**: one purchase attempt by one passenger, with the idempotency key, ticket type, amount, state (PENDING, PAID, ISSUED, failed) and timestamps.
- **Payment attempt**: the link between an order and the provider charge, identified by the same idempotency key, holding the last known provider outcome.
- **Ticket**: an issued single ride owned by one account, created from exactly one order. Its validity and use belong to feature 007.
- **Outbox event**: a ticket-issued record stored with the ticket and published afterward.

## Success Criteria

### Measurable Outcomes

- **SC-001**: A passenger with an approved card has an issued ticket on their account after one purchase; a declined card yields no ticket and no charge.
- **SC-002**: Across at least 20 repeated requests with one key, including concurrent ones, exactly one charge and one ticket exist.
- **SC-003**: With the provider's timeout card and response-lost card, no scenario produces more than one charge or ticket, and the response-lost purchase ends with exactly one ticket after retry or reconciliation.
- **SC-004**: After the service is stopped at each step boundary (after order, after charge, after PAID) and restarted, every approved payment ends with exactly one ticket and no unapproved payment yields a ticket.
- **SC-005**: Every ticket-issued event matches an issued ticket one-to-one, including after a restart or stream outage; none is published for a rolled-back issue.
- **SC-006**: No passenger can read or change another passenger's orders or tickets, and unauthenticated or wrong-role calls are refused as the access matrix specifies.
- **SC-007**: In the normal case, 95% of purchases complete within 3 s (illustrative target; verified by feature 015, otherwise recorded as `not measured`).

## Assumptions and Scope

- The payment provider is the 006b mock; `core-api` is its intended caller, but Compose's shared network does not enforce caller identity (002 access matrix). Its ledger is durable (PostgreSQL), so reconciliation across a provider restart is in scope and is checked by quickstart scenario 16.
- Test card numbers come from the 006b [test-card contract](../006b-payment-mock/contracts/test-cards.md). Card details are passed to the provider and never stored in core.
- Single ride only. The 3-day pass, monthly pass, auto-renewal and refunds are out of scope (feature 011 and stretch).
- Ticket QR codes, validity windows, validation and the 2-minute rescan rule are feature 007; this feature only creates tickets and exposes the list.
- The passenger purchase page is feature 009b; admin ticket lookup, void and price changes are feature 010.
- The 002 session and role mechanism is used as built; this feature adds no new roles.
- Audit entries for purchases are feature 013, not added here.
- A PENDING order is treated as stuck after 2 minutes (clarified); the reconciliation run interval is chosen in the plan.
