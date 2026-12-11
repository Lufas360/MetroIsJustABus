# Implementation plan — Passenger journey alerts and ticket validation history

**Feature** `018-passenger-journey-and-validation` · [Specification](spec.md)

## Summary

Implement two independent consumer integrations using the published 005 and 007 contracts. The 017 acceptance and review remain tracked on its own branch.

## Technical context

React, TypeScript, Vite and React Router in `web/`, with Vitest, browser and Compose checks. Use current `develop` carrying the producer changes and the integrated QR. Reuse the existing account guards, date utilities, request handling and route structure.

## Constitution check

The design preserves independent deployability and uses the existing versioned HTTP interfaces. Each story cites its requirement and includes consumer, producer and recovery checks. Record actual results, blocked checks and independent review in the evidence log. Verify the current producer revisions before implementing and repeat these gates on the final candidate.

## Implementation sequence

1. Confirm producer revisions and existing consumers. Run contract baselines and add the scoped regression cases before changing behavior.
2. Integrate public disruptions into `web/src/pages/NetworkPage.tsx` and `web/src/pages/JourneyPage.tsx`, sharing scope matching with any affected departure view. Resolve candidates against service date, times and stop membership before displaying them. Retain the existing delay feed.
3. Add validation history to the selected ticket in `web/src/pages/TicketPage.tsx`. Reuse the passenger session and keep the existing QR and renewal controls. Page the existing endpoint and handle stale responses without sharing private data.
4. Run both scenarios independently, then the combined README gates and independent review. Use focused commits for each verified integration.

## Design artifacts

- [Research](research.md)
- [Data model](data-model.md)
- [Consumer contracts](contracts/passenger-integrations.md)
- [Validation quickstart](quickstart.md)
