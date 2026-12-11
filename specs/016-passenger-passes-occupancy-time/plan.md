# Implementation Plan: Passenger Passes, Occupancy and Lisbon Time (009d)

**Branch** `016-passenger-passes-occupancy-time` (Spec Kit identifier) | **Date** 2026-12-09 | [Spec](spec.md)

## Summary

Extend the passenger checkout, wallet, live map and time presentation using the existing 006, 011 and 012 interfaces. Prepare a focused change against `develop`. The implementation worktree is `009d-occupancy-lisbon-integration`, based on `develop` at `cb945cb`.

## Technical Context

| Area | Plan |
| --- | --- |
| Language and dependencies | TypeScript, React, Vite, Node.js 22+, existing browser Intl support |
| Storage | Core owns purchases, tickets and renewals. Reuse account-scoped purchase recovery without persisting card data. |
| Integration | Versioned core HTTP and live stream via the existing passenger web proxy |
| Testing | Vitest and Testing Library for consumer and page behavior, browser and Compose for acceptance |
| Target and scope | Existing passenger web on desktop and mobile, covering passes, advisory live-trip occupancy and Lisbon time |
| Performance and constraints | Reuse the live feed without per-marker polling. Preserve existing outage and retry behavior and independent deployment. |

## Constitution Check

| Principle | Before design | After design |
| --- | --- | --- |
| I. Independent deployment | Preserve component boundaries. | Frontend consumes documented interfaces and starts independently. |
| II. Traceability | FR-03, FR-18, FR-22, FR-29, FR-30, FR-43, NFR-03 and NFR-11 apply. | Map SC-001 through SC-004 to the quickstart and record results at the candidate SHA. |
| III. Contract first | Reuse existing versioned producer contracts. | Record the producer contract and available test evidence on the candidate base. Require confirmed approval of the applicable passes interface before T004–T006. The current evidence and owners are listed in research.md. Verify consumer compatibility before behavior changes. Escalate contract mismatches to the owning feature before changing any shared interface. |
| IV. Failure-aware correctness | Cover duplicate actions, uncertain responses and data isolation. | Exercise duplicate purchase/cancel, timeout reconciliation, late responses, occupancy outage and recovery. Verify notification service outage and recovery with the README checks. |
| V. Verified delivery | Preserve evidence and independent review. | Run local quality gates and record actual results. Require independent human review before acceptance. |

No design exception identified. The 009d passes HTTP approval gate was satisfied on 2026-12-09. See research.md for the scoped consumer and producer approvals. Independent review and deployment acceptance gates remain in force.

## Project Structure

- [Research and decisions](research.md)
- [Data model](data-model.md)
- [Passenger consumer contract](contracts/passenger-web.md)
- [Validation quickstart](quickstart.md)

Use `web/src/pages/TicketPage.tsx` and the existing purchase client for passes. Use `web/src/api/types.ts`, `web/src/api/useVehicles.ts` and the live map components for occupancy. Audit schedule components, `JourneyPage.tsx`, `MapPage.tsx` and the wallet for Lisbon formatting; reuse existing formatters where they meet the criteria. Keep tests beside the relevant consumer and pages.

## Implementation Sequence

1. Confirm the current `develop` base and producer contracts. Review existing local passes, occupancy and Lisbon diffs selectively for reuse. Determine whether any needed changes depend on unmerged QR work; keep optional QR and inbox changes outside the increment.
2. Once passes contract approval is confirmed in T002, extend the existing catalog selection and account-scoped payment recovery for passes. Add wallet renewal presentation and authenticated cancellation with authoritative refresh.
3. Consume the optional occupancy field in live snapshots and trip updates. Verify fallback and dated-trip isolation. Verify the standalone response with producer tests or real Compose API evidence. Validate the frontend through the normal live feed and map. Coordinate shared DTO edits at file level when isolating the passes commit.
4. Close Lisbon formatting gaps and regression-test both clock transitions and service dates. Run all acceptance and review gates against the final revision before updating the team plan.

## US1 implementation and verification

- T003 extends the existing TicketPage fixtures before feature changes. Cover all six US1 scenarios, including a late response from an obsolete account and a successful cancellation whose response or wallet refresh is lost.
- T004–T005 consume the approved catalog and wallet projections and add the selected fare to the existing account-scoped purchase intent. Preserve recovery of stored single-ride intents. Reuse the current order lookup and retry path.
- T006 uses the authenticated cancellation route and reloads the wallet to reconcile uncertain outcomes. Verify both cancellation branches against SC-002 and preserve the server-confirmed validity in Lisbon time.
- T007 runs the page suite, existing producer tests and real Compose acceptance from quickstart.md. Record SC-001 and SC-002 separately. For a US1-only commit, select the ticket-page changes, any US1-only shared type hunks and corresponding evidence. Leave T017–T018 for the combined revision and independent review.
