# Feature Specification: Live Tracking and Delays

**Feature Branch**: `004-live-tracking-delays`

**Created**: 2026-11-13

**Status**: Draft (awaiting `review-spec` approval)

**Owner**: Simão Cavaleiro

**Requirements**: FR-10, FR-13, FR-14, FR-15, FR-44; decisions D-01, D-07 and D-13. Constrained
by FR-12, FR-43, FR-45, NFR-03, NFR-09, NFR-10, NFR-11, NFR-12 and NFR-13. For FR-14, 004 supplies
the delay; creating, closing and overriding automatic disruptions belongs to feature 005, as does
operator disruption editing (FR-37). Occupancy (FR-11, FR-29) belongs to feature 012, and the
passenger map (FR-01.3) to feature 009.

**Input**: User description: "Feature 004 live-tracking-delays as defined in docs/team-plan.md
(FR-10, FR-13, FR-14, FR-15, FR-44). It consumes the 001 contracts on main and the 003 telemetry
contracts from PR #52 (branch origin/003-telemetry-plan, with the retention update in
origin/003-telemetry-retention, PR #57), approved by Simão for the consumer scope, Miguel's review
pending. Separate arrival and departure times (issue #64) are out of scope; 001 keeps one time per
stop."

## Clarifications

### Session 2026-11-13

- Q: Which part of FR-14 does 004 deliver and which waits for 005? → A: 004 opens an automatic
  disruption when a trip's current delay exceeds 5 minutes and closes it when the delay returns to
  5 minutes or less; each change publishes its event. The live delay always shows the current
  value. Operator edit, dismiss and extend, with operator precedence, belong to 005. Answered by
  Simão (owner). **Superseded the same day by the answer below.**
- Q: (revisited) Which part of FR-14 does 004 deliver? → A: Option B, following the tracker
  (005 "Built (auto + operator)"; 008 disruption matching waits for 005 Plan). 004 stores and
  exposes each trip's current signed delay; 005 creates, closes and overrides automatic disruptions.
  The rule agreed above (open above 5 minutes, close at 5 minutes or less) is kept as an assumption
  for 005 (ASM-12). Answered by Simão (owner).
- Q: How is a bus ahead of schedule (negative difference) stored and shown? → A: Store and expose
  the signed value; how early running is shown belongs to 009. Answered by Simão (owner).
- Owner corrections in the same session: the live subscription is a new route that needs its own
  002 access-matrix row reviewed by Miguel; when a dated trip stops being active must be defined
  (LIV-019); a trip with no stop event yet has an unknown delay, not zero.
- Second round of owner corrections: only a trip ended by silence becomes active again (LIV-019;
  refined at plan review below for a replacement bus);
  SC-002 is bounded by NFR-12 (unknown within 40 s); ASM-11 notes the 3600 s offline faults.
- Plan review, same day: "new telemetry" in LIV-019 means a message recorded within the last 30
  minutes. For a replacement bus (bus A breaks down on a trip and bus B takes over, both naming it),
  rule (b) ends a trip only when the vehicle moving on is the trip's current vehicle, and a trip
  ended by (b) becomes active again when a different vehicle names it with new telemetry.
- Analysis, same day: a trip outside the active timetable still counts as "another trip" for rule (b).
  Confirmed by Simão (owner).

## Inputs this feature consumes

| Input | Source | Status |
| --- | --- | --- |
| Dated trip ids, ordered stop times (`expected_at` in UTC), active timetable per environment | 001 contracts on `main`: [identifiers](../001-network-and-schedules/contracts/identifiers.md), [HTTP API](../001-network-and-schedules/contracts/http-api.md) | Merged (001 Built) |
| Telemetry v1 messages (position, stop, passenger_count, status), shared per-vehicle sequence, deterministic event id | `crates/contracts/src/telemetry.rs`; 003 [telemetry delivery](https://github.com/Lufas360/MetroIsJustABus/blob/003-telemetry-retention/specs/003-telemetry-ingest/contracts/telemetry-delivery.md) | PR #52 with PR #57; approved by Simão for the consumer scope, Miguel's review pending |
| Consumer responsibilities: identity-based deduplication in the same transaction as history, persisted position watermark, staleness by `recorded_at`, persisted scheduled time, conflicting payload is an anomaly | 003 telemetry delivery, section "Consumer responsibilities" | As above |
| Retention: operational telemetry kept without age expiry; positions expire after about one day | 003 telemetry delivery, section "Retention decision and implementation" (PR #57) | As above |
| Access rule: `GET /api/v1/vehicles` is public (P) | [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md) | Merged |
| Access rule for the live subscription | Not in the 002 access matrix; a new row is needed, reviewed by Miguel | Missing |
| `DisruptionChanged` event shape and outbox | `crates/contracts/src/core_events.rs`; U3 not yet agreed for this event | Not used by 004; published by 005 |

If PR #52 or #57 changes before approval, this spec follows the merged version and records the
difference.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Passenger sees where each bus is now (Priority: P1)

A passenger opens the live view and sees every bus that is reporting, where it is, and which trip
it is running. When a bus stops reporting, the passenger sees "position unknown" instead of a
position that silently goes out of date.

**Why this priority**: The live map is the MVP's visible value (team plan scope "network + map,
telemetry with delays"), and FR-13 exists so passengers are never misled by an old position.

**Independent Test**: Publish position reports for two vehicles, read the current vehicle list,
stop one vehicle's reports, and check that it becomes "position unknown" after 30 seconds while
the other stays live.

**Acceptance Scenarios**:

1. **Given** a bus reporting every 5 seconds on a dated trip, **When** a passenger reads the live
   vehicles, **Then** the bus appears with its latest position, its dated trip id and the time of
   that position.
2. **Given** a bus whose latest position was recorded more than 30 seconds ago, **When** a passenger
   reads the live vehicles, **Then** the bus appears as "position unknown", with the time it was
   last seen, and no current position is claimed.
3. **Given** a bus whose latest position was recorded exactly 30 seconds ago, **When** the live
   vehicles are read, **Then** the bus is still live (the rule is "more than 30 seconds").
4. **Given** a bus in "position unknown", **When** a newer position arrives, **Then** the bus is
   live again with the new position.
5. **Given** a newer position has been processed for a bus, **When** an older position (lower
   sequence) for the same bus arrives late or is redelivered, **Then** the shown position does not
   go backwards.
6. **Given** the core service restarts, **When** a position with a lower sequence than the last
   processed one arrives afterwards, **Then** it is still ignored (the watermark survives restart).
7. **Given** a bus reports a breakdown or out-of-service status, **When** the live vehicles are
   read, **Then** the bus shows that status.

---

### User Story 2 - Passenger sees how late a trip is (Priority: P1)

As buses arrive at and depart from stops, the system compares each actual time with the scheduled
time of that stop on that dated trip and shows the trip's current delay. The comparison is kept
with the scheduled time used, so a later schedule edit does not change past delays.

**Why this priority**: FR-10 is the core of the feature and the input for automatic disruptions
(FR-14), notifications (008) and the passenger delay display (009a).

**Independent Test**: For a seeded dated trip, publish arrival and departure events at chosen
times, then read the trip's delay and its stop history; then change the trip's scheduled times and
check that the stored history is unchanged.

**Acceptance Scenarios**:

1. **Given** a dated trip scheduled at stop S at 10:00:00 UTC, **When** a departure event at S is
   recorded at 10:03:20 UTC, **Then** the stored stop event holds the actual time 10:03:20, the
   scheduled time 10:00:00 and a delay of 200 seconds, and the trip's current delay is 200 seconds.
2. **Given** 001 publishes one scheduled time per stop, **When** both an arrival and a departure
   are recorded at the same stop, **Then** each is compared with that same scheduled time and both
   are stored.
3. **Given** a stored stop event with its delay, **When** the trip's scheduled times are later
   replaced by a new 001 snapshot, **Then** the stored scheduled time and delay of that event are
   unchanged (FR-44).
4. **Given** the same stop event is delivered twice, or two copies are processed concurrently,
   **When** both finish, **Then** exactly one stop event exists and the trip's delay is unchanged
   by the copy.
5. **Given** stop events of a trip arrive out of order, **When** all are processed, **Then** each
   enters history exactly once and the trip's current delay is the one of the most recently recorded
   event, not the most recently delivered one.
6. **Given** a stop event names a trip that does not exist in the active timetable, or a stop that
   is not on that trip, **When** it is processed, **Then** it is kept in history as an unmatched
   event with no delay, and no trip delay is changed.
7. **Given** a trip that runs after midnight, **When** its stop events are processed, **Then** they
   are compared with the trip of its own service date (the date in the dated trip id), not the
   calendar date of the event.
8. **Given** an active trip with no matched stop event yet, **When** its delay is read, **Then** the
   delay is unknown, not zero.
9. **Given** a departure recorded 90 seconds before its scheduled time, **When** it is processed,
   **Then** the stored and exposed delay is -90 seconds.

---

### User Story 3 - Passenger receives live updates without refreshing (Priority: P1)

The passenger web application subscribes once and receives position changes, transitions to and
from "position unknown", status changes and delay changes as they happen.

**Why this priority**: FR-15 requires real-time push, and NFR-12 requires a position no older than
10 seconds on screen.

**Independent Test**: Open a live subscription, publish positions and stop events, stop a bus, and
check the order and timing of the updates received, including the "position unknown" transition
when no new message arrives.

**Acceptance Scenarios**:

1. **Given** a passenger opens a live subscription, **When** it starts, **Then** the passenger first
   receives the current state of every known bus and the delay (or unknown delay) of every active
   dated trip (LIV-019), then changes as they happen.
2. **Given** an open subscription, **When** a new position is processed, **Then** the subscriber
   receives it without polling.
3. **Given** an open subscription and a bus that stops reporting, **When** 30 seconds pass after its
   last recorded position, **Then** the subscriber receives the "position unknown" transition even
   though no new telemetry arrived.
4. **Given** a trip's current delay changes, **When** the change is stored, **Then** subscribers
   receive the new delay.
5. **Given** a subscriber loses the connection, **When** it reconnects, **Then** it receives the
   current state again and no stale state is presented as live.
6. **Given** telemetry stops entirely (gateway, simulator or broker down), **When** a passenger
   browses lines, stops and schedules, **Then** browsing still works (NFR-10) and every bus becomes
   "position unknown" after 30 seconds.
7. **Given** an active trip stops being active (LIV-019), **When** that happens, **Then** subscribers
   receive that the trip is no longer active and it leaves the current state.

---

### User Story 4 - The delay is ready for automatic disruptions (Priority: P2)

Feature 005 decides when a trip's delay becomes an automatic disruption (FR-14, D-07). It needs
from 004 each active trip's current signed delay, every change to it, and when the trip stops being
active. 004 itself creates no disruption.

**Why this priority**: FR-14 in 005, and through it 008, depends on this input; it builds on
Stories 2 and 3.

**Independent Test**: Push a trip's delay from 4 to 6 minutes and back, with duplicates, then end
the trip, and check the delay values and changes exposed, and that no disruption exists.

**Acceptance Scenarios**:

1. **Given** a trip whose delay rises from 240 to 301 seconds, **When** the stop event is stored,
   **Then** the trip's current delay is 301 seconds and one delay change is exposed, and 004 creates
   no disruption.
2. **Given** the same stop event is redelivered, **When** it is processed, **Then** no further delay
   change is exposed.
3. **Given** a trip's delay returns from 360 to 120 seconds, **When** the stop event is stored,
   **Then** the current delay is 120 seconds and one delay change is exposed.
4. **Given** a trip stops being active (LIV-019), **When** that happens, **Then** that fact and its
   reason are exposed, so 005 can close what it opened.

---

### Edge Cases

- **Position without a trip**: a bus between trips reports `trip_id` empty. It is shown live with no
  trip and no delay.
- **Position naming an unknown trip**: the position is still shown; the trip reference is flagged as
  unknown and no delay is derived from positions. If the bus was running another trip and is that
  trip's current vehicle, that trip ends by its vehicle moving on (LIV-019 b), as for any other trip
  it names.
- **Future timestamp**: the gateway accepts `recorded_at` up to 60 seconds ahead of its clock
  (003). Such a position counts as fresh until 30 seconds after its `recorded_at`; it never makes a
  bus permanently live.
- **Clock between processes**: staleness is measured from `recorded_at` against the core clock, not
  from delivery time (003 contract).
- **Duplicate event id with different content**: recorded as an anomaly; the first stored effect
  stands and no second effect occurs (003 contract).
- **Late operational events after a long outage**: stop and status events produced while core was
  down are processed once when it recovers, because operational telemetry is retained (PR #57);
  positions older than about one day may have expired, which is acceptable (A-04).
- **Late stop event lower than the position watermark**: still enters history; the position
  watermark applies only to positions.
- **Stop visited twice in one trip**: the stop event is matched to the earliest stop position of
  that trip, in travel order, that has no event of the same kind yet. None of the 18 variants in
  the current 001 snapshot visits a stop twice; the rule covers future snapshots.
- **Schedule changed while a trip runs**: the comparison uses the scheduled time in effect when the
  event is processed, and stores it (FR-44). 003's simulator keeps the original schedule for a
  running trip, so the two may differ; the stored scheduled time shows which one was used.
- **Trip retired or out of the active timetable**: events naming it are kept as unmatched history;
  no delay is derived.
- **Arrival and departure at the same instant**: 003 emits both when 001 has one time per stop;
  they are ordered by sequence and both stored.
- **Early running**: a stop event before its scheduled time yields a negative delay, stored and
  exposed with its sign. How it is shown belongs to 009.
- **Bus offline for a long time mid-trip**: the bus becomes "position unknown" after 30 seconds; the
  trip stays active, with its last known delay, until 30 minutes of silence end it (LIV-019 c). When
  the bus reports again for that trip, the trip becomes active again with its stored history.
- **Late event for a trip that already ended**: the event is always stored in history once. For a
  trip ended at its last stop (LIV-019 a), it never makes the trip active again. For a trip ended by
  its vehicle moving on (b), only new telemetry from a different vehicle does. For a trip ended by
  silence (c), any new telemetry does. Messages recorded more than 30 minutes ago revive nothing.
- **Replacement bus**: bus A breaks down on a dated trip and bus B takes over; both may keep naming the
  trip, so its current vehicle alternates between them. When A then reports no trip, the trip ends
  only if A is its current vehicle at that moment, and B's next message makes it active again.
- **Backlog after a core outage**: each queued event is processed exactly once, but not necessarily
  in sequence order (a failed message is redelivered after later ones). The result does not depend on
  that order: the current delay follows `recorded_at` (LIV-005) and the end of a trip by its vehicle
  moving on follows sequence (LIV-019 b). Delay changes are exposed to 005 in processing order, not
  sequence order.
- **Many subscribers**: 100 concurrent passengers and 35 buses at 5 seconds (NFR-12) must not delay
  telemetry processing; a slow subscriber must not block others.
- **Core database unavailable**: telemetry is not acknowledged until stored, so it is redelivered
  after recovery. The current vehicle list and trip routes, which read stored state, answer with an
  error; the live subscription keeps its last state and turns every bus to "position unknown" after
  30 seconds. Neither invents positions.

## Requirements *(mandatory)*

### Functional Requirements

- **LIV-001** (FR-12, FR-13): The system MUST keep, per vehicle, the latest position by sequence and
  MUST persist that position watermark so that a restart cannot accept an older position.
- **LIV-002** (FR-13): The system MUST show a vehicle as "position unknown" when its latest position
  was recorded more than 30 seconds before the current time, measured from `recorded_at`, and MUST
  show the time it was last seen.
- **LIV-003** (FR-10): The system MUST derive a delay for every matched arrival and departure event
  as the actual recorded time minus the scheduled time of that stop on that dated trip, in whole
  seconds, keeping its sign (negative when early).
- **LIV-004** (FR-44, FR-45): Every stored stop event and delay MUST carry the scheduled time it was
  compared with, and MUST NOT be recalculated when schedules change. Stop events and delays are
  kept permanently.
- **LIV-005** (FR-10): The current delay of a dated trip MUST be the delay of its matched stop event
  with the latest `recorded_at`, ties broken by sequence. A trip with no matched stop event has an
  unknown delay, never zero.
- **LIV-006** (FR-12, NFR-03): Stop and status events MUST be deduplicated by event identity,
  recorded in the same transaction as their effect, and acknowledged only after that transaction
  commits. Concurrent copies MUST produce one effect.
- **LIV-007** (NFR-03): A received event whose identity was already processed with different
  content MUST be recorded as an anomaly and MUST NOT produce a second effect.
- **LIV-008** (FR-10): Stop events that cannot be matched to an active dated trip and its stops MUST
  be stored as unmatched, without a delay, and MUST NOT change any trip delay.
- **LIV-009** (FR-01, NFR-11): Matching MUST use the service date in the dated trip id, so trips
  after midnight compare with their own timetable day. Times are stored in UTC.
- **LIV-010** (FR-13): The system MUST record the latest reported status (in service, breakdown,
  out of service) per vehicle and show it in the live state.
- **LIV-011** (FR-15): The system MUST offer passengers a live subscription that first sends the
  current state of known vehicles and of active dated trips (LIV-019), then pushes position, status,
  "position unknown", delay and trip-ended changes as they happen, including the "position unknown"
  transition when no new message arrives.
- **LIV-012** (FR-15, FR-43): The current vehicle list MUST stay public (P), as the 002 access matrix
  lists `GET /api/v1/vehicles`. The live subscription and the two trip routes that serve LIV-013 are
  new routes that are not in the matrix; each MUST get its own access-matrix row, reviewed by Miguel,
  before the Plan gate. None of these routes MUST expose device credentials.
- **LIV-013** (FR-15): The passenger-facing current state MUST expose, per active dated trip, its
  current delay (signed, or unknown) and the observed stop events, so 009 can display delays without
  its own calculation.
- **LIV-014** (FR-14, D-07): The system MUST store and expose to feature 005 each active dated trip's
  current signed delay, each change to it, and when and why the trip stops being active, recorded in
  the same transaction as the stop event that caused it. 004 MUST NOT create, close or change
  disruptions.
- **LIV-015** (FR-14): Creating, closing and overriding automatic disruptions, and operator
  precedence, belong to 005. The live delay MUST always show the current value, whether or not 005
  has a disruption open for the trip.
- **LIV-016** (NFR-10): Live tracking failure, telemetry outage or a slow subscriber MUST NOT make
  line, stop and schedule browsing unavailable.
- **LIV-017** (NFR-03, NFR-13): After a core restart, telemetry not yet acknowledged MUST be
  processed once on recovery, and the live state MUST be rebuilt from stored state plus new
  telemetry, never presented with positions older than 30 seconds as live.
- **LIV-018** (FR-10, FR-15): A negative delay (bus ahead of schedule) MUST be stored and exposed with
  its sign. How it is shown belongs to 009.
- **LIV-019** (FR-10, FR-15): A dated trip MUST become active when the first telemetry message naming
  it (position or stop event) is processed and it matches the active timetable. It MUST stop being
  active at the first of: (a) an arrival or departure is recorded at its last stop; (b) the trip's
  current vehicle (the vehicle of the latest-recorded message naming it) reports, with a higher
  sequence, another trip or no trip; another vehicle doing so does not end it; (c) no telemetry
  naming it has been recorded for 30 minutes (ASM-11). "New telemetry" below means a message recorded
  within the last 30 minutes. A trip ended by (c) MUST become active again when new telemetry names
  it, so the timeout removes ghost trips without hiding later stop events. A trip ended by (b) MUST
  become active again only when new telemetry from a different vehicle names it (a replacement bus);
  messages from the vehicle that moved on, or older messages, MUST NOT revive it. A trip ended by (a)
  MUST stay ended.

### Key Entities

- **Vehicle live state**: vehicle id, latest position (lat, lon), its `recorded_at` and sequence
  (the watermark), current dated trip id if any, latest status, and whether the position is
  currently known.
- **Stop event record**: event identity, vehicle, dated trip, stop and its position on the trip,
  kind (arrival or departure), actual time, scheduled time used, delay in seconds, matched or
  unmatched. Permanent.
- **Active dated trip**: dated trip id, the vehicle running it, when it became active, and when and
  why it stopped being active (LIV-019).
- **Trip delay**: dated trip id, current signed delay or unknown, the stop event it came from, and
  when it changed.
- **Processed event identity**: event id with a fingerprint of its content, to detect duplicates
  and conflicting copies.
- **Telemetry anomaly**: event identity when decodable, reason (conflicting copy, identity mismatch,
  undecodable message) and when it was seen. Unknown trips and stops are not anomalies: they are
  recorded on the stop event itself as unmatched, with the reason (LIV-008).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a test with 35 vehicles reporting every 5 seconds, every live subscriber shows each
  reporting vehicle's position no older than 10 seconds (NFR-12). This figure is measured under load
  in 015. This feature only records, as evidence, the freshness it observes with the buses available
  in its end-to-end run, and makes no NFR-12 claim from it.
- **SC-002**: A vehicle that stops reporting is never shown as "position unknown" at exactly 30
  seconds after its last `recorded_at`, and is always shown as unknown to every subscriber within 40
  seconds (the 30-second rule plus NFR-12's 10-second freshness).
- **SC-003**: Delay calculation tests cover on time, late, early (negative), no stop event yet
  (unknown), after-midnight trips, unmatched trips and stops, a stop
  visited twice, and each of the three ways a trip stops being active, with 0 incorrect results.
- **SC-004**: After a schedule edit, 100% of previously stored stop events keep their original
  scheduled time and delay.
- **SC-005**: Duplicate, concurrent-duplicate, out-of-order and conflicting-copy tests produce
  exactly one stored effect per event identity, and no position goes backwards, including across a
  core restart.
- **SC-006**: Every stored delay change and every trip end is exposed to 005 exactly once, including
  under redelivery and a crash between storing and acknowledging, and 004 creates no disruption.
- **SC-007**: With telemetry, gateway or broker stopped, line, stop and schedule browsing keeps
  answering, and recovery processes the backlog of stop events with 0 lost (NFR-10, NFR-13).

## Assumptions

- ASM-01: 001 publishes one scheduled time per stop (`expected_at`); arrivals and departures are
  both compared with it. Separate arrival and departure times (issue #64) are out of scope.
- ASM-02: The 003 consumer responsibilities and retention rule (PR #52 with PR #57) are the
  contract; Simão approved them for the consumer scope and Miguel's review is pending. Approval is
  not claimed beyond that.
- ASM-03: Telemetry message shapes and subjects stay at v1, unchanged by this feature.
- ASM-04: Delay is not predicted for future stops; the current delay is the latest observed one.
  Projection is out of scope.
- ASM-05: Occupancy from door counts is out of scope (012); this feature does not consume
  passenger_count events, and 012 may add occupancy to the same live subscription later.
- ASM-06: The vehicle list is public, as the 002 access matrix lists `/vehicles` as P, and vehicle
  ids are not sensitive. The live subscription carries the same data, so public (P) is the
  proposed rule for its new access-matrix row; it is not approved until Miguel reviews that row.
- ASM-07: Delays are compared only against the active timetable of the environment (001 NET-013).
- ASM-08: 004 publishes no disruption event. `DisruptionChanged` (a scaffold, not agreed in U3)
  belongs to 005 and is not a 004 dependency.
- ASM-09: Whole seconds are enough for delay; display rounding belongs to 009.
- ASM-10: Position reports drive the live map only; delay is derived from stop events, not from
  positions.
- ASM-11: The 30-minute silence that ends a trip (LIV-019 c) is a proposed value chosen while
  drafting, not a stakeholder decision; confirm at spec review. 003 offline faults last up to 3600
  seconds (1..3600 in the 003 HTTP contract), longer than 30 minutes, so a long fault can end a trip
  by silence. Because such a trip becomes active again when telemetry resumes (LIV-019), the
  timeout does not need to exceed the longest fault.
- ASM-12: For 005, the owner's agreed rule is that an automatic disruption opens when a trip's
  current delay exceeds 5 minutes and closes when it returns to 5 minutes or less. It is recorded
  here as input for 005's spec, not as a 004 requirement.
