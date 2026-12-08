---
description: "Implementation tasks for passenger ticket QR (009b)"
---

# Tasks — Passenger Ticket QR (009b)

**Input**: [Plan](plan.md), [specification](spec.md), [research](research.md),
[data model](data-model.md), [consumer contract](contracts/ticket-qr.md) and
[validation quickstart](quickstart.md).

**Format**: Sequential task IDs. [P] marks independent work in different
files. [US1] and [US2] identify the story being delivered. Paths are relative
to the repository root.

## Phase 1: Setup

- [X] T001 Use GitButler to inspect workspace changes, preserve unrelated work and establish a focused 009b branch on the integrated purchase and 007 baseline. Confirm the real routes in `services/core-api/src/access.rs` and record the revision in `docs/evidence/ai-log.csv`.

## Phase 2: Foundational

- [X] T002 Compare the producer's versioned contract and ownership tests on that baseline with `specs/014-passenger-ticket-qr/contracts/ticket-qr.md`. Confirm the response shape, no-store behavior, status mapping and registered validator setup before consumer implementation.
- [X] T003 Select and pin a browser-compatible local QR encoder in `web/package.json` and `web/package-lock.json`. Check licensing and dependency fit. Render without sending the credential to a third party.

## Phase 3: User Story 1 — Present a purchased ticket (P1, MVP)

**Goal**: Open the selected ticket from the wallet and present its code to 007.

**Independent test**: Open two owned, issued tickets in turn, including one
from a new demo purchase. Verify keyboard and touch access, correct identity,
a validator-readable code and acceptance of the fresh ticket on its first scan.

### Tests

- [X] T004 [US1] Add a consumer contract test in `web/src/api/ticketQr.test.ts` for the authenticated, non-cached read. Cover the agreed success body, matching ticket and exact opaque token, mismatched ticket, unusable credential and non-success responses.
- [X] T005 [P] [US1] Add wallet and view tests in `web/src/pages/TicketPage.test.tsx` and `web/src/pages/TicketQrView.test.tsx` for identifying and opening an issued ticket, no action for an unissued order, and a delayed response for A after selecting B or closing. Check that the rendered code decodes to the exact fixture credential.

### Implementation

- [X] T006 [US1] Implement the bounded, abortable 007 read and response validation in `web/src/api/ticketQr.ts` per `specs/014-passenger-ticket-qr/contracts/ticket-qr.md`. Apply [Wallet ticket.Ticket ID](data-model.md) and [Presentation.transient QR representation](data-model.md).
- [X] T007 [US1] Add the keyboard- and touch-operable wallet action for single rides in `web/src/pages/TicketPage.tsx` and the selected ticket view in `web/src/pages/TicketQrView.tsx`. Show the ticket identity and locally encoded QR. Immediately clear superseded results and ignore late completions. Apply [Wallet ticket.Ticket ID](data-model.md), [Wallet ticket.fare type](data-model.md), [Wallet ticket.issuance time](data-model.md), [Presentation.Session and ticket selection](data-model.md), [Presentation.request lifecycle](data-model.md) and [Presentation.transient QR representation](data-model.md).
- [ ] T008 [US1] Run the US1 test cases in `web/src/api/ticketQr.test.ts` and `web/src/pages/TicketPage.test.tsx`, then demonstrate one new purchase and accepted physical scan using `specs/014-passenger-ticket-qr/quickstart.md`. Apply [Validation outcome.Ticket association](data-model.md) and [Validation outcome.accepted or rejected result from 007](data-model.md) to the observed acceptance evidence.

## Phase 4: User Story 2 — Recover when a ticket cannot be presented (P2)

**Goal**: Recover from a temporary failure and preserve account isolation.

**Independent test**: With a pre-issued ticket and a controlled failure,
restore service and retry once. Verify the selected code appears with zero
new orders. Repeat with expired and different accounts and verify no QR
or private details are shown.

### Tests

- [X] T009 [US2] Add error and recovery coverage in `web/src/pages/TicketQrView.test.tsx` and `web/src/api/ticketQr.test.ts` for timeout, 503, unusable data, privacy-preserving denial and retry with zero order writes. Use the current producer denial mapping to exercise the unavailable presentation state. The 007 API has no distinct response for ticket ineligibility.
- [X] T010 [P] [US2] Add signed-out, expired-session and account-switch regressions in `web/src/pages/TicketPage.test.tsx` and `web/src/pages/TicketQrView.test.tsx`, including a pending result that completes after session loss. Verify that only the active owner can see a QR and that expired sessions can return through sign-in.

### Implementation

- [X] T011 [US2] Implement accessible loading, retry, unavailable and denied states in `web/src/pages/TicketQrView.tsx`, with typed outcomes in `web/src/api/ticketQr.ts` as needed. Retry only the selected credential read. Apply [Presentation.request lifecycle](data-model.md) and [Presentation.transient QR representation](data-model.md). Leave used/voided decisions with 007.
- [X] T012 [US2] Connect QR session expiry to the existing sign-in flow in `web/src/pages/TicketPage.tsx` through the existing auth context. Clear the view across logout, navigation and account changes per [Presentation.Session and ticket selection](data-model.md).
- [X] T013 [US2] Run the US2 cases in `web/src/pages/TicketPage.test.tsx` and `web/src/pages/TicketQrView.test.tsx` and verify privacy and retry with `specs/014-passenger-ticket-qr/quickstart.md`.

## Phase 5: Polish & Cross-Cutting Concerns

- [X] T014 Run the web, Rust format/Clippy/build/unit/doc, process integration and relevant container checks in `README.md` and `specs/014-passenger-ticket-qr/quickstart.md`. Record failures, corrections and blocked checks in `docs/evidence/ai-log.csv`.
- [ ] T015 Run full SC-001 through SC-005 acceptance using `specs/014-passenger-ticket-qr/quickstart.md`. Record source and image revisions, real camera scans, timers, account isolation, recovery, same-bus duplicate and race results in `docs/evidence/ai-log.csv`.
- [ ] T016 Obtain independent review on the integrated revision and record the outcome in `docs/evidence/ai-log.csv`. Update 009b Built in `docs/team-plan.md` only after successful acceptance and review.

## Validation Status

Implementation worktree: `009b-qr-integration`, based on develop at
`f12356125308f271c7d9c057e3a87522376cc06c`. See the implementation evidence
in `docs/evidence/ai-log.csv`. Automated browser QR decoding and API
validation ran successfully, including one acceptance through the 007 video
decoder with a synthetic camera stream. T008 and T015 still require a physical
phone-to-camera scan. T016 requires independent review.

## Dependencies & Execution Order

`T001 → T002 → T003 → US1 → US2 → T014 → T015 → T016`

US1 implements presentation. US2 reuses its view and request, but can be
tested with a pre-issued ticket without repeating US1's purchase demo.

## Parallel Opportunities

- US1: T004 and T005 can be authored concurrently after T003. Run them
  against the planned interfaces before T006 and T007.
- US2: T009 and T010 can be authored concurrently after US1. Implement
  T011 and T012 in sequence to settle the view-to-account handoff.
- Keep acceptance evidence on the same integrated revision.

## Implementation Strategy

Deliver US1 first and demonstrate a purchased ticket scanning on 007. Add US2
to complete session isolation and failure recovery. Complete cross-cutting
checks and independent review before closing 009b.
