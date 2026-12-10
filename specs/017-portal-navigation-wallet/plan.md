# Implementation Plan: Portal Navigation, Wallet and Inbox

**Feature branch** `017-portal-navigation-wallet` · **Updated** 2026-12-10 · [Specification](spec.md)

## Summary

Verify the checkout, wallet, inbox, subscriptions and validator navigation already present on `develop` after PR #154. The wallet offers the 100 most recently issued tickets. Staff open the validator inside the operations panel, and registered devices retain their direct entry. Add coverage or fix behavior where the acceptance scenarios expose a gap.

## Technical Context

| Area | Plan |
| --- | --- |
| Stack | React, TypeScript, React Router and Vite |
| Data | Existing account-scoped purchase recovery and authenticated list of up to 100 tickets, persisted inbox read state and subscriptions |
| Integration | Consumer-only changes using the established 002, 006, 007, 008 and 011 contracts |
| Testing | Vitest and Testing Library for routing, authorization and recovery; browser and disposable Compose for acceptance |
| Constraints | Resolve deep links within the wallet response before rendering pages. Keep the inbox provider active across both notification routes. Reuse the validator flow at `/admin/validator` and `/validator`, with device credentials required for submission from either. |
| Baseline | `develop` at `a5fe36fd28ca497939af725162fa5cdf90fdbc80` includes PR #154 and the three navigation flows. Confirm the current base before running acceptance. |

## Constitution Check

| Principle | Design result |
| --- | --- |
| Independent deployment | The portal stays independently deployable and uses the existing HTTP and SSE boundaries. |
| Traceability | FR-03, FR-22, FR-24, FR-28, FR-32, FR-33, FR-43 and NFR-03 map to SC-001 through SC-003. |
| Contract first | Use the published 006 limit and issued-ticket identity, 007 device authorization, and 008 read-state and subscription contracts. The route design uses these interfaces as published. Reuse producer tests and add missing consumer boundary coverage. |
| Failure-aware correctness | Exercise duplicate purchase recovery, confirmed read state, request failure, late session responses and notification service outage and recovery. |
| Evidence and review | Run the README gates and record the actual candidate, failed or blocked checks, and independent review. |

Phase 1 design satisfies the five principles above. Acceptance and independent review are pending on the candidate used for validation.

## Project Structure

- [Research and decisions](research.md)
- [Data model](data-model.md)
- [Portal route contract](contracts/portal-routes.md)
- [Validation quickstart](quickstart.md)

The existing route and component entry points are `web/src/App.tsx`, `web/src/pages/TicketPage.tsx`, `web/src/pages/InboxPage.tsx`, `web/src/api/InboxProvider.tsx`, `web/src/admin/AdminPage.tsx` and `web/src/validator/ValidatorPage.tsx`. Keep the existing component organization unless needed to address a proved acceptance gap.

## Implementation Sequence

1. Confirm a `develop` base carrying PR #154 and record the producer revisions. Compare the observed routes and guards against the route contract before scheduling changes.
2. Verify checkout recovery and issued-ticket links against the authenticated wallet. Exercise the boundary between the 100th and 101st newest tickets, foreign and missing selections, and pass renewal actions.
3. Verify the default **Por ler** view, confirmed read state, subscription navigation and recovery across an account change or notification outage.
4. Verify that staff stay inside `/admin/validator` and that the registered device can use `/validator` directly. Exercise both entry points without device credentials and confirm zero successful validations.
5. Run SC-001 through SC-003 and the final quality checks. Record the results against the candidate SHA and obtain independent review. Keep any follow-up changes focused on proven gaps.

The plan covers the three navigation and organization changes in spec.md. Password visibility is tracked separately.
