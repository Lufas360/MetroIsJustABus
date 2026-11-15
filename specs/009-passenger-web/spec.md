# Feature Specification: Passenger Web App (009)

**Feature Branch**: `009-passenger-web`

**Created**: 2026-11-08

**Status**: Draft

## First increment: line and stop browsing (009a, proposed 2026-11-12)

This increment refines project requirements FR-01 and FR-01.3. It is a draft for the
009 spec/plan review gates in `docs/team-plan.md`, not an approved team decision.
The broader stories below remain future scope; this increment does not complete 009a.

As a passenger, without signing in, I can list the network lines, select a line,
choose one of its variants and see that variant's stops in travel order.

Acceptance criteria:

1. Load lines from `GET /api/v1/lines`, showing their code and name. Do not hardcode
   the five lines or their stops in the UI. Show a color marker using each line's
   API-provided `color`, consistently wherever that line is represented, including
   future map layers. Keep code and name visible so color is not the only identifier.
   Do not invent replacement colors to force uniqueness; the network API owns the palette.
2. Selecting a line loads `GET /api/v1/lines/{id}`. Display its variants separately,
   with direction and origin/destination stop names; never merge stops from different
   variants. Let the passenger choose a variant. Show its stops by `position`.
3. Distinguish loading, an empty line list, no variants, and a variant with no stops.
   On initial load no line is selected; select the first returned variant when a line
   detail is loaded and reset that selection when switching lines.
4. A failed request displays an error and a retry action. A `503` must never appear
   as an empty network; a `404` on detail explains that the selected line was not found.
5. Switching from line A to B clears A's detail immediately. A delayed response or
   failure for A cannot replace B's detail or error state. Leaving the page must not
   apply a pending response to an unmounted component.
6. Fetch `GET /api/v1/network/sources` and display the returned attributions (README
   and NET-022). Failure to load them is visible and retryable independently of lines.
7. Selection controls work with a keyboard, have visible labels, and expose loading
   and error messages accessibly. No credentials are required for these public routes.

Validation: meaningful UI tests cover selection, variants, empty/error states,
retry and out-of-order responses; a real Compose walkthrough checks agreement with
the network API and visible attributions. Tests and the walkthrough remain unrun.

Later increments cover schedule browsing, route/stop map layers, real-time positions
and delays (004), authentication, purchases, QR and inbox. Existing map scaffolding
is not evidence that those requirements are complete.

**Input**: User description: Passenger web application (map, browsing, account, purchase, tickets, inbox)

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Map and Network Browsing (Priority: P1)
As a passenger, I want to view the Coimbra Metrobus network map with real-time bus positions, routes, stations, and schedule information, so that I can plan my journeys and track transport status.

**Why this priority**: Essential core functionality for passengers to visualize routes and live locations (FR-01, FR-15).

**Independent Test**: Can be fully tested by loading the web application map interface, verifying that lines and stops render correctly, and checking simulated bus pings.

**Acceptance Scenarios**:
1. **Given** the app is opened, **When** the user views the map, **Then** all 5 Metrobus lines and stations are displayed with correct coordinates.
2. **Given** live telemetry is flowing, **When** a bus position updates, **Then** its marker moves on the map and delays are correctly indicated.

---

### User Story 2 - Account, Purchase and QR Validation (Priority: P2)
As a passenger, I want to register/login securely, purchase single-ride tickets, and display my active QR codes, so that I can pay for travel and pass validator checks.

**Why this priority**: Enables the ticketing and monetization core of the service (FR-03, FR-17, FR-28, FR-42).

**Independent Test**: Tested by creating an account, authenticating via Bearer token, purchasing a single-ride ticket, and rendering the QR code.

**Acceptance Scenarios**:
1. **Given** unauthenticated user, **When** they submit valid credentials at sign-in, **Then** a session JWT is received and stored for subsequent authenticated requests.
2. **Given** authenticated user, **When** they purchase a single ride, **Then** the payment mock completes and a valid QR ticket is issued and displayed.

---

### User Story 3 - Notifications Inbox (Priority: P3)
As a passenger, I want to subscribe to lines, stations or trips and receive disruption alerts in my inbox, so that I stay informed about service changes.

**Why this priority**: Provides proactive communication to passengers regarding delays and disruptions (FR-32, FR-33).

**Independent Test**: Tested by subscribing to a line and verifying that published disruption events appear in the inbox.

**Acceptance Scenarios**:
1. **Given** subscribed passenger, **When** a disruption occurs on the subscribed line, **Then** a notification appears in the inbox.

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-01**: Passenger Web MUST render network lines, stops, and schedules sourced from `core-api` (FR-01.1, FR-01.2).
- **FR-02**: Passenger Web MUST display real-time bus positions and delay statuses via SSE / polling (FR-10, FR-15).
- **FR-03**: Passenger Web MUST allow users to register, sign in, and securely manage authentication sessions (FR-42).
- **FR-04**: Passenger Web MUST enable single-ride ticket purchases and display active QR codes for validation (FR-03, FR-28).
- **FR-05**: Passenger Web MUST provide a notifications inbox displaying disruption alerts for subscribed lines/stations (FR-32, FR-33).
