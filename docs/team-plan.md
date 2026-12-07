# Team plan: tasks, owners and timeline

Written 2026-11-03. Derived from [requirements.md](requirements.md),
[project-start.md](project-start.md), the constitution and the repo as scaffolded.
Nothing here is a stakeholder decision; it is a proposal for the team to approve.
Items marked **(call)** are assumptions made while drafting and need confirmation.

Milestones from the brief: **M2 2026-11-17** (working pipeline + development
deployment), **M3 2026-12-11** (final operational system).

## Progress tracker

Source of truth for "can I start?". A box is ticked by **the owner, in the PR that
delivers it**, so the tick merges with the work. Do not tick on intent.

| Box | Tick when |
| --- | --- |
| Spec | `spec.md` is approved at the `review-spec` gate by the named reviewer |
| Plan | `plan.md` and its contracts (`crates/contracts`, API, events) are approved by one reviewer (H4). **Others may code against the contract from here.** |
| Built | Implementation merged to `develop` with tests and CI green, and an `ai-log.csv` row exists |
| Dev | Running on the development deployment and verified there (smoke or the feature's own check). Only after M2 deployment exists |

"Start after" names the box someone else must see ticked before beginning the dependent
step. Starting from a *Plan* tick (contract) is allowed for consumers; starting from a
*Built* tick is required where the code itself is needed.

### Housekeeping and unblockers

- [x] H1 Legacy `service-health` and stale scaffold wording in `AGENTS.md`/constitution III corrected (Miguel)
- [x] H2 Constitution 1.2.0 approved by team (Miguel, Simão)
- [x] H3 GitButler workspace and reviewer rotation agreed (all)
- [x] H4 One approval is enough to merge any pull request, contract and migration changes included; one person reviews it (all, agreed on Discord on 2026-11-27)
- [x] U1 Route shapes + stop coordinates seed delivered (Simão) -> unblocks 003 build, 009a
- [x] U2 Auth contract frozen in `contracts` (Miguel) -> unblocks 003, 006, 007, 009b, 010
- [x] U3 Core event contracts agreed (Simão, Miguel) -> unblocks 008
- [ ] U4 Payment-mock contract with idempotency key agreed (Ivo) -> unblocks 006 (the durable-ledger contract in PR #50 was merged on 2026-11-14 after Miguel's and Simão's approvals; Ivo ticks this box)
- [x] U5 Seeded test users + static bus/validator device key (Miguel) -> unblocks Luís and André's integration work
- [ ] U6 Development runner registered and `ENABLE_DEV_DEPLOY=true` (Luís) -> enables every *Dev* box

### Features

Owner in brackets. Each feature has four boxes: Spec, Plan, Built, Dev.

#### Foundation
- **001 network-and-schedules** [Simão] | Start after: none
  - [x] Spec  - [x] Plan  - [x] Built  - [x] Dev
- **002 auth-roles-devices** [Miguel] | Start after: none
  - [ ] Spec  - [x] Plan  - [x] Built  - [ ] Dev
- **014 deployment-pipeline** [Luís] | Start after: none (`ci.yml` exists)
  - [ ] Spec  - [ ] Plan  - [ ] Built (dev runner + first deploy)  - [ ] Dev (rollback exercised, run URL + SHA recorded)

#### Telemetry and disruptions
- **003 telemetry-ingest** [Luís] | Start after: 001 shapes (U1) for build; 002 Plan (U2) for device keys **[FR-43: spec must enforce the 002 access matrix on gateway routes]**
  - [ ] Spec  - [ ] Plan  - [ ] Built  - [ ] Dev
  - Spec must enforce the 002 access matrix (FR-43): telemetry ingest is `Dv(bus)`, verified through `POST /internal/v1/device-keys/verify` with the 120 s stale-if-error rule, and the device id must equal the telemetry `vehicle_id` (`specs/002-auth-roles-devices/contracts/`).
  - Spec must use the 001 dated trip id as the telemetry `trip_id`: `{planned_trip_id}@{service_date}`, where a trip after midnight uses the service date of its table (`specs/001-network-and-schedules/contracts/identifiers.md`).
- **004 live-tracking-delays** [Simão] | Start after: 001 Built, 003 Plan
  - [x] Spec  - [x] Plan  - [x] Built  - [ ] Dev
- **005 disruptions** [Simão] | Start after: 004 Built
  - [x] Spec  - [x] Plan  - [x] Built (auto + operator)  - [ ] Dev
- **012 occupancy** [Simão] | Start after: 003 Built, 004 Built (built before 003 by owner decision, `specs/012-occupancy/plan.md` Complexity Tracking)
  - [x] Spec  - [x] Plan  - [x] Built  - [ ] Dev

#### Tickets and payments
- **006b payment-mock** [Ivo] | Start after: none
  - [ ] Spec  - [ ] Plan (U4)  - [ ] Built  - [ ] Dev
- **006 ticket-purchase** [Miguel] | Start after: 002 Built, 006b Plan; Built requires 006b Built
  - [ ] Spec  - [x] Plan  - [x] Built  - [ ] Dev
- **007 qr-validation** [Miguel API, Luís UI] | Start after: 002 Built, 006 Built (API); API Plan for the validator UI
  - [x] Spec  - [x] Plan  - [x] API Built  - [x] Validator UI Built  - [ ] Dev
- **011 passes-renewal** [Miguel] | Start after: 006 Built, 008 Plan
  - [ ] Spec  - [ ] Plan  - [ ] Built  - [ ] Dev
- **013 audit-and-history** [Miguel] | Start after: 002 Built
  - [x] Spec  - [x] Plan  - [x] Built  - [ ] Dev

#### Notifications
- **008 notifications-inbox** [Ivo] | Start after: U3 (event contracts); FR-34 disruption matching needs 005 Plan
  - [ ] Spec  - [ ] Plan  - [ ] Built (MVP)  - [ ] Renewal events wired (after 011 Built)  - [ ] Dev
  - Spec must enforce the 002 access matrix (FR-43): subscription and inbox routes are `Pa` (a passenger reaches only their own), verified by session signature with `platform::auth` and `AUTH_SESSION_SECRET`; health routes stay public.

#### Web
- **009 passenger-web** [André] | Start after: 001 Plan; each slice below has its own gate
  - [ ] Spec  - [ ] Plan
  - [x] 009a map + browsing Built (needs U1, 004 Plan)
  - [ ] 009b account + purchase + QR Built (needs 002 Plan, 006 Plan)
  - [ ] 009c inbox Built (needs 008 Plan)
  - [ ] 009d passes, occupancy label, timezone Built (needs 011 Plan, 012 Plan)
  - [ ] Dev
- **010 admin-console** [Luís] | Start after: 002 Built, 001 Plan; each area needs its API Plan
  - [ ] Spec  - [ ] Plan
  - [ ] Network + disruptions pages Built (005)
  - [x] Tickets + devices pages Built (006, 002)
  - [x] Fleet map + occupancy dashboard Built (004, 012)
  - [ ] Audit page Built (013)
  - [ ] Dev

#### Verification
- **015 failure-and-load-tests** [Ivo] | Start after: 003, 004, 006, 008 each Built (per scenario)
  - [ ] Spec  - [ ] Plan
  - [ ] Kill/restart + event-loss tests Built (NFR-13)
  - [ ] Component-down isolation tests Built (NFR-10)
  - [ ] Load test at 100 passengers + 35 buses Built (NFR-12)
  - [ ] Dev (run against deployment, results recorded)

### Milestone gates

- [ ] M2 code freeze, Nov 14: 001, 002, 003, 004, 006b, 006, 007, 008 (MVP), 009a/b/c, 014 Built
- [ ] M2 deployed, Nov 17: those features Dev-ticked, smoke and outage/recovery run recorded
- [ ] Phase C complete, Dec 1: 005 full, 010, 011, 012, 013, 009d Built
- [ ] Production deployed and rollback exercised (014), Dec 6
- [ ] M3 final checks, Dec 11: 015 results recorded, evidence log complete, report done

### Updating the tracker

- Tick in your feature PR; a reviewer checks the box matches the definition above.
- If a box was ticked wrongly, untick it in a PR and say why in the description, so
  dependents know to stop.
- When a feature slips, add `(slip: reason, new date)` after its heading instead of
  silently moving dates.
- Keep boxes consistent with `docs/evidence/ai-log.csv`; a *Built* or *Dev* tick without
  an evidence row or real run is not valid (constitution II).

## 1. Ground rules

### 1.1 Ownership (starting hint from the team, refined)

| Person | Primary | Also |
| --- | --- | --- |
| Miguel Santos | `core-api`: accounts/roles, orders/tickets/validation, passes | Cross-review of every contract change |
| Simão Cavaleiro | `core-api`: network, schedules, telemetry consumer, disruptions, occupancy | Seed data (OSM + timetables) |
| Ivo | `notifications`, `payment-mock` **(call)** | Failure and load test suite (NFR-03/10/12/13) **(call)** |
| André | `web/` passenger pages (map, browsing, account, purchase, tickets, inbox) | |
| Luís Henriques | CI/CD and infrastructure, `bus-simulator`, `telemetry-gateway`, validator + admin pages | |

Why these calls: Ivo's notifications stream is the lightest, so payment-mock and the
test suite go there. Luís asked for simulator and frontend; telemetry-gateway sits
between them and the simulator, so it goes with him. Core (Miguel + Simão) keeps the
consumer side of telemetry (delay calculation, auto-disruption) because it needs
schedule data. The existing scaffold already covers most of CI, so Luís's CI/CD load
is front-loaded and then drops.

### 1.2 Spec Kit workflow for every feature

One Spec Kit feature per vertical slice (`specs/NNN-name/`). Each feature goes through:

| Step | Command | Output | Gate |
| --- | --- | --- | --- |
| 1 | `/speckit-specify` | `spec.md`, user stories, FR IDs cited | Reviewer approves spec (`review-spec` gate in `workflow.yml`) |
| 2 | `/speckit-clarify` | Ambiguities resolved in spec | Open questions go to the team, not guessed |
| 3 | `/speckit-plan` | `plan.md`, data model, **contracts** (API + events) | One reviewer approves the contracts (constitution III, H4); constitution check |
| 4 | `/speckit-tasks` | `tasks.md`, dependency ordered | |
| 5 | `/speckit-analyze` | Consistency report across spec/plan/tasks | Fix findings before coding |
| 6 | `/speckit-implement` | Code + tests, failure scenarios (concurrency, duplicates, timeout, recovery) | fmt, clippy, tests, process tests, container checks |
| 7 | `/speckit-converge` | Remaining gaps appended as tasks | Repeat step 6 until empty |
| 8 | PR via GitButler + evidence row | `docs/evidence/ai-log.csv` entry | One reviewer, another stream's owner, approves; one approval is enough to merge (H4) |

Rules that apply to all tasks below:

- Branch naming matches the feature directory (`003-telemetry-ingest`). Use GitButler
  (`but`) only; Spec Kit's `create-new-feature.ps1` does not need raw Git, but the
  branch itself must be created through GitButler. Dependent work is stacked above its
  dependency.
- Every pull request, contract changes (`crates/contracts`, migrations) included, needs
  one approving review to merge (H4).
- Every PR cites requirement IDs and has an `ai-log.csv` row with real checks and review.
  Never invent timings (`not measured`).
- Rotate reviewers so everyone can explain the whole system in the individual defense.

### 1.3 Housekeeping before the first feature

| Task | Owner | Due |
| --- | --- | --- |
| Remove the legacy `crates/service-health` TcpListener scaffold if unused, and correct the stale "health-only scaffold" wording in `AGENTS.md` and constitution III (Axum is already in use; verify before editing) | Miguel | Nov 4 |
| Confirm team approval of constitution 1.2.0 (listed as follow-up in its sync report) | Miguel + Simão | Nov 5 |
| Decide how the team shares one GitButler workspace and reviewer rotation | all | Nov 4 |

## 2. Feature catalogue and dependencies

| # | Feature (`specs/`) | Owner | Requirements | Depends on | Needed for |
| --- | --- | --- | --- | --- | --- |
| 001 | `network-and-schedules` | Simão | FR-01, 01.1, 01.2, 01.4, 01.5 | none (first) | 003, 004, 009, 010 |
| 002 | `auth-roles-devices` | Miguel | FR-42, 43, 40 (device keys), 17 (core side) | none | 006, 007, 010, 011, 012 |
| 003 | `telemetry-ingest` | Luís | FR-09, 12, 16, 17 (gateway side), 13 (stale state) | 001 shapes, 002 device keys (interim: static key) | 004 |
| 004 | `live-tracking-delays` | Simão | FR-10, 13, 14, 15, 44 | 001, 003 | 005, 008, 009 |
| 005 | `disruptions` | Simão | FR-02, 14, 37 | 004 | 008 |
| 006 | `ticket-purchase` | Miguel | FR-03, 18 (single ride), 19, 21 | 002; payment-mock 007b | 007, 011 |
| 006b | `payment-mock` | Ivo | FR-20 (and idempotent contract for FR-19) | none | 006 |
| 007 | `qr-validation` | Miguel (API), Luís (validator UI) | FR-04, 23, 24, 25, 26, 27, 28 | 002, 006 | |
| 008 | `notifications-inbox` | Ivo | FR-06, 07, 32, 33, 34, 35 | core events (005 for FR-34) | 009c |
| 009 | `passenger-web` | André (three slices below) | FR-01.3, 15, 03, 28, 29, 33 | 001, 002, 004, 006, 008 | |
| 010 | `admin-console` | Luís | FR-36, 37, 38, 39, 40, 46 | 001, 002, 005, 006 | |
| 011 | `passes-renewal` | Miguel | FR-18 (3-day, monthly), 22, 34 (renewal events) | 006, 008 | |
| 012 | `occupancy` | Simão | FR-11, 29, 30, 31, 47 | 003, 004 | |
| 013 | `audit-and-history` | Miguel | FR-41, 44, 45, 46 | 002 | |
| 014 | `deployment-pipeline` | Luís | NFR-05, 06, 07 | existing `ci.yml` | M2 |
| 015 | `failure-and-load-tests` | Ivo | NFR-03, 04, 10, 12, 13 | features landing | M3 |

### Critical path and unblockers

The critical path is **001 + 002 -> 006 -> 007 -> 010 / 009b**. These interim
artifacts let people start in parallel and must be delivered early:

| Unblocker | From | To | By |
| --- | --- | --- | --- |
| Route shapes and stop coordinates as a seed file or migration, even before schedules | Simão | Luís (simulator), André (map) | Nov 6 |
| Auth contract (JWT claims, role names, device-key header) frozen in `contracts` | Miguel | everyone | Nov 5 |
| Seeded test users and one static bus/validator device key | Miguel | Luís, André | Nov 9 |
| Event contracts (`core.v1.disruption.*`, order/ticket events) agreed | Simão + Miguel | Ivo | Nov 6 |
| Payment-mock request/response contract with idempotency key | Ivo | Miguel | Nov 6 |

## 3. Timeline

Dates are 2026. Today is Tuesday 3 Nov.

| Window | Phase | Goal |
| --- | --- | --- |
| Nov 3 - 6 | A. Specify and plan | First feature of every person specified and planned; contracts frozen |
| Nov 6 - 14 | B. Build the MVP | Network + map, telemetry + delays, single-ride purchase, QR validation, delay notification, basic admin |
| Nov 12 | Integration checkpoint | Everything running together in Compose; list what will miss M2 |
| Nov 14 | M2 code freeze | Only fixes after this |
| Nov 15 - 17 | M2 deploy | Dev runner deploys `main`, smoke + outage tests on dev, evidence recorded |
| Nov 18 - Dec 1 | C. Complete features | Passes, renewal, occupancy, audit, full admin, notifications for renewal |
| Dec 2 - 8 | D. Harden | Failure and load tests, production deployment, monitoring, evidence analysis, report |
| Dec 9 - 11 | Freeze and demo | Demo rehearsal, final checks, M3 |

MVP scope follows `requirements.md`; passes, audit and occupancy dashboards come after M2.
Rotating QR tokens, refunds and the fare-evasion report (FR-31) are stretch.

## 4. Tasks per person

Each line is a Spec Kit unit of work. "Spec/plan" means steps 1 to 5 of section 1.2,
"build" means steps 6 and 7.

### Miguel Santos (core: accounts, tickets, validation, passes, audit)

| Window | Task | Requirements | Validation to include |
| --- | --- | --- | --- |
| Nov 3 - 5 | Housekeeping (section 1.3); **002 spec/plan**, freeze the auth contract | FR-42, 43 | Contract review by all owners |
| Nov 5 - 9 | **002 build:** registration, login, hashed passwords, JWT, role middleware on every endpoint, device keys for buses and validators, seeded test users | FR-42, 43, 40, 17 | Authorization tests per role; failed login; revoked key |
| Nov 6 - 8 | **006 spec/plan** with Ivo on the payment contract and Simão on events | FR-19 | Saga states PENDING/PAID/ISSUED defined |
| Nov 9 - 14 | **006 build:** order -> payment -> ticket saga, one idempotency key end to end, single-ride ticket (EUR 1.50 in cents), outbox events, reconciliation job for approved-but-not-issued | FR-03, 18, 19, 21 | Retry and timeout tests: no double charge, no double issue; crash between steps |
| Nov 10 - 14 | **007 spec/plan + build (API):** signed QR token, 60 min validity, online-only validation, 2 min rescan window, exactly one winner under concurrency | FR-04, 23, 25-28 | Concurrency test, tamper test, boundary tests at 60 min |
| Nov 14 | M2 freeze; cross-review Simão's PRs | | |
| Nov 18 - 26 | **011 passes-renewal:** 3-day and monthly passes, scheduled auto-renewal, 3 retries over 3 days, cancel, expiry events | FR-18, 22, 34 | Scheduled-job tests with failing cards; clock boundaries (NFR-11) |
| Nov 25 - Dec 3 | **013 audit-and-history:** append-only audit log in the same transaction, admin audit page API, role-scoped history | FR-41, 44, 45, 46 | Rollback leaves no entry |
| Dec 2 - 8 | Bug fixing, review backlog, individual-defense preparation | | |

### Simão Cavaleiro (core: network, telemetry consumer, disruptions, occupancy)

| Window | Task | Requirements | Validation to include |
| --- | --- | --- | --- |
| Nov 3 - 5 | **001 spec/plan:** data source record (OSM, official PDFs, snapshot date, licence), schema for shapes, stops, trips, day types | FR-01.1, 01.2, 01.5 | Source record present |
| Nov 5 - 6 | **Unblocker:** shapes and stop coordinates for all five lines to Luís and André | FR-01.2 | Data validation test |
| Nov 6 - 13 | **001 build:** take stop order and timetables from the Metro Mondego NeTEx, verified against the official PDFs (D-15), derive the labelled denser demo timetable, lines/stops/trips/schedules API | FR-01, 01.1, 01.4 | Schedule query tests; weekday/weekend |
| Nov 6 - 9 | **004 spec/plan:** telemetry events, delay calculation, position state, real-time stream to web | FR-10, 13, 15 | Consumer contract tests with Luís |
| Nov 9 - 14 | **004 build + 005 spec/plan/build (minimal):** stop events and delay against scheduled time, "position unknown" after 30 s, SSE stream, auto-disruption above 5 min, operator override precedence, disruption events through the outbox | FR-02, 10, 13, 14, 15, 44 | Duplicate and out-of-order telemetry; override precedence; stale timeout |
| Nov 18 - 26 | **005 complete:** operator disruption create/edit/close for lines, stops, trips, periods; network CRUD API for admin | FR-36, 37 | Admin permission tests |
| Nov 24 - Dec 3 | **012 occupancy:** derive counts from door-sensor events only, capacity per bus (default 136), staff exact vs passenger coarse level, sensor-anomaly flag, validation never affects occupancy | FR-11, 29, 30, 47 | Threshold boundary tests; full bus still validates |
| Dec 2 - 8 | Stretch FR-31 report if time permits; bug fixing; defense preparation | FR-31 | |

### Ivo (notifications, payment-mock, resilience tests)

| Window | Task | Requirements | Validation to include |
| --- | --- | --- | --- |
| Nov 3 - 6 | **006b spec/plan + build:** payment-mock with test cards (approve, decline, timeout, slow), idempotent charge contract delivered to Miguel | FR-20 | Contract tests; same key returns same result |
| Nov 3 - 6 | **008 spec/plan:** subscription model (lines, stations, trips), inbox schema, event-to-notification matching, SSE delivery | FR-32, 33 | Event contract agreed with Simão and Miguel |
| Nov 6 - 14 | **008 build (MVP):** subscriptions API, durable consumer with processed-id inbox, matching on disruption events, persisted inbox, real-time delivery, one notification per user per event | FR-06, 07, 32, 33, 34, 35 | Redelivery test; notifications down does not break core (NFR-10) |
| Nov 12 - 17 | Help Luís with smoke and outage checks on the dev deployment | NFR-10 | Component-down tests in CI |
| Nov 18 - 26 | **008 complete:** renewal success, failure and expiry notifications once Miguel's events exist; read/unread inbox | FR-34 | Event -> notification tests |
| Nov 24 - Dec 4 | **015 failure-and-load-tests:** kill and restart each service, event-count checks, 100 passengers and 35 buses at 5 s, latency targets | NFR-03, 10, 12, 13 | Results recorded as evidence, not claims |
| Dec 2 - 8 | Fix issues the tests find; evidence analysis for the report | NFR-04 | |

### André (passenger web)

| Window | Task | Requirements | Validation to include |
| --- | --- | --- | --- |
| Nov 3 - 6 | **009 spec/plan:** page map, state management, API client against the frozen contracts; confirm design with the team | FR-01.3 | |
| Nov 6 - 12 | **009a map and browsing:** real route shapes and stations, live buses with "position unknown", line/stop/schedule pages, delay display | FR-01, 01.3, 02, 15 | Component tests; map E2E against Compose |
| Nov 9 - 14 | **009b account and purchase:** register/login, buy single ride, QR display, ticket list | FR-03, 42 | E2E purchase; retry of failed purchase |
| Nov 12 - 14 | **009c inbox:** subscribe to lines/stations/trips, notifications inbox with live delivery | FR-32, 33 | E2E disruption -> notification |
| Nov 18 - 26 | 3-day and monthly pass purchase, renewal cancel, coarse occupancy label, Europe/Lisbon time display | FR-18, 22, 29; NFR-11 | Timezone boundary tests |
| Nov 25 - Dec 4 | UX polish, error and offline states, accessibility pass, E2E suite in CI | NFR-04 | E2E in pipeline |
| Dec 2 - 8 | Demo script and walkthrough; defense preparation | | |

### Luís Henriques (CI/CD, simulator, telemetry gateway, validator, admin)

| Window | Task | Requirements | Validation to include |
| --- | --- | --- | --- |
| Nov 3 - 6 | **014 spec/plan:** development VM, runner label `metro-dev`, `development` environment, `ENABLE_DEV_DEPLOY` | NFR-05, 06, 07 | Steps from `docs/infrastructure.md` |
| Nov 3 - 6 | **003 spec/plan:** telemetry contract, simulator control API, device-key auth | FR-09, 16, 17 | Contract agreed with Simão |
| Nov 6 - 11 | **014 build:** provision dev VM and runner, first deploy of `main`, record Actions run URL and deployed SHA, failed-deploy and rollback exercise | NFR-05, 06, 07 | Real run evidence only |
| Nov 6 - 14 | **003 build:** simulator on real shapes per schedule, fault control (delay, breakdown, offline, duplicates), gateway dedup and key check | FR-09, 12, 16, 17 | Duplicate/reorder tests; offline period |
| Nov 12 - 17 | **M2 deploy:** deploy, run smoke and outage/recovery on dev, record evidence | NFR-05, 06 | SHA -> artifact -> deployed version |
| Nov 14 - 24 | **007 validator UI:** QR camera scanning, bus registration, accepted/rejected with reason, "cannot validate" and same-key retry when offline | FR-24, 25, 28 | E2E validation; outage test |
| Nov 14 - Dec 1 | **010 admin console:** network, schedule, disruption, ticket type/price, ticket lookup/void, device keys, live fleet map, occupancy dashboard, audit page, validation statistics | FR-36-40, 46 | Operator vs admin permission tests |
| Nov 24 - Dec 6 | **014 production:** separate production environment, ADR for the deployment strategy, secrets, backups, monitoring and logs, promotion of the tested artifact, rollback demo | NFR-05, 06, 07 | Reprovision and rollback exercise; do not call it available before it is exercised |
| Dec 2 - 8 | Evidence compilation: pipeline durations, failure rates, SHA mapping | PROC-01 | |

## 5. Overload warnings

- **Core is the heaviest load:** Miguel owns auth, purchase, validation, passes and
  audit; Simão owns network, telemetry consumer, disruptions and occupancy. If M2 slips,
  drop in this order: disruption operator editing, then notification matching beyond
  disruptions, then admin pages other than network and disruption.
- **Luís has the widest spread:** CI/CD, gateway, simulator, validator and admin. CI/CD is
  front-loaded; the admin console is the likely casualty if the dev deployment takes
  longer than planned. André can take the passenger parts of the admin map if needed.
- **Simão's data work gates three people:** the shapes unblocker on Nov 6 matters more
  than complete timetables.
- **Single points of knowledge:** Miguel (auth, tickets) and Simão (data, delays) must
  be reviewed by someone outside the core pair at least once per feature.

## 6. Open items

- The brief PDF could not be read in this session (no PDF tooling), so deliverables other
  than the two milestones (report format, demo format, individual defense date) are not
  scheduled here. Add them once checked.
- Dev VM availability and who has access are unconfirmed.
- Team availability per week (other courses, holidays) is not accounted for; durations
  are estimates, not measured effort.
