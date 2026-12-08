# Implementation Plan — Passenger Ticket QR (009b)

**Branch**: `014-passenger-ticket-qr` (Spec Kit identifier, checkout not confirmed. Project milestone remains 009b.)  
**Date**: 2026-12-07  
**Input**: [Feature specification](spec.md)

## Summary

Extend the authenticated `/tickets` wallet so a passenger can present an issued
single-ride ticket to the 007 validator. Load the selected ticket's credential
on demand from 007 and display it for scanning. Preserve the existing purchase
and wallet flows. Verify purchase, presentation and validation together after
integrating the producer.

## Technical Context

| Area | Plan |
| --- | --- |
| Language and runtime | Existing TypeScript, React, Vite and Node.js 22+ |
| Dependencies | 002 passenger session, 006/006b demo purchase, 007 credential and validator |
| Storage | Selected ticket and credential stay in view memory. Core retains ticket and validation state. |
| Testing | Vitest and Testing Library, producer contract tests, browser through nginx and a registered validator |
| Target | Existing passenger web on mobile and desktop, including keyboard use |
| Performance | SC-004 measures opening a QR within 10 seconds from a loaded wallet under healthy demo conditions. |
| Scope | Read-only presentation. 007 owns signing, eligibility and validation. |

## Constitution Check

| Principle | Before design | After design |
| --- | --- | --- |
| I. Independent deployment | Passenger web continues through the documented core interface. | The UI handles producer outage and requires no new deployment or database. |
| II. Traceability | FR-03, FR-04, FR-23/24/26/27, FR-42/43/46 and NFR-03 apply. | The quickstart maps acceptance to SC-001 through SC-005 and requires revision-specific evidence. |
| III. Contract first | The 006 contract assigns QR retrieval to 007. | Producer contract and ownership tests gate consumer integration. |
| IV. Failure-aware correctness | A credential request can time out or complete after selection/session changes. | Selection-scoped cancellation, explicit retry, stale-result tests and scan concurrency evidence are planned. |
| V. Verified AI-assisted delivery | Plan and actual checks are recorded in the evidence log. | Runtime evidence and independent review remain acceptance gates. |

## Project Structure

- [Research and decisions](research.md)
- [Data model](data-model.md)
- [Consumer contract](contracts/ticket-qr.md)
- [Validation quickstart](quickstart.md)

Use `web/src/pages/TicketPage.tsx` for wallet integration and
`TicketPage.test.tsx` for purchase and presentation regressions. Use the existing
`AccountPage` role and session flow, request helpers under `web/src/api/`, and
shared error UI where they satisfy the contract. Keep producer implementation
and validator changes in their 007 scope.

## Implementation Sequence

1. Reconcile onto current `develop` containing purchase and wallet. Use the 007 producer and validator already merged to remote develop. Record
   the integrated revision and check it against the consumer contract.
2. Add the ticket action and selection-scoped request. Clear the previous
   credential immediately on selection, navigation or session changes. Map
   temporary failures, session loss and ineligibility to accessible feedback.
3. Render the credential using the producer representation. Verify that a
   decoded rendered code reaches the validator unchanged. Cover paging, owner
   isolation, stale responses, retry and purchase regression.
4. Execute the quickstart with real demo services. Record source and image
   revisions, test outcomes and independent review before marking 009b Built.

