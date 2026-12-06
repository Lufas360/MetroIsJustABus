# Requirements

Source: `Automated_Software_Development_Project_Complete.v1.0.pdf`, version 1.0
("Brief p.N"), plus team decisions recorded below ("D-NN").
No domain requirements are fully implemented yet; routes not yet implemented return
`501` naming the requirement that will implement them.

## Brief-level requirements

| ID | Requirement | Source | Proposed verification |
| --- | --- | --- | --- |
| FR-01 | MetroIsJustABus shall allow passengers to consult lines, their ordered stops, schedules and planned trips. | Brief p.7 | Passenger browsing acceptance test |
| FR-02 | MetroIsJustABus shall reflect delays, cancellations and diversions in the information shown to passengers. | Brief p.7 | Disruption API/UI integration |
| FR-03 | MetroIsJustABus shall allow passengers to acquire tickets and consult the tickets associated with their account. | Brief p.7 | Purchase retries and account authorization |
| FR-04 | MetroIsJustABus shall determine whether a ticket is valid for the attempted use and record each successful validation. | Brief p.7 | Validity boundaries, duplicate/concurrent requests |
| FR-05 | MetroIsJustABus shall monitor the occupancy and available capacity of scheduled trips. | Brief p.7 | Occupancy derivation and visibility tests |
| FR-06 | MetroIsJustABus shall allow passengers to manage their accounts, subscriptions and notification preferences. | Brief p.7 | Preference and authorization tests |
| FR-07 | MetroIsJustABus shall notify affected subscribers when relevant information changes. | Brief p.7 | Cross-service event and delivery test |
| FR-08 | MetroIsJustABus shall allow operational staff to maintain network, schedule, ticket and disruption data. | Brief p.7 | Operator permissions and change propagation |
| NFR-01 | MetroIsJustABus shall consist of an independently deployable core backend, supporting components and a passenger web application. | Brief p.8 | Independent deployment and interface tests |
| NFR-02 | MetroIsJustABus shall communicate between components synchronously and asynchronously through explicitly defined contracts. | Brief p.8-9 | API/event contract tests |
| NFR-03 | MetroIsJustABus shall handle timeouts, outages, retries and duplicate messages while keeping data consistent across components. | Brief p.8-9 | Crash/recovery, idempotency and isolation tests |
| NFR-04 | MetroIsJustABus shall be verified by automated unit, integration, end-to-end, static-analysis and failure tests. | Brief p.9 | Pipeline evidence |
| NFR-05 | MetroIsJustABus shall be delivered as versioned artifacts through validation gates, traceable from source version to deployed version. | Brief p.9 | SHA -> artifact -> deployed version |
| NFR-06 | MetroIsJustABus shall run in separate development and production environments, with a self-hosted CI/CD runner in development. | Brief p.9 | Infrastructure review and live deployment |
| NFR-07 | MetroIsJustABus shall use reproducible containers and configuration, with managed secrets, persistent data, monitoring and recovery from failed deployments. | Brief p.10 | Reprovisioning and rollback exercise |
| PROC-01 | MetroIsJustABus shall be developed with LLMs and AI agents throughout the lifecycle, with their output independently validated and human intervention recorded as evidence. | Brief p.1-6, 10 | Evidence log linked to tasks and reviews |

## Refined requirements

### Network and map (refines FR-01)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-01.1 | MetroIsJustABus shall model the real Coimbra Metrobus (Sistema de Mobilidade do Mondego): lines Suburbano 1/2 and Urbano 1/2/3 and their stations. | D-10 | Seed data review against official sources |
| FR-01.2 | MetroIsJustABus shall store each line's route shape (polyline) and the coordinates of each stop. | D-10 | Map renders shapes; data validation test |
| FR-01.3 | MetroIsJustABus shall show passengers an interactive map of the real network with lines, stations and live buses. | D-10 | E2E/UI test |
| FR-01.4 | MetroIsJustABus shall support schedules that vary by day type (weekday/weekend); timetables may be simplified to regular headways. | Brief p.7, D-10 | Schedule query tests |
| FR-01.5 | MetroIsJustABus shall take stop coordinates and route shapes from OpenStreetMap, and stop order and timetables from the Metro Mondego NeTEx dataset verified against the official operator PDFs, derive a denser demo timetable labelled as derived, and record the source, snapshot date and licence of the data. | D-15 | Seed data review; source record present |

### Bus telemetry (refines FR-02, FR-05)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-09 | MetroIsJustABus shall receive a position report (vehicle, trip, lat/lon, timestamp, sequence number) from each bus about every 5 s. | D-01 | Contract test |
| FR-10 | MetroIsJustABus shall receive stop arrival and departure times from buses and derive each trip's delay against the schedule. | D-01 | Delay calculation unit tests |
| FR-11 | MetroIsJustABus shall derive occupancy only from the boarded/alighted counts reported by each bus's door sensors at each stop. | D-06, D-14 | Occupancy derivation tests |
| FR-12 | MetroIsJustABus shall deduplicate telemetry by (vehicle, sequence) and ignore out-of-order positions that arrive late. | NFR-03 | Duplicate/reorder tests |
| FR-13 | MetroIsJustABus shall show a bus as "position unknown" when it has not reported for more than 30 s. | NFR-03 | Timeout test |
| FR-14 | MetroIsJustABus shall automatically create a disruption when a delay exceeds 5 min, and let operators edit, dismiss or extend it, with operator changes taking precedence over telemetry. | D-07 | Integration test incl. override precedence |
| FR-15 | MetroIsJustABus shall push live positions, delays and occupancy to the passenger web application in real time (SSE/WebSocket). | D-01 | E2E test |
| FR-16 | MetroIsJustABus shall include a bus simulator that drives buses along real route shapes per schedule and exposes a control API to inject delays, breakdowns, offline periods and duplicate messages. | D-01, D-10 | Used by failure-scenario tests and demo |
| FR-17 | MetroIsJustABus shall authenticate each bus with a per-device API key. | D-11 | Auth tests |

### Tickets, payment and validation (refines FR-03, FR-04)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-18 | MetroIsJustABus shall offer three ticket types: single ride (valid 60 min from first validation, transfers allowed, EUR 1.50), 3-day pass (EUR 6.00) and auto-renewing monthly pass (EUR 30.00), with prices stored in cents, one flat price per type and no discounts. | D-02, D-17 | Validity boundary tests |
| FR-19 | MetroIsJustABus shall process purchases as order PENDING -> payment -> PAID -> ticket ISSUED, using one idempotency key end to end. | D-04 | Retry/timeout tests: never double charge or double issue |
| FR-20 | MetroIsJustABus shall include a mock payment service whose test cards produce approval, decline, timeout and slow response. | D-04 | Contract and failure tests |
| FR-21 | MetroIsJustABus shall automatically reconcile payments that were approved but did not result in an issued ticket. | NFR-03 | Crash-between-steps test |
| FR-22 | MetroIsJustABus shall auto-renew monthly passes through the mock payment, retrying a failed renewal up to 3 times over 3 days while the pass stays valid and then expiring it, notifying the passenger and allowing renewal to be cancelled. | D-03 | Scheduled job tests with failing cards |
| FR-23 | MetroIsJustABus shall encode each ticket as a QR code holding a signed token (ticket id, issued_at, signature) and reject unsigned or tampered tokens. | D-05 | Tamper tests |
| FR-24 | MetroIsJustABus shall provide a validator web application that scans QR codes with a camera, is registered to a bus and authenticates with a device API key. | D-05, D-11 | E2E test |
| FR-25 | MetroIsJustABus shall validate tickets online only; when the backend is unreachable, the validator shows "cannot validate" and retries with the same idempotency key. | D-09 | Outage test |
| FR-26 | MetroIsJustABus shall treat a rescan of the same ticket on the same bus within 2 min as the same validation, not a new journey. | NFR-03 | Duplicate test |
| FR-27 | MetroIsJustABus shall accept exactly one of several concurrent validations of the same unused single ride. | NFR-03 | Concurrency test |
| FR-28 | MetroIsJustABus shall show on the validator whether a ticket is accepted or rejected, with the reason (expired, used, invalid, unknown). | Brief p.7 | UI test |

### Occupancy (refines FR-05)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-29 | MetroIsJustABus shall show staff the exact occupancy and capacity of each trip, and passengers a coarse level: low below 40% of capacity, medium 40% to 80%, full above 80%, computed from the count clamped to 0..capacity. | D-06, D-16 | Role-based view and threshold boundary tests |
| FR-30 | MetroIsJustABus shall keep ticketing and occupancy independent: a validation never changes occupancy, and occupancy or capacity never causes a validation to be refused. | D-06, D-14 | Validation leaves occupancy unchanged; full bus still validates |
| FR-31 | MetroIsJustABus shall give staff a read-only report comparing validations with door-sensor boarding counts per trip as a fare-evasion indicator. | D-06, D-14 | Report test; report changes neither value |
| FR-47 | MetroIsJustABus shall store a configurable passenger capacity per bus (default 136, of which 54 seated; manufacturer figure, not a verified legal limit) and flag to staff any reported count outside 0..capacity as a sensor anomaly. | D-16 | Capacity configuration and anomaly tests |

### Notifications (refines FR-06, FR-07)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-32 | MetroIsJustABus shall allow passengers to subscribe to lines, stations and trips. | Brief p.7 | Subscription tests |
| FR-33 | MetroIsJustABus shall deliver notifications in-app only, in real time, and keep them in a persisted inbox. | D-08 | E2E test |
| FR-34 | MetroIsJustABus shall notify passengers of disruptions (automatic or manual) affecting their subscriptions, of renewal success or failure, and of pass expiry. | D-03, D-07 | Event -> notification tests |
| FR-35 | MetroIsJustABus shall produce at most one notification per user for each event. | Brief p.8 | Redelivery test |

### Operational staff / admin (refines FR-08)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-36 | MetroIsJustABus shall allow staff to create, edit and delete lines, stations, shapes, schedules and trips. | Brief p.7 | Admin acceptance tests |
| FR-37 | MetroIsJustABus shall allow staff to create, edit and close disruptions affecting lines, stops, trips or periods, and to view automatically created ones. | Brief p.7, D-07 | Admin tests |
| FR-38 | MetroIsJustABus shall allow staff to manage ticket types and prices, look up tickets and void them. | Brief p.7 | Admin tests |
| FR-39 | MetroIsJustABus shall provide staff with a live fleet map, delays, an occupancy dashboard, and validation history and statistics. | Brief p.7 | UI tests |
| FR-40 | MetroIsJustABus shall allow administrators to register buses and validators and to issue and revoke their device API keys. | D-11 | Auth tests |
| FR-41 | MetroIsJustABus shall keep an append-only audit log of staff changes (who, what, when, before/after values) and security events (logins, failed logins, device key issue/revoke), written in the same transaction as the change. | Brief p.7-8, D-13 | Audit tests incl. rollback leaves no entry |
| FR-44 | MetroIsJustABus shall overwrite schedules on edit (no versions) and store with every stop event and delay the scheduled time it was compared with, so past delays stay correct. | D-13 | Delay history survives schedule edit |
| FR-45 | MetroIsJustABus shall keep operational history permanently (stop events, delays, passenger counts, disruptions, validations) and keep raw position pings only in the telemetry stream (about 1 day). | D-13, A-04 | Persistence and retention tests |
| FR-46 | MetroIsJustABus shall give administrators a filterable audit log page (who, what, when), operators their operational history, and passengers only their own tickets, validations and notifications. | D-13 | Role-based view tests |

### Accounts and security (refines FR-06)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| FR-42 | MetroIsJustABus shall support email-and-password accounts (hashed passwords, session/JWT), with passenger self-registration and staff accounts created by an administrator. | D-11 | Auth tests |
| FR-43 | MetroIsJustABus shall enforce roles (passenger, operator, admin, device: bus or validator) on every endpoint. | D-11 | Authorization tests |

### Architecture (refines NFR-01, NFR-02)

| ID | Requirement | Source | Verification |
| --- | --- | --- | --- |
| NFR-08 | MetroIsJustABus shall consist of passenger-web (passenger, admin and validator pages), core-api, notifications, telemetry-gateway, bus-simulator and payment-mock, plus PostgreSQL and NATS. | D-12 | Independent deployment tests |
| NFR-09 | MetroIsJustABus shall exchange asynchronous events through NATS JetStream, publishing core domain events through a transactional outbox and telemetry directly. | D-04 | Lost-event and redelivery tests |
| NFR-10 | MetroIsJustABus shall keep schedule browsing and validation of already-issued tickets available while notifications, telemetry or payment are down. | Brief p.8 | Component-down tests |
| NFR-11 | MetroIsJustABus shall store all times in UTC, display them in Europe/Lisbon time, and not use an accelerated simulation clock. | A-02 | Timezone boundary tests |
| NFR-12 | MetroIsJustABus shall, with 100 concurrent passengers and 35 buses reporting every 5 s, show a bus position no older than 10 s, complete 95% of validations within 1 s, 95% of reads within 500 ms and 95% of purchases within 3 s. | D-18 | Load test at stated concurrency |
| NFR-13 | MetroIsJustABus shall lose no domain event across a service restart and shall recover a killed service within 60 s. No availability percentage is set. | D-18, A-04 | Kill/restart and event-count tests |

## Decisions log

Team decisions: D-01..D-13 on 2026-10-16, D-14 on 2026-10-18. D-15..D-18 come from
Miguel Santos's answers of 2026-10-19 and were approved by the team on 2026-10-27.
The NeTEx source now stated in D-15 and FR-01.5 was approved by all team members on 2026-11-09
(source: team chat; owner: Simão Cavaleiro, as proposer; spec 001, ASM-25).
D-19, D-20, D-21 and D-22 are Ivo's proposals for 008 (2026-11-17), not approved decisions;
rationale is in [008 research](../specs/008-notifications-inbox/research.md).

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
| D-14 | Ticketing and occupancy are separate: occupancy comes only from door sensors, validations never affect it; FR-31 stays as a read-only report | FR-11, FR-30, FR-31, constitution IV |
| D-15 | Network data: OpenStreetMap for stop coordinates and shapes; the Metro Mondego NeTEx dataset for stop order, trips and times, prevailing over OpenStreetMap for stop order; the official PDF timetables verify the NeTEx and prevail where they differ, except that the urban PDF interval ranges are not compared and differences of up to 30 seconds count as agreement; a denser demo timetable derived from the official timetables and labelled as such; source, snapshot date and licence recorded | FR-01.1, FR-01.2, FR-01.5, FR-16, A-01, A-02 |
| D-16 | Bus capacity 136 passengers (54 seated), configurable; manufacturer figure, not a verified legal limit. Illustrative levels: low < 40% (0-54), medium 40-80% (55-108), full > 80% (109+). Staff see the raw count; passengers see the label from the count clamped to 0-136; a raw count outside 0-136 is flagged to staff as a sensor anomaly | FR-11, FR-29, FR-30, FR-47 |
| D-17 | Invented prices, not real fares: single ride EUR 1.50, 3-day pass EUR 6.00, monthly pass EUR 30.00; stored in cents, one flat price per type, no discounts | FR-18..22, A-03 |
| D-18 | Illustrative targets: bus position no older than 10 s; 95% of validations within 1 s, reads within 500 ms and purchases within 3 s; 0 domain events lost after a restart; 100 concurrent passengers and 35 buses at 5 s intervals. No availability percentage; a killed service must recover within 60 s | NFR-12, NFR-13 |
| D-19 | Proposed: For 008, FR-06 notification preferences are satisfied by the FR-32 subscription list and D-08's in-app-only channel; no separate channel, quiet-hours, digest, or per-kind mute controls are added | FR-06, FR-32, FR-33 |
| D-20 | Proposed; Simão's 005 producer contract in PR #90 (2026-11-26 and 2026-11-30) confirms publication of `active`, `closed`, and `dismissed` changes. 008 matches all three statuses against the same subscription scopes; resolution notices say the disruption "no longer applies". Delay wording describes the threshold, not the current delay, and future disruptions show their start date. Affected-owner approval remains pending. | FR-34, FR-35 |
| D-21 | Proposed: Use SSE for best-effort live delivery; the persisted inbox is authoritative. The client opens the authenticated stream before paginating recovery from a separate persisted checkpoint, deduplicates HTTP/SSE items by notification id, and advances the checkpoint only after consuming non-empty persisted pages. Cursor order uses a per-account sequence allocated under a transaction-held lock until commit, not `created_at`; this prevents late-visible earlier transactions from falling behind an advanced cursor. The client reconciles periodically while connected and after SSE arrivals; the server does not replay missed SSE events. A stream ends at bearer-session expiry; expired reconnects return 401 and the client stops retrying into sign-in | FR-33, NFR-01, NFR-03, NFR-13 |
| D-22 | Proposed; pending 011: 008 notifies on `Renewed` and `Expired`, not intermediate `RetryScheduled`; a retry notice is conditional on 011 Plan deciding that it is passenger-visible | FR-22, FR-34 |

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
- A-06: NATS JetStream with a transactional outbox satisfies the teaching staff's expected
  asynchronous boundary. Confirmed by the team on 2026-10-27. The broker stays behind a thin interface so it can
  be replaced.

## Scope

- MVP: network + map, telemetry with delays, single ride purchase, QR validation,
  delay notification, basic admin.
- Then: 3-day and monthly passes, auto-renewal, occupancy dashboards, audit log and history views.
- Stretch: rotating QR tokens (anti-screenshot), refunds, fare-evasion report (FR-31).

## Open questions

None. The five original questions are answered below; Q5 is recorded as assumption A-06.

## Answers to open questions

Answered by Miguel Santos on 2026-10-19 during requirements review. The team approved
Q1 to Q4 as decisions D-15..D-18 and accepted Q5 as assumption A-06 on 2026-10-27.

| # | Question | Answer (author: Miguel Santos, 2026-10-19) | Affects | Recorded as |
| --- | --- | --- | --- | --- |
| Q1 | Data source for stations, shapes and timetables | OpenStreetMap for stops and shapes; timetables transcribed manually from the official PDFs; a denser, labelled demo timetable is derived from them. Source, snapshot date and licence are recorded. | FR-01.x, FR-16, A-01, A-02 | D-15, FR-01.5 |
| Q2 | Bus capacity and low/medium/full thresholds | Capacity 136 passengers (54 seated), configurable, manufacturer figure and not a verified legal limit. Low < 40% (0-54), medium 40-80% (55-108), full > 80% (109+), illustrative. Staff see the raw count; passengers see the label from the count clamped to 0-136; a raw count outside 0-136 is flagged to staff as a sensor anomaly. | FR-11, FR-29, FR-30, FR-47 | D-16, FR-29, FR-47 |
| Q3 | Ticket prices | Invented, not real fares: single ride EUR 1.50, 3-day pass EUR 6.00, monthly pass EUR 30.00. Stored in cents. One flat price, no discounts. | FR-18..22, A-03 | D-17, FR-18 |
| Q4 | Latency, availability and load targets | Illustrative targets: bus position no older than 10 s; 95% of validations within 1 s; 95% of reads within 500 ms; 95% of purchases within 3 s; 0 domain events lost after a restart; 100 concurrent passengers and 35 buses at 5 s intervals. No availability percentage; a killed service must recover within 60 s. | FR-25, FR-09..17, FR-19..21, NFR-09, A-04 | D-18, NFR-12, NFR-13 |
| Q5 | Does NATS + outbox satisfy the teaching staff's async boundary? | Keep NATS JetStream with the outbox, as an assumption. The broker stays behind a thin interface so it can be replaced. | NFR-09, A-04 | A-06 |
