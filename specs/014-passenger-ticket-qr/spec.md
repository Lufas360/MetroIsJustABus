# Feature Specification — Passenger Ticket QR (009b)

**Feature Branch**: Pending branch assignment
**Created**: 2026-12-07  
**Status**: Draft  
**Input**: “fazer o resto da 009b”

This increment lets a passenger present a purchased single-ride ticket at boarding.
Authentication and purchase with wallet are the baseline delivered by PRs #116
and #118. The remaining milestone acceptance is a demonstrable journey from
purchase through QR validation. The 007 increment owns ticket validation.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Present a purchased ticket (Priority: P1)

A signed-in passenger opens a ticket from their wallet and presents its QR on
their phone at boarding.

**Why this priority**: A purchased ticket needs to be usable at boarding.

**Independent Test**: Sign in with an account owning two issued tickets, open
each ticket in turn on a phone and read its QR with the 007 validator.

**Acceptance Scenarios**:

1. Given an issued ticket eligible for presentation, when its owner opens it
   from the wallet, then the passenger sees a scannable QR and enough ticket
   information to distinguish it from other tickets.
2. Given a newly completed single-ride purchase, when the passenger opens the
   issued ticket and presents it to the registered validator, then the validator
   accepts the first scan under the existing 007 rules.
3. Given two tickets, when the passenger selects the second before the first
   finishes loading, then only the second ticket's QR can appear.

### User Story 2 - Recover when a ticket cannot be presented (Priority: P2)

A passenger can distinguish a temporary loading failure from a ticket that
cannot be presented and can retry a temporary failure without buying again.

**Why this priority**: A transient failure at boarding should not trigger another purchase.

**Independent Test**: Open an owned ticket during a temporary service failure,
restore service and retry. Repeat with an expired session and an unowned ticket.

**Acceptance Scenarios**:

1. Given a timeout or temporary outage, when the passenger opens a ticket, then
   the view shows an accessible recovery message and a retry. Once service is
   restored, retrying displays the selected ticket without creating an order.
2. Given an expired session, a signed-out passenger or another passenger's ticket,
   when access is attempted, then no QR or private ticket details are shown.
   A passenger with an expired session can sign in again.
3. Given a ticket that the ticket service marks unavailable for presentation,
   when the owner opens it, then the view explains that the ticket cannot be
   presented and displays no QR.

### Edge Cases

- A pending or declined purchase has no issued ticket to present.
- A late result after navigation or a session change cannot reveal the previous QR.
- A duplicate scan or concurrent scan follows 007 rules for a single ride.
- Missing or unusable QR data produces the same recovery path as a temporary failure.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001** (FR-03, FR-23): The wallet MUST let the passenger open an
  issued ticket by keyboard or touch and identify the selected ticket in the QR view.
- **FR-002** (FR-23, FR-24): For an eligible ticket, the QR MUST represent the
  signed ticket credential supplied by the ticket service and be readable by the
  registered 007 validator from a phone display.
- **FR-003** (FR-42, FR-43, FR-46): Only the authenticated ticket owner MUST be
  able to obtain or see its QR. Leaving the ticket view, signing out or changing
  accounts MUST clear the displayed code and prevent late results from revealing it.
- **FR-004** (FR-03, NFR-03): The view MUST communicate loading, temporary
  failure and service-declared ineligibility accessibly. The passenger MUST be
  able to retry a temporary failure for the selected ticket without placing a
  new order. Missing or unusable QR data MUST be treated as a recoverable failure.
- **FR-005** (FR-04, FR-23, FR-26, FR-27): Opening or retrying presentation MUST
  leave ticket validity and usage unchanged. The registered validator MUST apply
  the existing first-scan, duplicate and concurrent validation rules.

### Key Entities *(include if feature involves data)*

- **Issued ticket** — A single-ride entitlement linked to one passenger.
- **Signed ticket credential** — The ticket service's proof presented as a
  scannable QR code.
- **Validation outcome** — The validator's decision for a ticket presented on a bus.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In five consecutive demonstration purchases, a passenger opens
  the newly issued ticket from the wallet and obtains an accepted first scan.
- **SC-002**: In all acceptance cases covering an expired session, signed-out
  access, a different account and a late response after changing tickets, zero
  unauthorized or mismatched QR codes appear.
- **SC-003**: In each simulated timeout or temporary outage, one retry after
  service recovery shows the selected QR and creates zero additional orders.
- **SC-004**: With the wallet already loaded and the demo services healthy, a
  passenger can open the selected QR within 10 seconds using touch or keyboard.
- **SC-005**: Duplicate and concurrent scan scenarios yield one consumed ride
  per ticket under the validator's existing rules.

## Assumptions

- The scope is passenger presentation of single-ride tickets. Validator
  behavior belongs to 007. Rotating QR, offline presentation and additional
  fare products are outside this increment.
- Planning must confirm the 007 credential and ownership contract on the target
  baseline. The local checkout inspected for this specification still has a
  scaffold for QR retrieval. End-to-end acceptance requires a working producer
  and a registered validator.
- The sample size and presentation time are proposed demo acceptance targets.
  Human review and observed acceptance results are required before the milestone
  is marked Built.

Project references: [009 passenger web](../009-passenger-web/spec.md),
[006 ticket contract](../006-ticket-purchase/contracts/http-api.md),
[requirements](../../docs/requirements.md),
[authentication PR](https://github.com/Lufas360/MetroIsJustABus/pull/116),
[purchase and wallet PR](https://github.com/Lufas360/MetroIsJustABus/pull/118).

