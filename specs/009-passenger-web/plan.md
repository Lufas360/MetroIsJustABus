# Implementation Plan: Passenger Web App (009)

**Branch**: `009-passenger-web` | **Date**: 2026-11-08 | **Spec**: `specs/009-passenger-web/spec.md`

**Input**: Feature specification from `/specs/009-passenger-web/spec.md`

## First increment plan (draft, 2026-11-12)

Prepare only line/variant/stop browsing described in the spec's first increment.
Contracts consumed unchanged: `../001-network-and-schedules/contracts/http-api.md`,
`crates/contracts/src/api.rs` (`LineSummary`) and `crates/contracts/src/network.rs`
(`LineDetail`, `Variant`, `VariantStop`, `SourcesAnswer`). ADR 0002 keeps the React
app separately deployable and HTTP calls behind the existing `/api` proxy.

Proposed implementation:

- Extend `web/src/api/types.ts` with the consumed network DTOs and `client.ts` with
  line detail and sources calls. Encode path ids; preserve status/error information.
- Add a `NetworkPage.tsx` at `/network` and a navigation link in `App.tsx`. Keep the
  current map route available; no new runtime dependencies are needed for browsing.
- Keep line-list, detail and attribution loading/error/retry state independent. Derive
  the selected variant from the selected line detail. Use request cancellation or a
  request-generation guard to discard obsolete responses, including obsolete errors.
- Render semantic lists, labelled selection controls and an ordered stop list. Set
  line color markers from the API's `color` field, retaining visible code and name;
  reuse that palette for future map layers rather than defining a separate palette.
  Resolve origin/destination names using that variant's stops. Show direction and variant id
  to distinguish variants even when endpoints match.
- Add component tests with controlled HTTP responses for the actual interactions,
  including A/B response reordering. Check installed testing tools before choosing a
  DOM harness; the current package declares Vitest, but not React Testing Library.

Dependencies and review: 001 contracts and implementation are merged (#41/#42), and
U1 is ticked by #47. The team tracker still leaves 001 Plan unticked; reference the
merged contract review when resolving that inconsistency, without inferring approval.
009 Spec and Plan review remain pending. Static browsing uses no 004 telemetry
contract; complete 009a still requires 004 Plan. Obtain review of this bounded scope
through the existing team workflow before implementing it.

Validation to perform after implementation: web lint, typecheck, tests and build;
README-required workspace formatting, Clippy, Rust unit/doc tests, process integration
tests and relevant Compose smoke/browser checks. Record actual results and blockers
in the evidence log. Preparing these documents does not verify runtime behavior.

The broad technical context below is the earlier whole-feature draft. Its storage,
authentication and performance choices are proposals for later review and are not
decisions made for this public browsing increment.

## Summary

Deliver the complete passenger web application (React, TypeScript, Vite, MapLibre GL) covering map browsing, live bus telemetry, user accounts and authentication (consuming feature 002 contracts), single-ride ticket purchasing, QR code display, and notification inbox.

## Technical Context

**Language/Version**: TypeScript 5+ / JavaScript ESNext

**Primary Dependencies**: React, Vite, MapLibre GL (or Leaflet), React Router

**Storage**: Browser `localStorage` for session JWT and user preferences

**Testing**: Vitest, React Testing Library, ESLint

**Target Platform**: Modern web browsers (Chrome, Firefox, Safari, Edge)

**Project Type**: Single-page web application (`web/`)

**Performance Goals**: Sub-200ms UI interaction response, smooth 60fps map rendering

**Constraints**: Comply with NFR-04 (failure handling) and consume versioned REST APIs without direct database access (Constitution I).

## Project Structure

### Documentation (this feature)

```text
specs/009-passenger-web/
├── spec.md              # Feature specification
└── plan.md              # This implementation plan
```

### Source Code (`web/src/`)

```text
web/src/
├── App.tsx
├── main.tsx
├── styles.css
├── api/
│   ├── client.ts        # API client with Bearer token injection
│   └── types.ts         # TypeScript contracts matching backend contracts
├── components/          # Reusable UI components (Navbar, Map, TicketCard, etc.)
└── pages/
    ├── MapPage.tsx      # Live map, routes, and vehicle tracking
    ├── AuthPage.tsx     # Sign-in and registration
    ├── TicketsPage.tsx  # Ticket purchase and QR code display
    └── InboxPage.tsx    # Notifications and subscriptions
```
