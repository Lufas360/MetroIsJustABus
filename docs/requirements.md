# Requirements

Source: `Automated_Software_Development_Project_Complete.v1.0.pdf`, version 1.0
("Brief p.N"), plus team decisions recorded below ("D-NN").
No domain requirements are implemented by the health scaffold.

## Brief-level requirements

| ID | Requirement | Source | Proposed verification |
| --- | --- | --- | --- |
| FR-01 | Consult lines, ordered stops, schedules and planned trips | Brief p.7 | Passenger browsing acceptance test |
| FR-02 | Reflect delays, cancellations and diversions in passenger information | Brief p.7 | Disruption API/UI integration |
| FR-03 | Acquire tickets and consult account tickets | Brief p.7 | Purchase retries and account authorization |
| FR-04 | Determine ticket validity and record successful validations | Brief p.7 | Validity boundaries, duplicate/concurrent requests |
| FR-05 | Monitor trip occupancy and available capacity | Brief p.7 | Occupancy derivation and visibility tests |
| FR-06 | Manage accounts, subscriptions and notification preferences | Brief p.7 | Preference and authorization tests |
| FR-07 | Notify affected subscribers when relevant information changes | Brief p.7 | Cross-service event and delivery test |
| FR-08 | Let operational staff maintain network, schedule, ticket and disruption data | Brief p.7 | Operator permissions and change propagation |
| NFR-01 | Independent core/supporting components and passenger web application | Brief p.8 | Independent deployment and interface tests |
| NFR-02 | Synchronous and asynchronous communication with explicit contracts | Brief p.8-9 | API/event contract tests |
| NFR-03 | Handle timeouts, outages, retries, duplicates and cross-component consistency | Brief p.8-9 | Crash/recovery, idempotency and isolation tests |
| NFR-04 | Unit, integration, end-to-end, static analysis and failure tests | Brief p.9 | Pipeline evidence |
| NFR-05 | Versioned artifacts, gates and deployment traceability | Brief p.9 | SHA -> artifact -> deployed version |
| NFR-06 | Separate dev/prod environments; self-hosted runner in development | Brief p.9 | Infrastructure review and live deployment |
| NFR-07 | Reproducible containers/configuration, secrets, persistence, monitoring and recovery | Brief p.10 | Reprovisioning and rollback exercise |
| PROC-01 | AI throughout SDLC, independently validated with human intervention evidence | Brief p.1-6, 10 | Evidence log linked to tasks and reviews |

## Refined requirements

### Network and map (refines FR-01)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-01.1 | Model the real Coimbra Metrobus (Sistema de Mobilidade do Mondego): lines Suburbano 1/2 and Urbano 1/2/3 with their stations | D-10 | Seed data review against official sources |
| FR-01.2 | Store each line's route shape (polyline) and stop coordinates | D-10 | Map renders shapes; data validation test |
| FR-01.3 | Passenger web shows an interactive map of the real network with lines, stations and live buses | D-10 | E2E/UI test |
| FR-01.4 | Schedules vary by day type (weekday/weekend); timetables may be simplified to regular headways | Brief p.7, D-10 | Schedule query tests |

### Bus telemetry (refines FR-02, FR-05)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-09 | Buses report position (vehicle, trip, lat/lon, timestamp, sequence no.) every ~5 s | D-01 | Contract test |
| FR-10 | Buses report stop arrival/departure with actual time; system derives delay vs schedule | D-01 | Delay calculation unit tests |
| FR-11 | Buses report boarded/alighted counts per stop; occupancy is derived from these | D-06 | Occupancy derivation tests |
| FR-12 | Telemetry deduplicated by (vehicle, sequence); late out-of-order positions ignored | NFR-03 | Duplicate/reorder tests |
| FR-13 | A bus silent for > 30 s is shown as "position unknown" | NFR-03 | Timeout test |
| FR-14 | Delay > 5 min automatically creates a disruption; operators can edit, dismiss or extend it, and operator changes override telemetry | D-07 | Integration test incl. override precedence |
| FR-15 | Passenger web receives live positions, delays and occupancy in real time (SSE/WebSocket) | D-01 | E2E test |
| FR-16 | Bus simulator drives buses along real route shapes per schedule and exposes a control API to inject delay, breakdown, offline and duplicate messages | D-01, D-10 | Used by failure-scenario tests and demo |
| FR-17 | Each bus authenticates with a per-device API key | D-11 | Auth tests |

### Tickets, payment and validation (refines FR-03, FR-04)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-18 | Ticket types: single ride (valid 60 min from first validation, transfers allowed), 3-day pass, auto-renewing monthly pass | D-02 | Validity boundary tests |
| FR-19 | Purchase flow: order PENDING -> payment -> PAID -> ticket ISSUED, using an idempotency key end to end | D-04 | Retry/timeout tests: never double charge or double issue |
| FR-20 | Mock payment service with test cards producing approve, decline, timeout and slow response | D-04 | Contract and failure tests |
| FR-21 | Payment approved but ticket not issued is reconciled automatically | NFR-03 | Crash-between-steps test |
| FR-22 | Monthly pass auto-renews via the mock payment; on failure retry up to 3 times over 3 days, pass stays valid during grace, then expires; user is notified; user can cancel renewal | D-03 | Scheduled job tests with failing cards |
| FR-23 | Ticket QR code contains a signed token (ticket id + issued_at + signature); unsigned/tampered tokens rejected | D-05 | Tamper tests |
| FR-24 | Validator app (web page, camera QR scan) registered to a bus, authenticated with a device API key | D-05, D-11 | E2E test |
| FR-25 | Validation is online-only; when the backend is unreachable the validator shows "cannot validate" and retries with the same idempotency key | D-09 | Outage test |
| FR-26 | Rescanning the same ticket on the same bus within 2 min is the same validation, not a new journey | NFR-03 | Duplicate test |
| FR-27 | Concurrent validations of the same unused single ride: exactly one succeeds | NFR-03 | Concurrency test |
| FR-28 | Validator shows accept/reject with a reason (expired, used, invalid, unknown) | Brief p.7 | UI test |

### Occupancy (refines FR-05)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-29 | Staff see exact occupancy and capacity per trip; passengers see a coarse level (low/medium/full) | D-06 | Role-based view tests |
| FR-30 | Capacity is advisory: validations are never refused for being full | D-06 | Test |
| FR-31 | Staff can compare validations with boarding counts per trip (fare-evasion indicator) | D-06 | Report test |

### Notifications (refines FR-06, FR-07)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-32 | Passengers subscribe to lines, stations or trips | Brief p.7 | Subscription tests |
| FR-33 | Notifications are in-app only: real-time delivery plus a persisted inbox/history | D-08 | E2E test |
| FR-34 | Triggers: disruptions (auto or manual) affecting a subscription, renewal success/failure, pass expiry | D-03, D-07 | Event -> notification tests |
| FR-35 | Each event produces at most one notification per user (idempotent consumer) | Brief p.8 | Redelivery test |

### Operational staff / admin (refines FR-08)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-36 | Create/edit/delete lines, stations, shapes, schedules and trips | Brief p.7 | Admin acceptance tests |
| FR-37 | Create/edit/close disruptions (line, stop, trip, period); view auto-created ones | Brief p.7, D-07 | Admin tests |
| FR-38 | Manage ticket types and prices; look up tickets; void tickets | Brief p.7 | Admin tests |
| FR-39 | Live fleet map, delays, occupancy dashboard, validation history and statistics | Brief p.7 | UI tests |
| FR-40 | Register buses and validators; issue and revoke device API keys | D-11 | Auth tests |
| FR-41 | Append-only audit log of staff changes (who, what, when, before/after values) and security events (logins, failed logins, device key issue/revoke), written in the same transaction as the change | Brief p.7-8, D-13 | Audit tests incl. rollback leaves no entry |
| FR-44 | Schedule edits overwrite the current schedule (no versions); every stop event and delay stores the scheduled time it was compared with, so past delays stay correct | D-13 | Delay history survives schedule edit |
| FR-45 | Operational history is kept permanently: stop events, delays, passenger counts, disruptions, validations; raw position pings only in the telemetry stream (~1 day) | D-13, A-04 | Persistence and retention tests |
| FR-46 | Admins have an audit log page with filters (who, what, when); operators see operational history; passengers see only their own tickets, validations and notifications | D-13 | Role-based view tests |

### Accounts and security (refines FR-06)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-42 | Email + password accounts (hashed passwords, session/JWT); passengers self-register; staff accounts created by an admin | D-11 | Auth tests |
| FR-43 | Roles: passenger, operator, admin, device (bus, validator); every endpoint enforces its role | D-11 | Authorization tests |

### Architecture (refines NFR-01, NFR-02)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| NFR-08 | Components: `passenger-web` (passenger + admin + validator pages), `core-api`, `notifications`, `telemetry-gateway`, `bus-simulator`, `payment-mock`, plus PostgreSQL and NATS | D-12 | Independent deployment tests |
| NFR-09 | Async events use NATS JetStream; core domain events go through a transactional outbox; telemetry publishes directly to NATS | D-04 | Lost-event and redelivery tests |
| NFR-10 | Notification, telemetry or payment outage does not stop browsing schedules or validating already-issued tickets | Brief p.8 | Component-down tests |
| NFR-11 | All times stored in UTC and shown in Europe/Lisbon; no accelerated simulation clock | A-02 | Timezone boundary tests |

## Decisions log (2026-10-16, team)

| ID | Decision | Affects |
| --- | --- | --- |
| D-01 | Add simulated bus telemetry (simulator + gateway) for live position, delays and status | FR-09..17 |
| D-02 | Ticket types: single ride, 3-day pass, monthly pass | FR-18 |
| D-03 | Monthly pass auto-renews; failed renewal retries 3x over 3 days with grace | FR-22, FR-34 |
| D-04 | Virtual payment via separate mock service; NATS JetStream + transactional outbox | FR-19..21, NFR-09 |
| D-05 | Tickets as signed QR tokens read by a separate validator app | FR-23, FR-24 |
| D-06 | Occupancy from bus counters; visible to staff (exact) and passengers (coarse); advisory only | FR-11, FR-29..31 |
| D-07 | Delays > 5 min auto-create disruptions; operators can override | FR-14 |
| D-08 | Notifications in-app only | FR-33 |
| D-09 | Validators online-only | FR-25 |
| D-10 | Real Coimbra Metrobus network: all 5 lines, real shapes, accurate map | FR-01.x, FR-16 |
| D-11 | Email + password auth; device API keys for buses and validators | FR-17, FR-24, FR-40, FR-42, FR-43 |
| D-12 | Admin and validator served by the web app; five backend services | NFR-08 |
| D-13 | History: schedules overwritten with audit log; operational events kept permanently, raw pings short-lived; audit covers staff and security events; admin audit page, passengers see own history | FR-41, FR-44..46 |

## Assumptions

- A-01: Network data is a snapshot of a stated date; the real network is still
  changing (city-centre section opened September 2026).
- A-02: Single timezone (Europe/Lisbon). Seeded demo schedules are dense enough to
  show moving buses within a 10-minute demo.
- A-03: Prices are illustrative, not the operator's real fares. Intermodal MOVE-C
  tickets are out of scope.
- A-04: Losing an individual GPS ping is acceptable; losing a domain event is not.
- A-05: Business history is never deleted during the project. A real-world retention
  and data-protection policy is out of scope and only documented.

## Scope

- MVP: network + map, telemetry with delays, single ride purchase, QR validation,
  delay notification, basic admin.
- Then: 3-day and monthly passes, auto-renewal, occupancy dashboards, audit log and history views.
- Stretch: rotating QR tokens (anti-screenshot), refunds, fare-evasion report (FR-31).

## Open questions

- Data source for stations, shapes and timetables: official GTFS feed if available,
  otherwise OpenStreetMap + official timetable PDFs. Owner: TBD.
- Bus capacity per vehicle type, and the thresholds for low/medium/full.
- Ticket prices.
- Which latency/availability/load targets should tests enforce?
- Does NATS + outbox satisfy the teaching staff's expected async boundary? Confirm in class.
- Which hosting resources and runner facilities are available to the team?

Record each new answer with its source, date, owner, and affected requirement IDs.
